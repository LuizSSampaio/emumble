//! PipeWire video stream runner, buffer callbacks, and SPA pod builders for Wayland ScreenCast.

use std::io::Cursor;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::mpsc as std_mpsc;
use std::thread::JoinHandle;

use emumble_core::error::EmumbleError;
use pipewire::context::ContextRc;
use pipewire::main_loop::MainLoopRc;
use pipewire::properties::properties;
use pipewire::spa;
use pipewire::spa::buffer::ChunkFlags;
use pipewire::spa::param::ParamType;
use pipewire::spa::param::format::{FormatProperties, MediaSubtype, MediaType};
use pipewire::spa::param::format_utils::parse_format;
use pipewire::spa::param::video::{VideoFormat, VideoInfoRaw};
use pipewire::spa::pod::serialize::PodSerializer;
use pipewire::spa::pod::{
    ChoiceValue, Object, Pod, Property, PropertyFlags, Value, object, property,
};
use pipewire::spa::utils::{
    Choice, ChoiceEnum, ChoiceFlags, Direction, Fraction, Rectangle, SpaTypes,
};
use pipewire::stream::{StreamBox, StreamFlags, StreamState};
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::mmap::{MappedFdGuard, checked_chunk_range, normalize_chunk_offset};
use crate::capture::convert::{
    normalize_bgra_stride, normalize_bgrx_to_bgra, nv12_to_bgra_tight, rgba_to_bgra_tight,
};
use crate::hal::CaptureSessionEvent;
use crate::traits::{CapturedVideoFrame, MediaError, PixelFormat, VideoFrameMeta};

enum PwControl {
    Stop,
}

/// Parameters required to attach and run a PipeWire video capture stream.
pub(super) struct PipeWireStreamParams {
    pub(super) pw_fd: OwnedFd,
    pub(super) node_id: u32,
    pub(super) pipewire_serial: Option<u64>,
    pub(super) source_id: String,
    pub(super) target_fps: u32,
    pub(super) include_cursor: bool,
    pub(super) preferred_format: PixelFormat,
    pub(super) frame_tx: mpsc::Sender<CapturedVideoFrame>,
    pub(super) event_tx: mpsc::Sender<CaptureSessionEvent>,
}

/// Active PipeWire video capture loop running on a dedicated OS thread.
pub(super) struct PipeWireVideoStream {
    tx: pipewire::channel::Sender<PwControl>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for PipeWireVideoStream {
    fn drop(&mut self) {
        let _ = self.tx.send(PwControl::Stop);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Connects to `params.pw_fd`, attaches a capture stream to `node_id`, and streams frames.
#[cfg(target_os = "linux")]
pub(super) fn start_pipewire_stream(
    params: PipeWireStreamParams,
) -> Result<PipeWireVideoStream, EmumbleError> {
    pipewire::init();
    let (ctrl_tx, ctrl_rx) = pipewire::channel::channel::<PwControl>();
    let (init_tx, init_rx) = std_mpsc::sync_channel::<Result<(), EmumbleError>>(1);

    let thread = std::thread::Builder::new()
        .name("emumble-pw-screencast".to_owned())
        .spawn(move || run_pipewire_thread(params, ctrl_rx, init_tx))
        .map_err(|e| {
            MediaError::BackendUnavailable(format!("failed to spawn pipewire thread: {e}"))
        })?;

    match init_rx.recv() {
        Ok(Ok(())) => Ok(PipeWireVideoStream {
            tx: ctrl_tx,
            thread: Some(thread),
        }),
        Ok(Err(err)) => {
            let _ = ctrl_tx.send(PwControl::Stop);
            let _ = thread.join();
            Err(err)
        }
        Err(_) => {
            let _ = thread.join();
            Err(MediaError::BackendUnavailable(
                "pipewire thread exited during initialization".to_owned(),
            )
            .into())
        }
    }
}

#[cfg(target_os = "linux")]
fn run_pipewire_thread(
    params: PipeWireStreamParams,
    ctrl_rx: pipewire::channel::Receiver<PwControl>,
    init_tx: std_mpsc::SyncSender<Result<(), EmumbleError>>,
) {
    let Ok(mainloop) = MainLoopRc::new(None) else {
        let _ = init_tx.send(Err(MediaError::BackendUnavailable(
            "pipewire MainLoop init failed".to_owned(),
        )
        .into()));
        return;
    };
    let Ok(context) = ContextRc::new(&mainloop, None) else {
        let _ = init_tx.send(Err(MediaError::BackendUnavailable(
            "pipewire Context init failed".to_owned(),
        )
        .into()));
        return;
    };
    let Ok(core) = context.connect_fd_rc(params.pw_fd, None) else {
        let _ = init_tx.send(Err(MediaError::BackendUnavailable(
            "pipewire connect_fd failed".to_owned(),
        )
        .into()));
        return;
    };

    let mut props = properties! {
        *pipewire::keys::MEDIA_TYPE => "Video",
        *pipewire::keys::MEDIA_CATEGORY => "Capture",
        *pipewire::keys::MEDIA_ROLE => "Screen",
        *pipewire::keys::APP_NAME => "emumble",
    };
    let target_object = target_object_value(params.pipewire_serial);
    if let Some(target) = target_object.as_deref() {
        props.insert("target.object", target);
    }
    let Ok(stream) = StreamBox::new(&core, "emumble-wayland-capture", props) else {
        let _ = init_tx.send(Err(MediaError::BackendUnavailable(
            "pipewire StreamBox init failed".to_owned(),
        )
        .into()));
        return;
    };

    let mainloop_weak = mainloop.downgrade();
    let _ctrl_attached = ctrl_rx.attach(mainloop.loop_(), move |msg| {
        if matches!(msg, PwControl::Stop)
            && let Some(ml) = mainloop_weak.upgrade()
        {
            ml.quit();
        }
    });

    let user_data = StreamUserData {
        source_id: params.source_id,
        include_cursor: params.include_cursor,
        preferred_format: params.preferred_format,
        video_info: None,
        last_dims: None,
        frame_tx: params.frame_tx,
        event_tx: params.event_tx,
        consecutive_mmap_failures: 0,
    };

    let ml_err_weak = mainloop.downgrade();
    let _listener = stream
        .add_local_listener_with_user_data(user_data)
        .state_changed(move |_stream, data, _old, new| {
            if let StreamState::Error(msg) = new {
                warn!(error = %msg, "pipewire stream entered error state");
                let _ = data
                    .event_tx
                    .try_send(CaptureSessionEvent::Error { reason: msg });
                if let Some(ml) = ml_err_weak.upgrade() {
                    ml.quit();
                }
            }
        })
        .param_changed(handle_param_changed)
        .process(handle_process)
        .register();

    let fmt_pod = build_enum_format_pod(params.target_fps);
    let mut pod_params: [&Pod; 1] = [Pod::from_bytes(&fmt_pod).expect("valid format pod")];

    let flags = StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS;
    let target_id = target_id_for(params.pipewire_serial, params.node_id);
    if let Err(e) = stream.connect(Direction::Input, target_id, flags, &mut pod_params) {
        let _ = init_tx.send(Err(MediaError::BackendUnavailable(format!(
            "pipewire stream connect failed: {e}"
        ))
        .into()));
        return;
    }

    let _ = init_tx.send(Ok(()));
    mainloop.run();
}

struct StreamUserData {
    source_id: String,
    include_cursor: bool,
    preferred_format: PixelFormat,
    video_info: Option<VideoInfoRaw>,
    last_dims: Option<(u32, u32)>,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    consecutive_mmap_failures: u32,
}

#[cfg(target_os = "linux")]
fn handle_param_changed(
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
fn handle_process(stream: &pipewire::stream::Stream, data: &mut StreamUserData) {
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

#[cfg(target_os = "linux")]
fn convert_pw_pixels(
    src: &[u8],
    pw_fmt: VideoFormat,
    width: u32,
    height: u32,
    raw_stride: i32,
    preferred: PixelFormat,
) -> Result<(PixelFormat, u32, Vec<u8>), MediaError> {
    let default_bpp = if pw_fmt == VideoFormat::NV12 { 1 } else { 4 };
    let stride = if raw_stride > 0 {
        raw_stride as u32
    } else {
        width.saturating_mul(default_bpp)
    };
    let tight_bgra_stride = width.saturating_mul(4);

    match pw_fmt {
        VideoFormat::BGRA => {
            let buf = normalize_bgra_stride(src, width, height, stride)?;
            Ok((PixelFormat::Bgra8, tight_bgra_stride, buf))
        }
        VideoFormat::BGRx => {
            let buf = normalize_bgrx_to_bgra(src, width, height, stride)?;
            Ok((PixelFormat::Bgra8, tight_bgra_stride, buf))
        }
        VideoFormat::RGBA => {
            if preferred == PixelFormat::Rgba8 {
                let buf = normalize_bgra_stride(src, width, height, stride)?;
                Ok((PixelFormat::Rgba8, tight_bgra_stride, buf))
            } else {
                let buf = rgba_to_bgra_tight(src, width, height, stride)?;
                Ok((PixelFormat::Bgra8, tight_bgra_stride, buf))
            }
        }
        VideoFormat::NV12 => {
            if preferred == PixelFormat::Nv12 {
                let required = PixelFormat::Nv12.required_buffer_bytes(width, height, stride)?;
                if src.len() < required {
                    return Err(MediaError::InvalidFrame(
                        "truncated nv12 pipewire frame".to_owned(),
                    ));
                }
                Ok((PixelFormat::Nv12, stride, src[..required].to_vec()))
            } else {
                let buf = nv12_to_bgra_tight(src, width, height, stride)?;
                Ok((PixelFormat::Bgra8, tight_bgra_stride, buf))
            }
        }
        _ => Err(MediaError::InvalidFrame(format!(
            "unsupported pipewire format {pw_fmt:?}"
        ))),
    }
}

/// Builds a `SPA_PARAM_EnumFormat` pod offering `BGRx`, `BGRA`, `RGBA`, and `NV12`.
#[cfg(target_os = "linux")]
fn build_enum_format_pod(target_fps: u32) -> Vec<u8> {
    let fps = target_fps.clamp(1, 240);
    let obj = object! {
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        property!(FormatProperties::MediaType, Id, MediaType::Video),
        property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA,
            VideoFormat::RGBA,
            VideoFormat::NV12
        ),
        property!(
            FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            Rectangle { width: 1920, height: 1080 },
            Rectangle { width: 1, height: 1 },
            Rectangle { width: 16_384, height: 16_384 }
        ),
        property!(
            FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            Fraction { num: fps, denom: 1 },
            Fraction { num: 0, denom: 1 },
            Fraction { num: 240, denom: 1 }
        ),
    };
    serialize_pod_object(&obj)
}

/// Builds a single `SPA_PARAM_Buffers` pod requesting shared-memory `MemFd`/`MemPtr` planes.
#[cfg(target_os = "linux")]
fn build_buffers_pod() -> Vec<u8> {
    let mask = (1i32 << spa::sys::SPA_DATA_MemFd) | (1i32 << spa::sys::SPA_DATA_MemPtr);
    let data_type = Value::Choice(ChoiceValue::Int(Choice(
        ChoiceFlags::empty(),
        ChoiceEnum::Flags {
            default: mask,
            flags: Vec::new(),
        },
    )));
    let obj = Object {
        type_: SpaTypes::ObjectParamBuffers.as_raw(),
        id: ParamType::Buffers.as_raw(),
        properties: vec![Property {
            key: spa::sys::SPA_PARAM_BUFFERS_dataType,
            flags: PropertyFlags::empty(),
            value: data_type,
        }],
    };
    serialize_pod_object(&obj)
}

#[cfg(target_os = "linux")]
fn serialize_pod_object(obj: &Object) -> Vec<u8> {
    let res = PodSerializer::serialize(Cursor::new(Vec::new()), &Value::Object(obj.clone()))
        .expect("pipewire SPA pod serialization should never fail");
    res.0.into_inner()
}

fn target_object_value(pipewire_serial: Option<u64>) -> Option<String> {
    pipewire_serial.map(|serial| serial.to_string())
}

fn target_id_for(pipewire_serial: Option<u64>, node_id: u32) -> Option<u32> {
    pipewire_serial.is_none().then_some(node_id)
}

#[cfg(test)]
mod tests {
    use super::{build_buffers_pod, build_enum_format_pod, target_id_for, target_object_value};
    use pipewire::spa::param::ParamType;
    use pipewire::spa::param::format::{MediaSubtype, MediaType};
    use pipewire::spa::param::format_utils::parse_format;
    use pipewire::spa::pod::deserialize::PodDeserializer;
    use pipewire::spa::pod::{ChoiceValue, Pod, Value};
    use pipewire::spa::sys;
    use pipewire::spa::utils::{ChoiceEnum, SpaTypes};

    #[test]
    fn serial_targets_pipewire_object_without_deprecated_node_id() {
        assert_eq!(target_object_value(Some(1234)), Some("1234".to_owned()));
        assert_eq!(target_id_for(Some(1234), 42), None);
    }

    #[test]
    fn legacy_portals_fall_back_to_node_id_target() {
        assert_eq!(target_object_value(None), None);
        assert_eq!(target_id_for(None, 42), Some(42));
    }

    #[test]
    fn enum_format_pod_parses_as_video_raw_with_required_properties() {
        let bytes = build_enum_format_pod(60);
        let pod = Pod::from_bytes(&bytes).expect("valid pod");
        assert_eq!(
            parse_format(pod).expect("video raw format"),
            (MediaType::Video, MediaSubtype::Raw)
        );
        let (_, value) = PodDeserializer::deserialize_any_from(&bytes).expect("deserialize pod");
        let Value::Object(obj) = value else {
            panic!("expected object pod, got {value:?}");
        };
        assert_eq!(obj.type_, SpaTypes::ObjectParamFormat.as_raw());
        assert_eq!(obj.id, ParamType::EnumFormat.as_raw());
        assert_eq!(obj.properties.len(), 5);
    }

    #[test]
    fn buffers_pod_requests_only_mappable_shared_memory_types() {
        let bytes = build_buffers_pod();
        let (_, value) = PodDeserializer::deserialize_any_from(&bytes).expect("deserialize pod");
        let Value::Object(obj) = value else {
            panic!("expected object pod, got {value:?}");
        };
        assert_eq!(obj.type_, SpaTypes::ObjectParamBuffers.as_raw());
        assert_eq!(obj.id, ParamType::Buffers.as_raw());
        let prop = obj
            .properties
            .iter()
            .find(|p| p.key == sys::SPA_PARAM_BUFFERS_dataType)
            .expect("dataType property");
        let expected = (1i32 << sys::SPA_DATA_MemFd) | (1i32 << sys::SPA_DATA_MemPtr);
        let Value::Choice(ChoiceValue::Int(choice)) = &prop.value else {
            panic!("expected Int flags choice, got {:?}", prop.value);
        };
        let ChoiceEnum::Flags { default, flags } = &choice.1 else {
            panic!("expected flags choice, got {:?}", choice.1);
        };
        assert_eq!(*default, expected);
        assert!(flags.is_empty());
        assert_eq!(
            expected & (1i32 << sys::SPA_DATA_DmaBuf),
            0,
            "DMA-BUF must not be requested"
        );
    }
}
