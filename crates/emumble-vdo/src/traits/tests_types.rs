//! Unit tests for VDO.ninja secret redaction and stream announcement conversions.

use super::{
    StreamAnnouncement, VdoError, VdoIceServer, VdoPublishRequest, VdoRole, VdoRoomId,
    VdoStreamInfo, VdoStreamState, VdoSubscribeRequest, VdoVideoCodec,
};

#[test]
fn secret_redaction_in_debug() {
    let ice = VdoIceServer {
        urls: vec!["turn:turn.example.com:3478".to_owned()],
        username: Some("alice".to_owned()),
        credential: Some("turn-secret-xyz".to_owned()),
    };
    let ice_dbg = format!("{ice:?}");
    assert!(!ice_dbg.contains("turn-secret-xyz"));
    assert!(ice_dbg.contains("[REDACTED]"));

    let ice_none = VdoIceServer {
        urls: vec!["stun:stun.example.com:3478".to_owned()],
        username: None,
        credential: None,
    };
    assert!(!format!("{ice_none:?}").contains("[REDACTED]"));

    let room = VdoRoomId::parse("room-1").unwrap();
    let pub_req = VdoPublishRequest {
        room_id: room.clone(),
        stream_id: "stream-1".to_owned(),
        label: "Desktop".to_owned(),
        channel_id: Some(7),
        has_audio: true,
        password: Some("pub-secret-123".to_owned()),
        preferred_codec: Some(VdoVideoCodec::H264),
    };
    let pub_dbg = format!("{pub_req:?}");
    assert!(!pub_dbg.contains("pub-secret-123"));
    assert!(pub_dbg.contains("[REDACTED]"));

    let pub_none = VdoPublishRequest {
        password: None,
        ..pub_req
    };
    assert!(!format!("{pub_none:?}").contains("[REDACTED]"));

    let sub_req = VdoSubscribeRequest {
        room_id: room,
        stream_id: "stream-1".to_owned(),
        password: Some("sub-secret-456".to_owned()),
    };
    let sub_dbg = format!("{sub_req:?}");
    assert!(!sub_dbg.contains("sub-secret-456"));
    assert!(sub_dbg.contains("[REDACTED]"));

    let sub_none = VdoSubscribeRequest {
        password: None,
        ..sub_req
    };
    assert!(!format!("{sub_none:?}").contains("[REDACTED]"));
}

#[test]
fn stream_announcement_and_info_conversions() {
    let ann = StreamAnnouncement {
        stream_id: "screen-1".to_owned(),
        label: "Main Monitor".to_owned(),
        channel_id: 42,
        has_audio: true,
        password_protected: true,
    };
    let room = VdoRoomId::parse("lobby").unwrap();
    let info = VdoStreamInfo::from_announcement(&ann, room.clone(), VdoRole::Subscribe)
        .expect("valid stream info");
    assert_eq!(info.channel_id, Some(42));
    assert_eq!(info.state, VdoStreamState::Announced);
    assert_eq!(info.to_announcement(), Some(ann.clone()));
    assert_eq!(StreamAnnouncement::try_from(&info).unwrap(), ann);

    let no_channel = VdoStreamInfo {
        channel_id: None,
        ..info.clone()
    };
    assert!(no_channel.to_announcement().is_none());
    assert!(matches!(
        StreamAnnouncement::try_from(&no_channel),
        Err(VdoError::Validation(_))
    ));
    assert_eq!(StreamAnnouncement::from_stream_info(&no_channel, 42), ann);

    let mut bad = info;
    bad.width = Some(0);
    assert!(bad.validate().is_err());
    bad.width = Some(1920);
    bad.peer_id = Some("   ".to_owned());
    assert!(bad.validate().is_err());
    bad.peer_id = None;
    bad.stream_id = "bad/id".to_owned();
    assert!(bad.validate().is_err());
    bad.stream_id = "ok-1".to_owned();
    bad.label = "   ".to_owned();
    assert!(bad.validate().is_err());
}
