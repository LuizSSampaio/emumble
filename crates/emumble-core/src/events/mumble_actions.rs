use serde::{Deserialize, Serialize};

use super::mumble_state::RichTextBlock;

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
