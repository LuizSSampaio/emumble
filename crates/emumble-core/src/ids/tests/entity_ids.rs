use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use super::super::{IdentityId, ServerId};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct IdWrapper<T> {
    id: T,
}

#[test]
fn server_id_and_identity_id_validation_and_serde() {
    let srv = ServerId::parse("A_B-123").expect("valid ServerId");
    assert_eq!(srv.as_str(), "A_B-123");
    assert_eq!(AsRef::<str>::as_ref(&srv), "A_B-123");
    assert_eq!(srv.to_string(), "A_B-123");
    assert_eq!("A_B-123".parse::<ServerId>().expect("FromStr"), srv);
    assert_eq!(
        ServerId::try_from("abc").expect("TryFrom &str").as_str(),
        "abc"
    );
    assert_eq!(
        ServerId::try_from("abc".to_owned())
            .expect("TryFrom String")
            .into_inner(),
        "abc"
    );
    assert_eq!(String::from(srv.clone()), "A_B-123");

    let id = IdentityId::parse("A_B-123").expect("valid IdentityId");
    assert_eq!(id.as_str(), "A_B-123");
    assert_eq!(AsRef::<str>::as_ref(&id), "A_B-123");
    assert_eq!(id.to_string(), "A_B-123");
    assert_eq!("A_B-123".parse::<IdentityId>().expect("FromStr"), id);
    assert_eq!(
        IdentityId::try_from("abc").expect("TryFrom &str").as_str(),
        "abc"
    );
    assert_eq!(
        IdentityId::try_from("abc".to_owned())
            .expect("TryFrom String")
            .into_inner(),
        "abc"
    );
    assert_eq!(String::from(id.clone()), "A_B-123");

    let srv_v4 = ServerId::new_v4();
    let id_v4 = IdentityId::new_v4();
    assert_eq!(
        srv_v4
            .to_string()
            .parse::<ServerId>()
            .expect("uuid ServerId"),
        srv_v4
    );
    assert_eq!(
        id_v4
            .to_string()
            .parse::<IdentityId>()
            .expect("uuid IdentityId"),
        id_v4
    );

    let srv_json = serde_json::to_string(&srv_v4).expect("serialize ServerId json");
    assert_eq!(
        serde_json::from_str::<ServerId>(&srv_json).expect("deserialize ServerId json"),
        srv_v4
    );
    let id_json = serde_json::to_string(&id_v4).expect("serialize IdentityId json");
    assert_eq!(
        serde_json::from_str::<IdentityId>(&id_json).expect("deserialize IdentityId json"),
        id_v4
    );

    let srv_toml = toml::to_string(&IdWrapper { id: srv_v4.clone() }).expect("toml ServerId");
    assert_eq!(
        toml::from_str::<IdWrapper<ServerId>>(&srv_toml)
            .expect("deserialize ServerId toml")
            .id,
        srv_v4
    );
    let id_toml = toml::to_string(&IdWrapper { id: id_v4.clone() }).expect("toml IdentityId");
    assert_eq!(
        toml::from_str::<IdWrapper<IdentityId>>(&id_toml)
            .expect("deserialize IdentityId toml")
            .id,
        id_v4
    );

    let invalid = [
        "",
        ".",
        "..",
        "../cert",
        "a/b",
        "a\\b",
        "id with space",
        " id",
        "id\0",
        "id.pem",
        "café",
    ];

    for raw in invalid {
        assert!(
            ServerId::new(raw).is_err(),
            "ServerId::new accepted {raw:?}"
        );
        assert!(
            ServerId::parse(raw).is_err(),
            "ServerId::parse accepted {raw:?}"
        );
        assert!(
            raw.parse::<ServerId>().is_err(),
            "ServerId FromStr accepted {raw:?}"
        );
        assert!(
            ServerId::try_from(raw).is_err(),
            "ServerId TryFrom<&str> accepted {raw:?}"
        );
        assert!(
            ServerId::try_from(raw.to_owned()).is_err(),
            "ServerId TryFrom<String> accepted {raw:?}"
        );

        assert!(
            IdentityId::new(raw).is_err(),
            "IdentityId::new accepted {raw:?}"
        );
        assert!(
            IdentityId::parse(raw).is_err(),
            "IdentityId::parse accepted {raw:?}"
        );
        assert!(
            raw.parse::<IdentityId>().is_err(),
            "IdentityId FromStr accepted {raw:?}"
        );
        assert!(
            IdentityId::try_from(raw).is_err(),
            "IdentityId TryFrom<&str> accepted {raw:?}"
        );
        assert!(
            IdentityId::try_from(raw.to_owned()).is_err(),
            "IdentityId TryFrom<String> accepted {raw:?}"
        );

        let json_payload = serde_json::to_string(raw).expect("json string");
        assert!(
            serde_json::from_str::<ServerId>(&json_payload).is_err(),
            "JSON ServerId accepted {raw:?}"
        );
        assert!(
            serde_json::from_str::<IdentityId>(&json_payload).is_err(),
            "JSON IdentityId accepted {raw:?}"
        );

        let toml_payload = format!("id = {json_payload}\n");
        assert!(
            toml::from_str::<IdWrapper<ServerId>>(&toml_payload).is_err(),
            "TOML ServerId accepted {raw:?}"
        );
        assert!(
            toml::from_str::<IdWrapper<IdentityId>>(&toml_payload).is_err(),
            "TOML IdentityId accepted {raw:?}"
        );
    }

    let btree: BTreeSet<ServerId> = [
        ServerId::parse("b").expect("b"),
        ServerId::parse("a").expect("a"),
        ServerId::parse("a").expect("a dup"),
    ]
    .into_iter()
    .collect();
    assert_eq!(btree.len(), 2);

    let hash_set: HashSet<IdentityId> = [
        IdentityId::parse("x").expect("x"),
        IdentityId::parse("x").expect("x dup"),
        IdentityId::parse("y").expect("y"),
    ]
    .into_iter()
    .collect();
    assert_eq!(hash_set.len(), 2);
}
