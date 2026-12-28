//! Safe RAII `mmap` and `DMA_BUF_IOCTL_SYNC` helpers for PipeWire video buffers.

use std::io;
use std::os::fd::RawFd;
use std::ptr::NonNull;

use pipewire::spa::buffer::DataType;

const DMA_BUF_SYNC_READ: u64 = 1 << 0;
const DMA_BUF_SYNC_START: u64 = 0 << 2;
const DMA_BUF_SYNC_END: u64 = 1 << 2;
const DMA_BUF_IOCTL_SYNC_CMD: libc::Ioctl = 0x4008_6200_u32 as libc::Ioctl;

#[repr(C)]
struct DmaBufSync {
    flags: u64,
}

/// Errors encountered when mapping a PipeWire `MemFd` or `DmaBuf` frame buffer.
#[derive(Debug)]
pub enum MmapError {
    InvalidFd,
    InvalidRange,
    UnsupportedDataType,
    MmapFailed(io::Error),
}

impl std::fmt::Display for MmapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidFd => f.write_str("invalid pipewire buffer file descriptor"),
            Self::InvalidRange => f.write_str("pipewire buffer offset/size exceeds mapped range"),
            Self::UnsupportedDataType => f.write_str("unsupported pipewire buffer data type"),
            Self::MmapFailed(err) => write!(f, "mmap failed: {err}"),
        }
    }
}

/// RAII guard owning a read-only `mmap` mapping and optional `DMA_BUF_IOCTL_SYNC` bracket.
pub struct MappedFdGuard {
    ptr: NonNull<libc::c_void>,
    len: usize,
    fd: RawFd,
    is_dmabuf: bool,
    sync_started: bool,
}

impl MappedFdGuard {
    /// Maps `fd` for reading up to `map_len` bytes at page-aligned `map_offset`, issuing
    /// `DMA_BUF_IOCTL_SYNC` START if `DmaBuf`.
    #[cfg(target_os = "linux")]
    pub fn map_read(
        fd: RawFd,
        data_type: DataType,
        map_offset: u32,
        map_len: usize,
    ) -> Result<Self, MmapError> {
        if fd < 0 {
            return Err(MmapError::InvalidFd);
        }
        if map_len == 0 {
            return Err(MmapError::InvalidRange);
        }
        let is_dmabuf = match data_type {
            t if t == DataType::MemFd => false,
            t if t == DataType::DmaBuf => true,
            _ => return Err(MmapError::UnsupportedDataType),
        };

        // SAFETY: `fd` was validated >= 0 and `map_len > 0`; read-only shared mapping is
        // unmapped cleanly on Drop before the PipeWire buffer is re-queued.
        let raw_ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                map_len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd,
                libc::off_t::from(map_offset),
            )
        };
        if raw_ptr == libc::MAP_FAILED {
            return Err(MmapError::MmapFailed(io::Error::last_os_error()));
        }
        let Some(ptr) = NonNull::new(raw_ptr) else {
            return Err(MmapError::MmapFailed(io::Error::other(
                "mmap returned null pointer",
            )));
        };

        let mut guard = Self {
            ptr,
            len: map_len,
            fd,
            is_dmabuf,
            sync_started: false,
        };
        if is_dmabuf {
            let sync = DmaBufSync {
                flags: DMA_BUF_SYNC_START | DMA_BUF_SYNC_READ,
            };
            // SAFETY: `fd` is a valid dma-buf descriptor and `DmaBufSync` matches kernel ABI.
            let rc = unsafe { libc::ioctl(fd, DMA_BUF_IOCTL_SYNC_CMD, &sync) };
            if rc == 0 {
                guard.sync_started = true;
            }
        }
        Ok(guard)
    }

    /// Returns the mapped read-only byte slice.
    #[cfg(target_os = "linux")]
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: `ptr` points to a valid read-only `mmap` region of `self.len` bytes
        // for the lifetime of `self`.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr().cast::<u8>(), self.len) }
    }
}

#[cfg(target_os = "linux")]
impl Drop for MappedFdGuard {
    fn drop(&mut self) {
        if self.is_dmabuf && self.sync_started {
            let sync = DmaBufSync {
                flags: DMA_BUF_SYNC_END | DMA_BUF_SYNC_READ,
            };
            // SAFETY: mirrors `DMA_BUF_SYNC_START | DMA_BUF_SYNC_READ` before `munmap`.
            unsafe {
                let _ = libc::ioctl(self.fd, DMA_BUF_IOCTL_SYNC_CMD, &sync);
            }
        }
        // SAFETY: `self.ptr` and `self.len` came from a successful `libc::mmap` call.
        unsafe {
            let _ = libc::munmap(self.ptr.as_ptr(), self.len);
        }
    }
}

/// Normalizes a PipeWire chunk offset by the buffer's data-plane size as required by SPA.
pub const fn normalize_chunk_offset(offset: u32, maxsize: u32) -> u32 {
    if maxsize == 0 {
        offset
    } else {
        offset % maxsize
    }
}

/// Validates `[offset .. offset + size]` against `total_len` using overflow-safe arithmetic.
pub fn checked_chunk_range(
    offset: u32,
    size: u32,
    total_len: usize,
) -> Result<std::ops::Range<usize>, MmapError> {
    let start = usize::try_from(offset).map_err(|_| MmapError::InvalidRange)?;
    let len = usize::try_from(size).map_err(|_| MmapError::InvalidRange)?;
    let end = start.checked_add(len).ok_or(MmapError::InvalidRange)?;
    if len == 0 || end > total_len {
        return Err(MmapError::InvalidRange);
    }
    Ok(start..end)
}

#[cfg(test)]
mod tests;
