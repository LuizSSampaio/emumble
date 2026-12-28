//! PipeWire `MainLoopRc` thread runner and stream connection for Wayland ScreenCast.

use std::os::fd::OwnedFd;
use std::sync::mpsc as std_mpsc;
use std::thread::JoinHandle;

use emumble_core::error::EmumbleError;
use pipewire::context::ContextRc;
use pipewire::main_loop::MainLoopRc;
use pipewire::properties::properties;
use pipewire::spa;
use pipewire::spa::pod::Pod;
use pipewire::spa::utils::Direction;
use pipewire::stream::{StreamBox, StreamFlags, StreamState};
use tokio::sync::mpsc;
use tracing::warn;

use super::pods::build_enum_format_pod;
use super::process::{StreamUserData, handle_param_changed, handle_process};
use crate::hal::CaptureSessionEvent;
use crate::traits::{CapturedVideoFrame, MediaError, PixelFormat};

enum PwControl {
    Stop,
}

/// Active PipeWire video capture loop running on a dedicated OS thread.
pub struct PipeWireVideoStream {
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

/// Connects to `pw_fd`, attaches a capture stream to `node_id`, and streams frames.
#[allow(clippy::too_many_arguments)]
#[cfg(target_os = "linux")]
pub fn start_pipewire_stream(
    pw_fd: OwnedFd,
    node_id: u32,
    pipewire_serial: Option<u64>,
    source_id: String,
    target_fps: u32,
    include_cursor: bool,
    preferred_format: PixelFormat,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
) -> Result<PipeWireVideoStream, EmumbleError> {
    pipewire::init();
    let (ctrl_tx, ctrl_rx) = pipewire::channel::channel::<PwControl>();
    let (init_tx, init_rx) = std_mpsc::sync_channel::<Result<(), EmumbleError>>(1);

    let thread = std::thread::Builder::new()
        .name("emumble-pw-screencast".to_owned())
        .spawn(move || {
            run_pipewire_thread(
                pw_fd,
                node_id,
                pipewire_serial,
                source_id,
                target_fps,
                include_cursor,
                preferred_format,
                frame_tx,
                event_tx,
                ctrl_rx,
                init_tx,
            );
        })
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

#[allow(clippy::too_many_arguments)]
#[cfg(target_os = "linux")]
fn run_pipewire_thread(
    pw_fd: OwnedFd,
    node_id: u32,
    pipewire_serial: Option<u64>,
    source_id: String,
    target_fps: u32,
    include_cursor: bool,
    preferred_format: PixelFormat,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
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
    let Ok(core) = context.connect_fd_rc(pw_fd, None) else {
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
    let target_object = target_object_value(pipewire_serial);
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
        source_id,
        include_cursor,
        preferred_format,
        video_info: None,
        last_dims: None,
        frame_tx,
        event_tx,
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

    let fmt_pod = build_enum_format_pod(target_fps);
    let mut params: [&spa::pod::Pod; 1] = [Pod::from_bytes(&fmt_pod).expect("valid format pod")];

    let flags = StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS;
    let target_id = target_id_for(pipewire_serial, node_id);
    if let Err(e) = stream.connect(Direction::Input, target_id, flags, &mut params) {
        let _ = init_tx.send(Err(MediaError::BackendUnavailable(format!(
            "pipewire stream connect failed: {e}"
        ))
        .into()));
        return;
    }

    let _ = init_tx.send(Ok(()));
    mainloop.run();
}

fn target_object_value(pipewire_serial: Option<u64>) -> Option<String> {
    pipewire_serial.map(|serial| serial.to_string())
}

fn target_id_for(pipewire_serial: Option<u64>, node_id: u32) -> Option<u32> {
    pipewire_serial.is_none().then_some(node_id)
}

#[cfg(test)]
mod tests {
    use super::{target_id_for, target_object_value};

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
}
