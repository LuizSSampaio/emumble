//! RAII MIT-SHM segment management and `xproto::get_image` fallback for X11 capture.

use std::ptr::NonNull;

use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::ErrorKind;
use x11rb::protocol::shm;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};

use super::sources::X11CaptureRect;
use crate::capture::convert::bgrx_to_bgra_in_place;

/// Error returned when capturing an X11 region.
#[derive(Debug)]
pub enum X11CaptureError {
    GeometryMismatch,
    Fatal(String),
}

/// RAII System V shared-memory segment attached to an X11 connection via MIT-SHM.
pub struct ShmSegment {
    shmid: libc::c_int,
    addr: NonNull<u8>,
    len: usize,
    shmseg: shm::Seg,
}

// SAFETY: `addr` points to a SysV shared-memory mapping exclusively owned by this struct.
unsafe impl Send for ShmSegment {}

impl ShmSegment {
    /// Allocates a SysV shared memory segment of `byte_len` bytes and attaches it to `conn`.
    #[cfg(target_os = "linux")]
    pub fn allocate<C: Connection>(conn: &C, byte_len: usize) -> Result<Self, String> {
        let size = byte_len.max(4096);
        // SAFETY: `shmget` with `IPC_PRIVATE` creates a new private SysV shm segment.
        let shmid = unsafe { libc::shmget(libc::IPC_PRIVATE, size, libc::IPC_CREAT | 0o600) };
        if shmid < 0 {
            return Err(format!(
                "shmget failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        // SAFETY: `shmat` attaches `shmid` into this process's address space.
        let raw_addr = unsafe { libc::shmat(shmid, std::ptr::null(), 0) };
        if raw_addr == (-1isize) as *mut libc::c_void {
            // SAFETY: clean up orphaned shmid if shmat fails.
            unsafe {
                let _ = libc::shmctl(shmid, libc::IPC_RMID, std::ptr::null_mut());
            }
            return Err(format!("shmat failed: {}", std::io::Error::last_os_error()));
        }
        let Some(addr) = NonNull::new(raw_addr.cast::<u8>()) else {
            // SAFETY: clean up orphaned shmid on null pointer.
            unsafe {
                let _ = libc::shmctl(shmid, libc::IPC_RMID, std::ptr::null_mut());
            }
            return Err("shmat returned null".to_owned());
        };

        let shmseg = conn
            .generate_id()
            .map_err(|e| format!("x11 generate_id failed: {e}"))?;
        let attach_res = shm::attach(conn, shmseg, shmid as u32, false)
            .map_err(|e| format!("x11 shm::attach send failed: {e}"))?
            .check();

        // Mark IPC_RMID immediately so the kernel reclaims the segment once both X11 and
        // this process detach (`shmdt`), even across abnormal termination.
        // SAFETY: `shmid` is valid; `IPC_RMID` defers destruction until nattch == 0.
        unsafe {
            let _ = libc::shmctl(shmid, libc::IPC_RMID, std::ptr::null_mut());
        }

        if let Err(err) = attach_res {
            // SAFETY: `addr` was attached via `shmat`.
            unsafe {
                let _ = libc::shmdt(addr.as_ptr().cast::<libc::c_void>());
            }
            return Err(format!("x11 shm::attach rejected: {err:?}"));
        }

        Ok(Self {
            shmid,
            addr,
            len: size,
            shmseg,
        })
    }

    /// Detaches the segment from the X11 server before dropping the local mapping.
    pub fn detach<C: Connection>(self, conn: &C) {
        let _ = shm::detach(conn, self.shmseg);
        let _ = conn.flush();
        drop(self);
    }

    /// Returns the allocated byte capacity of this segment.
    pub const fn capacity(&self) -> usize {
        self.len
    }

    /// Returns a read slice of the first `count` bytes.
    #[cfg(target_os = "linux")]
    pub fn slice(&self, count: usize) -> &[u8] {
        let clamped = count.min(self.len);
        // SAFETY: `self.addr` is valid for `self.len` bytes until `Drop`.
        unsafe { std::slice::from_raw_parts(self.addr.as_ptr(), clamped) }
    }
}

#[cfg(target_os = "linux")]
impl Drop for ShmSegment {
    fn drop(&mut self) {
        // SAFETY: `self.addr` was returned by `shmat` and `IPC_RMID` ensures reclamation.
        unsafe {
            let _ = libc::shmdt(self.addr.as_ptr().cast::<libc::c_void>());
            let _ = libc::shmctl(self.shmid, libc::IPC_RMID, std::ptr::null_mut());
        }
    }
}

/// Captures `rect` as tightly packed opaque `BGRA8`.
#[cfg(target_os = "linux")]
pub fn capture_region_bgra<C: Connection>(
    conn: &C,
    rect: X11CaptureRect,
    shm_slot: &mut Option<ShmSegment>,
    shm_enabled: &mut bool,
) -> Result<Vec<u8>, X11CaptureError> {
    let expected_bytes = usize::from(rect.width) * usize::from(rect.height) * 4;
    if expected_bytes == 0 {
        return Err(X11CaptureError::GeometryMismatch);
    }

    if *shm_enabled {
        let needs_alloc = shm_slot
            .as_ref()
            .is_none_or(|seg| seg.capacity() < expected_bytes);
        if needs_alloc {
            if let Some(old) = shm_slot.take() {
                old.detach(conn);
            }
            match ShmSegment::allocate(conn, expected_bytes) {
                Ok(seg) => *shm_slot = Some(seg),
                Err(_) => {
                    *shm_enabled = false;
                }
            }
        }
        if let Some(seg) = shm_slot.as_ref() {
            match shm::get_image(
                conn,
                rect.drawable,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                !0,
                u8::from(ImageFormat::Z_PIXMAP),
                seg.shmseg,
                0,
            ) {
                Ok(cookie) => match cookie.reply() {
                    Ok(reply) if (reply.size as usize) >= expected_bytes => {
                        let mut out = seg.slice(expected_bytes).to_vec();
                        bgrx_to_bgra_in_place(&mut out);
                        return Ok(out);
                    }
                    Ok(_) => return Err(X11CaptureError::GeometryMismatch),
                    Err(ReplyError::X11Error(err)) if err.error_kind == ErrorKind::Match => {
                        return Err(X11CaptureError::GeometryMismatch);
                    }
                    Err(_) => {
                        *shm_enabled = false;
                        if let Some(old) = shm_slot.take() {
                            old.detach(conn);
                        }
                    }
                },
                Err(_) => {
                    *shm_enabled = false;
                    if let Some(old) = shm_slot.take() {
                        old.detach(conn);
                    }
                }
            }
        }
    }

    let cookie = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            rect.drawable,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            !0,
        )
        .map_err(|e| X11CaptureError::Fatal(format!("xproto::get_image send failed: {e}")))?;

    match cookie.reply() {
        Ok(reply) => {
            if reply.data.len() < expected_bytes {
                return Err(X11CaptureError::GeometryMismatch);
            }
            let mut out = reply.data[..expected_bytes].to_vec();
            bgrx_to_bgra_in_place(&mut out);
            Ok(out)
        }
        Err(ReplyError::X11Error(err)) if err.error_kind == ErrorKind::Match => {
            Err(X11CaptureError::GeometryMismatch)
        }
        Err(err) => Err(X11CaptureError::Fatal(format!(
            "xproto::get_image failed: {err:?}"
        ))),
    }
}
