use emumble_core::events::ChatTarget;

use super::plain_sanitized_message;
use crate::discovery::markup::{
    DEFAULT_VDO_HOSTS, parse_vdo_messages, parse_vdo_messages_with_hosts, parse_vdo_url,
};
use crate::protocol::sanitize::PasswordMode;

#[test]
fn parse_vdo_url_conflicts_password_fragments_and_punctuated_links() {
    assert!(
        parse_vdo_url(
            "https://vdo.ninja/?view=cam&room=alpha#emumble=v1;op=start;sid=cam;r=beta",
            DEFAULT_VDO_HOSTS,
        )
        .is_none()
    );

    let unlocked = parse_vdo_url(
        "https://vdo.ninja/?view=cam_frag#emumble=v1;op=start;sid=cam_frag;lbl=Line%0AOne%20;a=0;pw=0;np=1",
        DEFAULT_VDO_HOSTS,
    )
    .expect("fragment link");
    assert_eq!(unlocked.label, "LineOne");
    assert!(!unlocked.password_protected);
    assert!(unlocked.unlocked);
    assert_eq!(unlocked.password_mode, Some(PasswordMode::Disabled));

    let custom = parse_vdo_url(
        "https://vdo.ninja/?view=cam_pw&password=false#emumble=v1;op=start;sid=cam_pw;pw=1;np=0",
        DEFAULT_VDO_HOSTS,
    )
    .expect("literal false custom password");
    assert!(custom.password_protected && custom.unlocked);
    assert_eq!(
        custom.password_mode,
        Some(PasswordMode::Custom("false".to_owned()))
    );

    let disabled = parse_vdo_url(
        "https://vdo.ninja/?view=cam_np&password=false#emumble=v1;op=start;sid=cam_np;pw=0;np=1",
        DEFAULT_VDO_HOSTS,
    )
    .expect("disabled fragment");
    assert!(!disabled.password_protected);
    assert_eq!(disabled.password_mode, Some(PasswordMode::Disabled));

    let text = "watch (https://vdo.ninja/?view=cam_1), and https://vdo.ninja/?view=cam_1.";
    let parsed = parse_vdo_messages(&plain_sanitized_message(
        Some(1),
        ChatTarget::default(),
        text,
    ));
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].stream_id, "cam_1");

    let custom_host = plain_sanitized_message(
        Some(2),
        ChatTarget::default(),
        "https://vdo.internal.lan/?view=lan_cam",
    );
    assert!(parse_vdo_messages(&custom_host).is_empty());
    let matched = parse_vdo_messages_with_hosts(&custom_host, &["VDO.Internal.LAN"]);
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].stream_id, "lan_cam");
}
