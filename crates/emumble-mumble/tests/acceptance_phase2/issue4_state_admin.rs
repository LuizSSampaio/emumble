//! Acceptance tests for Issue #4: Admin actions, ban lists, and channel CRUD.

use std::sync::Arc;
use std::time::Duration;

use emumble_core::events::{
    AdminUserAction, AppEvent, ChannelCreateSpec, ChannelEditSpec, MumbleBanEntry,
};
use emumble_mumble::{
    InMemoryTofuStore, MumbleClient, MumbleConnectRequest, NoopClientIdentityProvider,
    TofuTrustStore,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;
use prost::Message;

use super::harness::make_client;
use super::mock_server::MockMumbleServer;

#[tokio::test]
async fn admin_moderation_ban_list_and_channel_crud() {
    let server = Arc::new(MockMumbleServer::start(None).await);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();
    let (client, mut rx) = make_client(store, Arc::new(NoopClientIdentityProvider));

    let srv = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let mut conn = server.accept_tls().await.unwrap();
            conn.complete_login(&server, 1, 72_000, "admin").await;

            let (mut kick, mut ban, mut qban, mut rban) = (false, false, false, false);
            let (mut mute, mut deaf, mut sup, mut prio, mut mv, mut reg) =
                (false, false, false, false, false, false);
            let (mut ch_new, mut ch_edit, mut ch_del) = (false, false, false);

            while !(kick
                && ban
                && qban
                && rban
                && mute
                && deaf
                && sup
                && prio
                && mv
                && reg
                && ch_new
                && ch_edit
                && ch_del)
            {
                let f = conn.recv_non_ping().await.unwrap();
                match MessageType::from_u16(f.kind) {
                    Some(MessageType::UserRemove) => {
                        let rm = proto::UserRemove::decode(f.payload).unwrap();
                        if rm.session == 5 {
                            assert_eq!(rm.ban, Some(false));
                            kick = true;
                        } else if rm.session == 6 {
                            assert_eq!((rm.ban, rm.reason.as_deref()), (Some(true), Some("spam")));
                            ban = true;
                        }
                    }
                    Some(MessageType::BanList) => {
                        let bl = proto::BanList::decode(f.payload).unwrap();
                        if bl.query == Some(true) {
                            qban = true;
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
                            rban = true;
                        }
                    }
                    Some(MessageType::UserState) => {
                        let u = proto::UserState::decode(f.payload).unwrap();
                        if u.mute == Some(true) && u.deaf.is_none() {
                            mute = true;
                        } else if u.deaf == Some(true) {
                            deaf = true;
                        } else if u.suppress == Some(true) {
                            sup = true;
                        } else if u.priority_speaker == Some(true) {
                            prio = true;
                        } else if u.channel_id == Some(3) {
                            mv = true;
                        } else if u.user_id == Some(0) {
                            reg = true;
                        }
                    }
                    Some(MessageType::ChannelState) => {
                        let ch = proto::ChannelState::decode(f.payload).unwrap();
                        if ch.channel_id.is_none() {
                            assert_eq!(ch.name.as_deref(), Some("Squad"));
                            assert_eq!(ch.temporary, Some(true));
                            ch_new = true;
                        } else {
                            assert_eq!(ch.channel_id, Some(3));
                            assert_eq!(ch.links_add, vec![0]);
                            ch_edit = true;
                        }
                    }
                    Some(MessageType::ChannelRemove) => {
                        let cr = proto::ChannelRemove::decode(f.payload).unwrap();
                        assert_eq!(cr.channel_id, 3);
                        ch_del = true;
                    }
                    other => panic!("unexpected frame {other:?}"),
                }
            }
            let _ = conn.recv_frame().await;
        }
    });

    client
        .connect(MumbleConnectRequest::new(endpoint, "SuperUser"))
        .await
        .unwrap();

    client.kick_user(5, Some("warn")).unwrap();
    client.ban_user(6, Some("spam")).unwrap();
    client.query_ban_list().unwrap();
    while let Ok(ev) = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
        if matches!(ev, Some(AppEvent::BanListReceived(_))) {
            break;
        }
    }
    client
        .replace_ban_list(&[MumbleBanEntry {
            address_cidr: "198.51.100.0".to_owned(),
            mask_bits: 24,
            name: Some("spammer".to_owned()),
            hash: None,
            reason: Some("spam".to_owned()),
            start: None,
            duration_secs: Some(600),
        }])
        .unwrap();

    for action in [
        AdminUserAction::SetMute(true),
        AdminUserAction::SetDeaf(true),
        AdminUserAction::SetSuppress(true),
        AdminUserAction::SetPrioritySpeaker(true),
        AdminUserAction::MoveToChannel(3),
        AdminUserAction::Register,
    ] {
        client.admin_user(5, action).unwrap();
    }

    client
        .create_channel(&ChannelCreateSpec {
            parent_id: 0,
            name: "Squad".to_owned(),
            description: Some("Temp squad".to_owned()),
            temporary: true,
            position: 10,
            max_users: Some(8),
        })
        .unwrap();
    client
        .edit_channel(&ChannelEditSpec {
            channel_id: 3,
            name: Some("Squad-Renamed".to_owned()),
            description: None,
            position: Some(20),
            max_users: None,
            links_add: vec![0],
            links_remove: vec![],
        })
        .unwrap();
    client.remove_channel(3).unwrap();

    srv.await.unwrap();
    client.disconnect().await.unwrap();
}
