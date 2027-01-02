use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerPingSummary {
    pub version: String,
    pub users: u32,
    pub max_users: u32,
    pub allowed_bandwidth: u32,
    pub rtt_ms: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RichTextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichTextSpan {
    pub text: String,
    pub style: RichTextStyle,
    #[serde(default)]
    pub link_href: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RichTextBlockKind {
    Paragraph,
    Quote,
    CodeBlock,
    ListItem,
    LineBreak,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichTextBlock {
    pub kind: RichTextBlockKind,
    pub spans: Vec<RichTextSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MumbleChannel {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub name: String,
    pub description_html: Option<String>,
    pub description_spans: Vec<RichTextBlock>,
    pub links: Vec<u32>,
    pub temporary: bool,
    pub position: i32,
    pub max_users: u32,
    pub is_enter_restricted: bool,
    pub can_enter: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MumbleUser {
    pub session: u32,
    pub user_id: Option<u32>,
    pub name: String,
    pub channel_id: u32,
    pub self_mute: bool,
    pub self_deaf: bool,
    pub mute: bool,
    pub deaf: bool,
    pub suppress: bool,
    pub priority_speaker: bool,
    pub recording: bool,
    pub comment_html: Option<String>,
    pub comment_spans: Vec<RichTextBlock>,
    pub cert_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MumbleServerConfig {
    pub max_bandwidth: Option<u32>,
    pub allow_html: bool,
    pub message_length: Option<u32>,
    pub image_message_length: Option<u32>,
    pub max_users: Option<u32>,
    pub recording_allowed: bool,
    pub welcome_text_html: Option<String>,
    pub welcome_spans: Vec<RichTextBlock>,
    pub suggest_version: Option<u32>,
    pub suggest_positional: Option<bool>,
    pub suggest_push_to_talk: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MumbleServerSnapshot {
    pub own_session: u32,
    pub config: MumbleServerConfig,
    pub channels: Vec<MumbleChannel>,
    pub users: Vec<MumbleUser>,
    pub permissions: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MumblePermissionDenied {
    pub reason: Option<String>,
    pub permission: Option<u32>,
    pub channel_id: Option<u32>,
    pub target_session: Option<u32>,
    pub deny_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MumbleUserStats {
    pub session: u32,
    pub certificates_sha1: Vec<String>,
    pub strong_certificate: bool,
    pub onlinesecs: Option<u32>,
    pub idlesecs: Option<u32>,
    pub version: Option<String>,
    pub os: Option<String>,
    pub os_version: Option<String>,
    pub address_display: Option<String>,
    pub bandwidth: Option<u32>,
    pub udp_packets_from_client: Option<u32>,
    pub tcp_packets_from_client: Option<u32>,
    pub udp_packets_from_server: Option<u32>,
    pub tcp_packets_from_server: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MumbleRegisteredUser {
    pub user_id: u32,
    pub name: String,
    pub last_seen: Option<String>,
    pub last_channel: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MumbleBanEntry {
    pub address_cidr: String,
    pub mask_bits: u32,
    pub name: Option<String>,
    pub hash: Option<String>,
    pub reason: Option<String>,
    pub start: Option<String>,
    pub duration_secs: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceTransportKind {
    Udp,
    TcpTunnel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceLinkMetrics {
    pub transport: VoiceTransportKind,
    pub rtt_ms: Option<u32>,
    pub packets_good: u32,
    pub packets_late: u32,
    pub packets_lost: u32,
    pub resync_count: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatTarget {
    pub sessions: Vec<u32>,
    pub channels: Vec<u32>,
    pub trees: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizedTextMessage {
    pub actor_session: Option<u32>,
    pub target: ChatTarget,
    pub html: String,
    pub spans: Vec<RichTextBlock>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "action", content = "value", rename_all = "snake_case")]
pub enum AdminUserAction {
    SetMute(bool),
    SetDeaf(bool),
    SetSuppress(bool),
    SetPrioritySpeaker(bool),
    MoveToChannel(u32),
    Register,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelCreateSpec {
    pub parent_id: u32,
    pub name: String,
    pub description: Option<String>,
    pub temporary: bool,
    pub position: i32,
    pub max_users: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelEditSpec {
    pub channel_id: u32,
    pub name: Option<String>,
    pub description: Option<String>,
    pub position: Option<i32>,
    pub max_users: Option<u32>,
    pub links_add: Vec<u32>,
    pub links_remove: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceTargetChannelSpec {
    pub channel_id: u32,
    pub children: bool,
    pub links: bool,
    pub group: Option<String>,
}
