//! PipeWire video stream `param_changed` and `process` buffer callbacks.

use std::sync::Arc;

use pipewire::spa::buffer::ChunkFlags;
use pipewire::spa::param::ParamType;
use pipewire::spa::param::format::{MediaSubtype, MediaType};
use pipewire::spa::param::format_utils::parse_format;
use pipewire::spa::param::video::VideoInfoRaw;
use pipewire::spa::pod::Pod;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::mmap::{MappedFdGuard, checked_chunk_range, normalize_chunk_offset};
use super::pods::{build_buffers_pod, convert_pw_pixels};
use crate::hal::CaptureSessionEvent;
use crate::traits::{CapturedVideoFrame, PixelFormat, VideoFrameMeta};

pub(super) struct StreamUserData {
    pub(super) source_id: String,
    pub(super) include_cursor: bool,
    pub(super) preferred_format: PixelFormat,
    pub(super) video_info: Option<VideoInfoRaw>,
    pub(super) last_dims: Option<(u32, u32)>,
    pub(super) frame_tx: mpsc::Sender<CapturedVideoFrame>,
    pub(super) event_tx: mpsc::Sender<CaptureSessionEvent>,
    pub(super) consecutive_mmap_failures: u32,
}

#[cfg(target_os = "linux")]
pub(super) fn handle_param_changed(
    stream: &pipewire::stream::Stream,
    data: &mut StreamUserData,
    id: u32,
    pod: Option<&Pod>,
) {
    let Some(pod) = pod else {
        return;
    };
    if id != ParamType::Format.as_raw() {
        return;
    }
    let Ok((media_type, media_subtype)) = parse_format(pod) else {
        return;
    };
    if media_type != MediaType::Video || media_subtype != MediaSubtype::Raw {
        return;
    }
    let mut info = VideoInfoRaw::new();
    if info.parse(pod).is_err() {
        return;
    }
    let size = info.size();
    debug!(
        format = ?info.format(),
        width = size.width,
        height = size.height,
        "pipewire screencast format negotiated"
    );
    if size.width > 0 && size.height > 0 {
        let dims = (size.width, size.height);
        if data.last_dims != Some(dims) {
            data.last_dims = Some(dims);
            let _ = data.event_tx.try_send(CaptureSessionEvent::Resized {
                width: dims.0,
                height: dims.1,
            });
        }
    }
    data.video_info = Some(info);

    let buf_pod = build_buffers_pod();
    let mut params = [Pod::from_bytes(&buf_pod).expect("valid buffers pod")];
    if let Err(err) = stream.update_params(&mut params) {
        warn!(error = %err, "pipewire update_params(Buffers) failed");
    }
}

#[cfg(target_os = "linux")]
pub(super) fn handle_process(stream: &pipewire::stream::Stream, data: &mut StreamUserData) {
    let Some(mut buffer) = stream.dequeue_buffer() else {
        return;
    };
    let Some(info) = data.video_info else {
        return;
    };
    let (width, height) = (info.size().width, info.size().height);
    if width == 0 || height == 0 {
        return;
    }

    let Some(spa_data) = buffer.datas_mut().first_mut() else {
        return;
    };
    let (chunk_flags, chunk_size, chunk_offset, raw_stride) = {
        let chunk = spa_data.chunk();
        (chunk.flags(), chunk.size(), chunk.offset(), chunk.stride())
    };
    if chunk_flags.contains(ChunkFlags::CORRUPTED) || chunk_size == 0 {
        return;
    }
    let data_type = spa_data.type_();
    let fd = spa_data.fd();
    let raw = spa_data.as_raw();
    let maxsize = raw.maxsize as usize;
    let map_offset = raw.mapoffset;
    let chunk_offset = normalize_chunk_offset(chunk_offset, raw.maxsize);

    // With MAP_BUFFERS PipeWire maps shared buffers (including MemFd) into `spa_data.data`.
    // Fall back to an explicit fd mapping only when no mapped pointer is available.
    let extracted = if let Some(slice) = spa_data.data() {
        let Ok(range) = checked_chunk_range(chunk_offset, chunk_size, slice.len()) else {
            return;
        };
        convert_pw_pixels(
            &slice[range],
            info.format(),
            width,
            height,
            raw_stride,
            data.preferred_format,
        )
    } else {
        let map_len = maxsize.max(chunk_offset as usize + chunk_size as usize);
        match MappedFdGuard::map_read(fd, data_type, map_offset, map_len) {
            Ok(guard) => {
                data.consecutive_mmap_failures = 0;
                let slice = guard.as_slice();
                let Ok(range) = checked_chunk_range(chunk_offset, chunk_size, slice.len()) else {
                    return;
                };
                convert_pw_pixels(
                    &slice[range],
                    info.format(),
                    width,
                    height,
                    raw_stride,
                    data.preferred_format,
                )
            }
            Err(err) => {
                data.consecutive_mmap_failures = data.consecutive_mmap_failures.saturating_add(1);
                if data.consecutive_mmap_failures == 1
                    || data.consecutive_mmap_failures.is_multiple_of(30)
                {
                    warn!(error = %err, "failed to mmap pipewire buffer");
                }
                if data.consecutive_mmap_failures >= 60 {
                    let _ = data.event_tx.try_send(CaptureSessionEvent::Error {
                        reason: format!("pipewire buffer mmap repeatedly failed: {err}"),
                    });
                }
                return;
            }
        }
    };

    let Ok((out_fmt, out_stride, pixels)) = extracted else {
        return;
    };
    let Ok(meta) = VideoFrameMeta::new(width, height, out_stride, out_fmt, 0) else {
        return;
    };
    let Ok(frame) = CapturedVideoFrame::new(
        meta,
        Arc::from(pixels),
        data.include_cursor,
        &data.source_id,
    ) else {
        return;
    };
    let _ = data.frame_tx.try_send(frame);
}
