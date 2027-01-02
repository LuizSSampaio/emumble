use emumble_core::events::{AdminUserAction, AppEvent, MumbleBanEntry};
use emumble_mumble::session::{
    EventTranslator, apply_admin_user_action, ban_user, kick_user, query_ban_list, replace_ban_list,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;

use crate::mock_server::{MockMumbleServer, connect_client, decode_msg};

#[tokio::test]
async fn admin_moderation_and_ban_list() {
    let server = MockMumbleServer::start(None).await;
    let port = server.port;

    let server_task = tokio::spawn(async move {
        let mut conn = server.accept_tls().await.expect("accept tls");
        conn.complete_login_custom(
            vec![proto::ChannelState {
                channel_id: Some(0),
                name: Some("Root".to_owned()),
                ..Default::default()
            }],
            vec![],
            proto::ServerSync {
                session: Some(1),
                max_bandwidth: Some(72_000),
                welcome_text: None,
                permissions: Some(0xffff_ffff),
            },
            None,
        )
        .await;

        let mut seen_kick = false;
        let mut seen_ban = false;
        let mut seen_qban = false;
        let mut seen_rban = false;
        let mut seen_mute = false;
        let mut seen_deaf = false;
        let mut seen_sup = false;
        let mut seen_prio = false;

        while !(seen_kick
            && seen_ban
            && seen_qban
            && seen_rban
            && seen_mute
            && seen_deaf
            && seen_sup
            && seen_prio)
        {
            let frame = conn.recv_non_ping().await.expect("expected control frame");
            match MessageType::from_u16(frame.kind) {
                Some(MessageType::UserRemove) => {
                    let rm = decode_msg::<proto::UserRemove>(&frame);
                    if rm.session == 5 {
                        assert_eq!(rm.ban, Some(false));
                        seen_kick = true;
                    } else if rm.session == 6 {
                        assert_eq!((rm.ban, rm.reason.as_deref()), (Some(true), Some("flood")));
                        seen_ban = true;
                    }
                }
                Some(MessageType::BanList) => {
                    let bl = decode_msg::<proto::BanList>(&frame);
                    if bl.query == Some(true) {
                        seen_qban = true;
                        conn.send_msg(
                            MessageType::BanList,
                            &proto::BanList {
                                bans: vec![],
                                query: Some(false),
                            },
                        )
                        .await;
                    } else {
                        assert_eq!(bl.bans.len(), 1);
                        assert_eq!(bl.bans[0].mask, 120);
                        seen_rban = true;
                    }
                }
                Some(MessageType::UserState) => {
                    let u = decode_msg::<proto::UserState>(&frame);
                    if u.mute == Some(true) && u.deaf.is_none() {
                        seen_mute = true;
                    } else if u.deaf == Some(true) {
                        assert_eq!(u.mute, Some(true));
                        seen_deaf = true;
                    } else if u.suppress == Some(true) {
                        seen_sup = true;
                    } else if u.priority_speaker == Some(true) {
                        seen_prio = true;
                    }
                }
                other => panic!("unexpected frame {other:?}"),
            }
        }

        let _ = conn.recv_frame().await;
    });

    let mut client = connect_client(port, "SuperUser", None).await;
    let mut translator = EventTranslator::from_handle(&client.handle);

    kick_user(&client.handle, 5, Some("warn")).expect("kick");
    ban_user(&client.handle, 6, Some("flood")).expect("ban");
    query_ban_list(&client.handle).expect("query ban list");

    let mut got_bans = false;
    while let Some(ev) = client.events.recv().await {
        for app_ev in translator.translate_event(ev, Some(&client.handle)) {
            if matches!(app_ev, AppEvent::BanListReceived(_)) {
                got_bans = true;
            }
        }
        if got_bans {
            break;
        }
    }

    replace_ban_list(
        &client.handle,
        &[MumbleBanEntry {
            address_cidr: "192.0.2.0".to_owned(),
            mask_bits: 24,
            name: Some("flooder".to_owned()),
            hash: None,
            reason: Some("flood".to_owned()),
            start: None,
            duration_secs: Some(3600),
        }],
    )
    .expect("replace ban list");

    for action in [
        AdminUserAction::SetMute(true),
        AdminUserAction::SetDeaf(true),
        AdminUserAction::SetSuppress(true),
        AdminUserAction::SetPrioritySpeaker(true),
    ] {
        apply_admin_user_action(&client.handle, 5, action).expect("admin user action");
    }

    client.handle.disconnect();
    server_task.await.expect("server task");
}
