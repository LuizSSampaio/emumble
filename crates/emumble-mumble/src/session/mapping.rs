//! Pure mappings between `mumble-client-protocol` models and `emumble-core` DTOs.

use std::net::IpAddr;

use emumble_core::events::{
    ChatTarget, MumbleBanEntry, MumbleChannel, MumblePermissionDenied, MumbleRegisteredUser,
    MumbleServerConfig, MumbleUser, MumbleUserStats, SanitizedTextMessage,
};
use mumble_client_protocol::ban::read_address;
use mumble_client_protocol::version::MumbleVersion;
use mumble_client_protocol::{
    Ban, Channel, PermissionDenied, RegisteredUser, ServerInfo, TextMessage, TextTarget, User,
    format_start, proto,
};
use sha1::{Digest, Sha1};

use super::SessionError;
use crate::html::sanitize_and_parse;

pub(crate) fn map_channel(ch: &Channel, allow_html: bool) -> MumbleChannel {
    let (description_html, description_spans) = match ch.description.as_deref() {
        Some(raw) => {
            let (html, spans) = sanitize_and_parse(raw, allow_html);
            (Some(html), spans)
        }
        None => (None, Vec::new()),
    };

    MumbleChannel {
        id: ch.id,
        parent_id: ch.parent,
        name: ch.name.clone(),
        description_html,
        description_spans,
        links: ch.links.iter().copied().collect(),
        temporary: ch.temporary,
        position: ch.position,
        max_users: ch.max_users.unwrap_or(0),
        is_enter_restricted: ch.is_enter_restricted,
        can_enter: ch.can_enter.unwrap_or(!ch.is_enter_restricted),
    }
}

pub(crate) fn map_user(user: &User, allow_html: bool) -> MumbleUser {
    let (comment_html, comment_spans) = match user.comment.as_deref() {
        Some(raw) => {
            let (html, spans) = sanitize_and_parse(raw, allow_html);
            (Some(html), spans)
        }
        None => (None, Vec::new()),
    };

    MumbleUser {
        session: user.session,
        user_id: user.user_id,
        name: user.name.clone(),
        channel_id: user.channel_id,
        self_mute: user.self_mute,
        self_deaf: user.self_deaf,
        mute: user.mute,
        deaf: user.deaf,
        suppress: user.suppress,
        priority_speaker: user.priority_speaker,
        recording: user.recording,
        comment_html,
        comment_spans,
        cert_hash: user.cert_hash.clone(),
    }
}

pub(crate) fn map_permission_denied(denied: PermissionDenied) -> MumblePermissionDenied {
    MumblePermissionDenied {
        reason: denied.reason,
        permission: denied.permission,
        channel_id: denied.channel_id,
        target_session: denied.session,
        deny_type: format!("{:?}", denied.kind),
    }
}

pub(crate) fn map_chat_target(target: &TextTarget) -> ChatTarget {
    ChatTarget {
        sessions: target.sessions.clone(),
        channels: target.channels.clone(),
        trees: target.trees.clone(),
    }
}

pub(crate) fn map_text_message(msg: &TextMessage, allow_html: bool) -> SanitizedTextMessage {
    let (html, spans) = sanitize_and_parse(&msg.message, allow_html);
    SanitizedTextMessage {
        actor_session: msg.actor,
        target: map_chat_target(&msg.target),
        html,
        spans,
    }
}

pub(crate) fn map_user_stats(stats: &proto::UserStats) -> MumbleUserStats {
    let certificates_sha1 = stats
        .certificates
        .iter()
        .map(|der| sha1_lower_hex(der))
        .collect();
    let version = stats.version.as_ref().and_then(|v| {
        MumbleVersion::from_wire(v.version_v1, v.version_v2)
            .map(|mv| mv.to_string())
            .or_else(|| v.release.clone())
    });
    let os = stats.version.as_ref().and_then(|v| v.os.clone());
    let os_version = stats.version.as_ref().and_then(|v| v.os_version.clone());
    let address_display = stats
        .address
        .as_deref()
        .and_then(read_address)
        .map(|ip| ip.to_string());

    MumbleUserStats {
        session: stats.session.unwrap_or(0),
        certificates_sha1,
        strong_certificate: stats.strong_certificate.unwrap_or(false),
        onlinesecs: stats.onlinesecs,
        idlesecs: stats.idlesecs,
        version,
        os,
        os_version,
        address_display,
        bandwidth: stats.bandwidth,
        udp_packets_from_client: stats
            .udp_packets
            .or_else(|| stats.from_client.as_ref().and_then(|s| s.good)),
        tcp_packets_from_client: stats.tcp_packets,
        udp_packets_from_server: stats.from_server.as_ref().and_then(|s| s.good),
        tcp_packets_from_server: None,
    }
}

pub(crate) fn map_registered_user(user: &RegisteredUser) -> MumbleRegisteredUser {
    MumbleRegisteredUser {
        user_id: user.user_id,
        name: user.name.clone().unwrap_or_default(),
        last_seen: user.last_seen.map(format_start),
        last_channel: user.last_channel,
    }
}

pub(crate) fn map_ban_entry(ban: &Ban) -> MumbleBanEntry {
    MumbleBanEntry {
        address_cidr: ban.address.to_string(),
        mask_bits: ban.mask,
        name: ban.name.clone(),
        hash: ban.hash.clone(),
        reason: ban.reason.clone(),
        start: ban.start.clone(),
        duration_secs: (ban.duration > 0).then_some(ban.duration),
    }
}

pub(crate) fn parse_ban_entry(entry: &MumbleBanEntry) -> Result<Ban, SessionError> {
    let raw_ip = entry
        .address_cidr
        .split_once('/')
        .map_or(entry.address_cidr.as_str(), |(ip, _)| ip)
        .trim();
    let address: IpAddr = raw_ip.parse().map_err(|err| {
        SessionError::Validation(format!(
            "invalid ban IP address '{}': {err}",
            entry.address_cidr
        ))
    })?;
    let max_bits = match address {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    };
    if entry.mask_bits > max_bits {
        return Err(SessionError::Validation(format!(
            "ban mask {} exceeds max {max_bits} for {address}",
            entry.mask_bits
        )));
    }
    Ok(Ban {
        address,
        mask: entry.mask_bits,
        name: entry.name.clone(),
        hash: entry.hash.clone(),
        reason: entry.reason.clone(),
        start: entry.start.clone(),
        duration: entry.duration_secs.unwrap_or(0),
    })
}

pub(crate) fn map_server_config(
    info: &ServerInfo,
    welcome_raw: Option<&str>,
    suggest_version: Option<u32>,
    suggest_positional: Option<bool>,
    suggest_push_to_talk: Option<bool>,
) -> MumbleServerConfig {
    let allow_html = info.allow_html.unwrap_or(false);
    let (welcome_text_html, welcome_spans) = match welcome_raw {
        Some(raw) => {
            let (html, spans) = sanitize_and_parse(raw, allow_html);
            (Some(html), spans)
        }
        None => (None, Vec::new()),
    };

    MumbleServerConfig {
        max_bandwidth: info.max_bandwidth,
        allow_html,
        message_length: info.message_length,
        image_message_length: info.image_message_length,
        max_users: info.max_users,
        recording_allowed: info.recording_allowed.unwrap_or(false),
        welcome_text_html,
        welcome_spans,
        suggest_version,
        suggest_positional,
        suggest_push_to_talk,
    }
}

fn sha1_lower_hex(bytes: &[u8]) -> String {
    let digest = Sha1::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}
