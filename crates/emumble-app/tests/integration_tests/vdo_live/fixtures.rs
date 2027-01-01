use std::sync::Arc;

use emumble_app::services::{
    LiveServices, NoopShortcutHost, VdoAudioBridge, VdoDecodedFrameStore, VdoMediaBridge,
};
use emumble_audio::MockAudioHal;
use emumble_core::NoopUiWaker;
use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use emumble_core::events::{
    ChatTarget, MumbleChannel, MumbleServerConfig, MumbleServerSnapshot, MumbleUser, RichTextBlock,
    RichTextBlockKind, RichTextSpan, RichTextStyle, SanitizedTextMessage, VdoChannelSwitchPolicy,
    VdoPublishStartDto, VdoVideoCodecDto,
};
use emumble_media::{LiveMediaPipeline, MockLoopbackHal, MockScreenCaptureHal, VideoCodecKind};
use emumble_mumble::LiveMumbleConfig;
use emumble_vdo::protocol::sanitize::PasswordMode;
use emumble_vdo::{
    LiveVdoCoordinator, VdoCoordinator, VdoInboundAudioSink, VdoInboundVideoSink,
    VdoKeyframeRequestSink, VdoPublishRequest, VdoRoomId, VdoSignalingConfig, VdoVideoCodec,
};

pub(super) fn make_user(session: u32, name: &str, channel_id: u32) -> MumbleUser {
    MumbleUser {
        session,
        user_id: Some(session),
        name: name.to_owned(),
        channel_id,
        self_mute: false,
        self_deaf: false,
        mute: false,
        deaf: false,
        suppress: false,
        priority_speaker: false,
        recording: false,
        comment_html: None,
        comment_spans: Vec::new(),
        cert_hash: None,
    }
}

pub(super) fn make_snapshot(own_session: u32, channel_id: u32) -> MumbleServerSnapshot {
    MumbleServerSnapshot {
        own_session,
        channels: vec![MumbleChannel {
            id: channel_id,
            parent_id: Some(0),
            name: "ShareRoom".to_owned(),
            description_html: None,
            description_spans: Vec::new(),
            links: Vec::new(),
            temporary: false,
            position: 0,
            max_users: 0,
            is_enter_restricted: false,
            can_enter: true,
        }],
        users: vec![
            make_user(1, "alice", channel_id),
            make_user(2, "bob", channel_id),
        ],
        config: MumbleServerConfig {
            allow_html: false,
            message_length: Some(5000),
            ..MumbleServerConfig::default()
        },
        permissions: Vec::new(),
    }
}

pub(super) fn make_announcement_msg(
    actor_session: u32,
    channel_id: u32,
    stream_id: &str,
) -> SanitizedTextMessage {
    let url = format!(
        "https://vdo.ninja/?view={stream_id}&room=emumble_ch_{channel_id}#emumble=v1;op=start;sid={stream_id};lbl=Bob%20Screen;q=720p30;a=1;pw=1;np=0;r=emumble_ch_{channel_id}"
    );
    let text = format!("Screen Share: Bob Screen [720p30, Audio, Locked] {url}");
    SanitizedTextMessage {
        actor_session: Some(actor_session),
        target: ChatTarget {
            channels: vec![channel_id],
            ..ChatTarget::default()
        },
        html: text.clone(),
        spans: vec![RichTextBlock {
            kind: RichTextBlockKind::Paragraph,
            spans: vec![RichTextSpan {
                text,
                style: RichTextStyle::default(),
                link_href: None,
            }],
        }],
    }
}

pub(super) struct BobPublisherHarness {
    pub vdo: Arc<LiveVdoCoordinator>,
    pub cap: Arc<MockScreenCaptureHal>,
    pub lb: Arc<MockLoopbackHal>,
    pub media: Arc<LiveMediaPipeline>,
    pub bridge: Arc<VdoMediaBridge>,
    pub audio: Arc<VdoAudioBridge>,
    pub codec_kind: VideoCodecKind,
    pub vdo_codec: VdoVideoCodec,
    pub dto_codec: VdoVideoCodecDto,
}

impl BobPublisherHarness {
    pub fn new() -> Self {
        let vdo = Arc::new(LiveVdoCoordinator::new());
        let cap = Arc::new(MockScreenCaptureHal::new());
        let lb = Arc::new(MockLoopbackHal::new());
        let media = Arc::new(LiveMediaPipeline::with_hals(cap.clone(), lb.clone()));
        let frames = Arc::new(VdoDecodedFrameStore::new());
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let bridge = Arc::new(VdoMediaBridge::new(
            Arc::clone(&media),
            Arc::clone(&vdo),
            frames,
            tx,
            Arc::new(NoopUiWaker),
        ));
        let audio_engine = Arc::new(emumble_audio::LiveAudioEngine::with_hal(Arc::new(
            MockAudioHal::new(),
        )));
        let audio = Arc::new(VdoAudioBridge::new(audio_engine, Arc::clone(&vdo)));
        vdo.set_keyframe_sink(Some(Arc::clone(&bridge) as Arc<dyn VdoKeyframeRequestSink>));
        vdo.set_video_sink(Some(Arc::clone(&bridge) as Arc<dyn VdoInboundVideoSink>));
        vdo.set_audio_sink(Some(Arc::clone(&audio) as Arc<dyn VdoInboundAudioSink>));

        let codec_kind = bridge.resolve_codec(None);
        let (vdo_codec, dto_codec) = match codec_kind {
            VideoCodecKind::Vp8 => (VdoVideoCodec::Vp8, VdoVideoCodecDto::Vp8),
            VideoCodecKind::Vp9 => (VdoVideoCodec::Vp9, VdoVideoCodecDto::Vp9),
            VideoCodecKind::Av1 => (VdoVideoCodec::Av1, VdoVideoCodecDto::Av1),
            VideoCodecKind::H264 => (VdoVideoCodec::H264, VdoVideoCodecDto::H264),
        };
        Self {
            vdo,
            cap,
            lb,
            media,
            bridge,
            audio,
            codec_kind,
            vdo_codec,
            dto_codec,
        }
    }

    pub fn publish_dto(&self) -> VdoPublishStartDto {
        VdoPublishStartDto {
            source_id: "mock-monitor-0".to_owned(),
            label: "Bob Screen".to_owned(),
            channel_id: Some(10),
            preset: VdoPreset::Custom { bitrate_kbps: 800 },
            encoder: VdoEncoderPreference::Software,
            codec: Some(self.dto_codec),
            include_system_audio: true,
            password: None,
            no_password: true,
            include_password_in_invite: false,
            channel_switch_policy: VdoChannelSwitchPolicy::TearDown,
        }
    }

    pub async fn start(&self, sig_cfg: VdoSignalingConfig, stream_id: &str) {
        let rid = VdoRoomId::new("emumble_ch_10").unwrap();
        self.vdo.join_room(sig_cfg, rid.clone()).await.unwrap();
        self.vdo
            .start_publish_with_options(
                VdoPublishRequest {
                    room_id: rid,
                    stream_id: stream_id.to_owned(),
                    label: "Bob Screen".to_owned(),
                    channel_id: Some(10),
                    has_audio: true,
                    password: Some("secret_pw".to_owned()),
                    preferred_codec: Some(self.vdo_codec),
                },
                PasswordMode::Custom("secret_pw".to_owned()),
            )
            .await
            .unwrap();
        self.bridge
            .start_outbound(
                &self.publish_dto(),
                stream_id.to_owned(),
                None,
                self.codec_kind,
            )
            .unwrap();
        self.audio.start_outbound(&self.media).unwrap();
    }
}

pub(super) fn alice_in_memory(waker: Arc<crate::helpers::CountingWaker>) -> LiveServices {
    LiveServices::in_memory_with_audio(
        waker,
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::new())),
        Arc::new(NoopShortcutHost),
    )
    .expect("alice LiveServices")
}
