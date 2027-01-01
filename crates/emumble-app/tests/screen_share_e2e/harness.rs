mod support;

use std::sync::Arc;

use emumble_app::bridge::{BridgeConfig, BridgeHandle, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost};
use emumble_app::state::{AppState, VideoFramePresenter};
use emumble_audio::{AuxiliaryAudioTrack, MockAudioHal};
use emumble_core::{
    AppEvent, BackendCommand, ChatTarget, MumbleServerConfig, SanitizedTextMessage,
};
use emumble_media::{LiveMediaPipeline, MockLoopbackHal, MockScreenCaptureHal};
use emumble_mumble::{LiveMumbleConfig, html::sanitize_and_parse};
use emumble_vdo::VdoSignalingConfig;
use emumble_vdo::discovery::{AnnouncementInput, format_announcement, format_stop_announcement};
use emumble_vdo::protocol::sanitize::PasswordMode;
use rune::{ElementInfo, Env, Runtime};

pub(crate) use support::{CHANNEL_ID, WAIT_TIMEOUT, start_strict_server, wait_until};
use support::{TEST_PRESENTER, make_snapshot, new_waker, test_view};

pub(crate) struct Peer {
    pub session: u32,
    pub services: LiveServices,
    pub cap: Arc<MockScreenCaptureHal>,
    pub lb: Arc<MockLoopbackHal>,
    bridge: Option<UiBridge>,
    pub handle: BridgeHandle,
    pub ui: AppState,
    pub presenter: VideoFramePresenter,
    next_frame_idx: u64,
}

impl Peer {
    pub fn new(session: u32, sig_cfg: VdoSignalingConfig, allow_html: bool) -> Self {
        let waker = new_waker();
        let cap = Arc::new(MockScreenCaptureHal::new());
        let lb = Arc::new(MockLoopbackHal::new());
        let media = Arc::new(LiveMediaPipeline::with_hals(cap.clone(), lb.clone()));
        let services = LiveServices::in_memory_with_media_and_audio(
            waker.clone(),
            LiveMumbleConfig::default(),
            Some(media),
            Some(Arc::new(MockAudioHal::new())),
            Arc::new(NoopShortcutHost),
        )
        .expect("build peer LiveServices");
        services
            .vdo_lifecycle
            .set_vdo_signaling_override(Some(sig_cfg));
        let bridge = UiBridge::start_with_handler(
            waker,
            BridgeConfig::default(),
            LiveBackendHandler::with_services(services.clone()),
        )
        .expect("start peer bridge");
        let handle = bridge.handle();
        handle
            .send_command(BackendCommand::RefreshAudioDevices)
            .expect("start forwarders");
        services.push_event(AppEvent::ServerSynced(make_snapshot(
            session, CHANNEL_ID, allow_html,
        )));

        let mut peer = Self {
            session,
            services,
            cap,
            lb,
            bridge: Some(bridge),
            handle,
            ui: AppState::default(),
            presenter: VideoFramePresenter::new(),
            next_frame_idx: 0,
        };
        assert!(
            wait_until(WAIT_TIMEOUT, || {
                peer.drain();
                peer.ui.current_channel_id() == Some(CHANNEL_ID)
            }),
            "peer should sync channel snapshot"
        );
        peer
    }

    pub fn drain(&mut self) {
        let _ = self.handle.drain_events(&mut self.ui);
        let _ = self.presenter.sync_from_store(&self.services.vdo_frames);
    }

    pub fn send_pending(&mut self) {
        for cmd in self.ui.take_pending_commands() {
            self.handle.send_command(cmd).expect("send command");
        }
    }

    pub fn push_video_frame(&mut self, width: u32, height: u32, bgra: [u8; 4]) {
        let pts_us = self.next_frame_idx * 33_333;
        self.next_frame_idx += 1;
        let _ = self
            .cap
            .push_solid_bgra_frame("mock-monitor-0", width, height, bgra, pts_us);
    }

    pub fn push_audio_chunk(&self) {
        let _ = self.lb.push_sine_wave(48_000, 2, 20, 440.0, 0.25);
    }

    pub fn active_local_stream_id(&self) -> Option<String> {
        self.services
            .vdo_lifecycle
            .streams_for_channel(CHANNEL_ID)
            .into_iter()
            .find(|s| s.local_owned)
            .map(|s| s.stream_id)
    }

    pub fn relay_start_to(
        &self,
        other: &Peer,
        allow_html: bool,
        password_mode: &PasswordMode,
    ) -> String {
        let stream = self
            .services
            .vdo_lifecycle
            .streams_for_channel(CHANNEL_ID)
            .into_iter()
            .find(|s| s.local_owned)
            .expect("active local share for relay");
        let room = format!("emumble_ch_{CHANNEL_ID}");
        let cfg = MumbleServerConfig {
            allow_html,
            message_length: Some(5000),
            ..MumbleServerConfig::default()
        };
        let raw = format_announcement(
            &AnnouncementInput {
                stream_id: &stream.stream_id,
                room_id: Some(&room),
                label: &stream.label,
                quality_summary: &stream.quality_summary,
                has_audio: stream.has_audio,
                password_mode,
                include_password_in_invite: false,
            },
            &cfg,
        )
        .expect("format start announcement");
        let (html, spans) = sanitize_and_parse(&raw, allow_html);
        other
            .services
            .push_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
                actor_session: Some(self.session),
                target: ChatTarget {
                    channels: vec![CHANNEL_ID],
                    ..ChatTarget::default()
                },
                html,
                spans,
            }));
        stream.stream_id
    }

    pub fn relay_stop_to(&self, other: &Peer, stream_id: &str, label: &str, allow_html: bool) {
        let room = format!("emumble_ch_{CHANNEL_ID}");
        let cfg = MumbleServerConfig {
            allow_html,
            message_length: Some(5000),
            ..MumbleServerConfig::default()
        };
        let raw = format_stop_announcement(stream_id, Some(&room), label, &cfg)
            .expect("format stop announcement");
        let (html, spans) = sanitize_and_parse(&raw, allow_html);
        other
            .services
            .push_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
                actor_session: Some(self.session),
                target: ChatTarget {
                    channels: vec![CHANNEL_ID],
                    ..ChatTarget::default()
                },
                html,
                spans,
            }));
    }

    pub fn pull_audio_stats(&self, stream_id: &str) -> (usize, f32) {
        let Some(track) = self.services.vdo_audio.aux_track(stream_id) else {
            return (0, 0.0);
        };
        let mut buf = [0.0f32; 1920 * 2];
        let n = track.pull_48khz_stereo(&mut buf);
        let peak = buf[..n].iter().fold(0.0f32, |acc, &s| acc.max(s.abs()));
        (n, peak)
    }

    pub fn pull_audio_peak(&self, stream_id: &str) -> f32 {
        self.pull_audio_stats(stream_id).1
    }

    pub fn render_elements(&mut self) -> Vec<ElementInfo> {
        let presenter = std::mem::take(&mut self.presenter);
        TEST_PRESENTER.with(|cell| *cell.borrow_mut() = Some(presenter));
        let mut rt = Runtime::new(
            self.ui.clone(),
            test_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let elements = rt.elements();
        self.presenter = TEST_PRESENTER
            .with(|cell| cell.borrow_mut().take())
            .unwrap_or_default();
        elements
    }

    pub fn shutdown(mut self) {
        if let Some(mut bridge) = self.bridge.take() {
            bridge.shutdown();
        }
    }
}
