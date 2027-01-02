use emumble_core::events::{AdminUserAction, ChannelCreateSpec, ChannelEditSpec};
use emumble_mumble::session::{
    apply_admin_user_action, create_channel, edit_channel, register_self, remove_channel,
    update_registered_user,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;

use crate::mock_server::{MockMumbleServer, connect_client, decode_msg};

#[tokio::test]
async fn admin_move_register_channel_crud_and_user_list() {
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

        let mut seen_move = false;
        let mut seen_reg_target = false;
        let mut seen_reg_self = false;
        let mut seen_create = false;
        let mut seen_edit = false;
        let mut seen_rm_ch = false;
        let mut seen_rename = false;
        let mut seen_unreg = false;

        while !(seen_move
            && seen_reg_target
            && seen_reg_self
            && seen_create
            && seen_edit
            && seen_rm_ch
            && seen_rename
            && seen_unreg)
        {
            let frame = conn.recv_non_ping().await.expect("expected control frame");
            match MessageType::from_u16(frame.kind) {
                Some(MessageType::UserState) => {
                    let u = decode_msg::<proto::UserState>(&frame);
                    if u.channel_id == Some(4) {
                        seen_move = true;
                    } else if u.session == Some(5) && u.user_id == Some(0) {
                        seen_reg_target = true;
                    } else if u.session == Some(1) && u.user_id == Some(0) {
                        seen_reg_self = true;
                    }
                }
                Some(MessageType::ChannelState) => {
                    let ch = decode_msg::<proto::ChannelState>(&frame);
                    if ch.channel_id.is_none() && ch.name.as_deref() == Some("Squad") {
                        assert_eq!(ch.temporary, Some(true));
                        seen_create = true;
                    } else if ch.channel_id == Some(4) {
                        assert_eq!(ch.links_add, vec![2]);
                        seen_edit = true;
                    }
                }
                Some(MessageType::ChannelRemove) => {
                    assert_eq!(decode_msg::<proto::ChannelRemove>(&frame).channel_id, 4);
                    seen_rm_ch = true;
                }
                Some(MessageType::UserList) => {
                    let ul = decode_msg::<proto::UserList>(&frame);
                    if ul.users[0].name.as_deref() == Some("Renamed") {
                        seen_rename = true;
                    } else if ul.users[0].user_id == 9 && ul.users[0].name.is_none() {
                        seen_unreg = true;
                    }
                }
                other => panic!("unexpected frame {other:?}"),
            }
        }

        let _ = conn.recv_frame().await;
    });

    let client = connect_client(port, "SuperUser", None).await;

    apply_admin_user_action(&client.handle, 5, AdminUserAction::MoveToChannel(4)).expect("move");
    apply_admin_user_action(&client.handle, 5, AdminUserAction::Register).expect("register target");
    register_self(&client.handle).expect("register self");

    assert!(
        create_channel(
            &client.handle,
            &ChannelCreateSpec {
                parent_id: 0,
                name: "   ".to_owned(),
                description: None,
                temporary: false,
                position: 0,
                max_users: None,
            }
        )
        .is_err()
    );
    create_channel(
        &client.handle,
        &ChannelCreateSpec {
            parent_id: 0,
            name: "Squad".to_owned(),
            description: Some("Team".to_owned()),
            temporary: true,
            position: 2,
            max_users: Some(10),
        },
    )
    .expect("create channel");

    edit_channel(
        &client.handle,
        &ChannelEditSpec {
            channel_id: 4,
            name: Some("Squad Alpha".to_owned()),
            description: None,
            position: Some(3),
            max_users: None,
            links_add: vec![2],
            links_remove: vec![],
        },
    )
    .expect("edit channel");

    assert!(remove_channel(&client.handle, 0).is_err());
    remove_channel(&client.handle, 4).expect("remove channel");

    update_registered_user(&client.handle, 9, Some("Renamed")).expect("rename");
    update_registered_user(&client.handle, 9, None).expect("unregister");

    client.handle.disconnect();
    server_task.await.expect("server task");
}
