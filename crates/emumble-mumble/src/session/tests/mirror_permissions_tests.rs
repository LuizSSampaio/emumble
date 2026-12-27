use std::collections::BTreeMap;

use mumble_client_protocol::{Channel, ServerInfo, proto};

use crate::session::ServerStateMirror;

#[test]
fn mirror_permissions_update_flush_merge_and_channel_update_sanitization() {
    let mut mirror = ServerStateMirror::new();
    mirror.apply_server_config(proto::ServerConfig {
        allow_html: Some(true),
        ..Default::default()
    });

    let mapped = mirror.apply_channel_updated(&Channel {
        id: 7,
        parent: Some(0),
        name: "Lobby".to_owned(),
        description: Some("<b>Hi</b><script>x()</script>".to_owned()),
        is_enter_restricted: false,
        can_enter: Some(true),
        ..Default::default()
    });
    assert_eq!(mapped.description_html.as_deref(), Some("<b>Hi</b>"));
    assert!(mirror.raw_state().channels.contains_key(&7));

    let mut seed = BTreeMap::new();
    seed.insert(7, 0b101_u32);
    seed.insert(8, 0b010_u32);
    assert_eq!(
        mirror.apply_permissions_update(None, true, Some(&seed)),
        vec![(7, 0b101), (8, 0b010)]
    );
    assert_eq!(
        mirror.apply_permissions_update(Some(8), false, None),
        vec![(8, 0b010)]
    );
    assert_eq!(
        mirror.apply_permissions_update(Some(9), false, None),
        vec![(9, 0)]
    );
    assert_eq!(mirror.permissions_for(9), Some(0));

    let mut latest = BTreeMap::new();
    latest.insert(10, 0x1_u32);
    latest.insert(11, 0x2_u32);
    assert_eq!(
        mirror.apply_permissions_update(Some(11), true, Some(&latest)),
        vec![(11, 0x2)]
    );
    assert_eq!(mirror.permissions_for(7), None);
    assert_eq!(mirror.permissions_for(11), Some(0x2));

    assert!(mirror.apply_permissions_update(None, true, None).is_empty());
    assert_eq!(mirror.permissions_for(10), None);

    let info_cfg = mirror.apply_server_info(&ServerInfo {
        allow_html: Some(false),
        welcome_text: Some("<b>x</b>".to_owned()),
        ..Default::default()
    });
    assert_eq!(
        info_cfg.welcome_text_html.as_deref(),
        Some("&lt;b&gt;x&lt;/b&gt;")
    );
}
