//! Parsing helpers for `xdg-desktop-portal` ScreenCast response payloads.

use std::collections::HashMap;

use zbus::{Array, Dict, ObjectPath, OwnedVariant, Structure, Variant};

/// First negotiated PipeWire stream returned by the portal `Start` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PortalStream {
    pub(super) node_id: u32,
    pub(super) pipewire_serial: Option<u64>,
}

pub(super) fn extract_string(map: &HashMap<String, OwnedVariant>, key: &str) -> Option<String> {
    let val = map.get(key)?;
    <&str>::try_from(val).ok().map(str::to_owned).or_else(|| {
        <&ObjectPath<'_>>::try_from(val)
            .ok()
            .map(|p| p.as_str().to_owned())
    })
}

pub(super) fn extract_first_stream(map: &HashMap<String, OwnedVariant>) -> Option<PortalStream> {
    let val = map.get("streams")?;
    let arr: &Array<'_> = <&Array<'_>>::try_from(val).ok()?;
    for item in arr.iter() {
        let Some(structure) = structure_of(item) else {
            continue;
        };
        let node_id = match structure.fields().first() {
            Some(Variant::U32(node_id)) => *node_id,
            _ => continue,
        };
        let pipewire_serial = structure
            .fields()
            .get(1)
            .and_then(|props| dict_property(props, "pipewire-serial"))
            .and_then(u64_value);
        return Some(PortalStream {
            node_id,
            pipewire_serial,
        });
    }
    None
}

fn structure_of<'v, 'a>(value: &'v Variant<'a>) -> Option<&'v Structure<'a>> {
    match value {
        Variant::Structure(structure) => Some(structure),
        Variant::Variant(inner) => match inner.as_ref() {
            Variant::Structure(structure) => Some(structure),
            _ => None,
        },
        _ => None,
    }
}

fn dict_property<'v, 'a>(value: &'v Variant<'a>, key: &str) -> Option<&'v Variant<'a>> {
    let dict = match value {
        Variant::Dict(dict) => dict,
        Variant::Variant(inner) => match inner.as_ref() {
            Variant::Dict(dict) => dict,
            _ => return None,
        },
        _ => return None,
    };
    find_dict_value(dict, key)
}

fn find_dict_value<'v, 'a>(dict: &'v Dict<'a, 'a>, key: &str) -> Option<&'v Variant<'a>> {
    for (entry_key, entry_value) in dict.iter() {
        let matches = <&str>::try_from(entry_key)
            .map(|name| name == key)
            .unwrap_or(false);
        if matches {
            return Some(unwrap_variant(entry_value));
        }
    }
    None
}

fn unwrap_variant<'v, 'a>(value: &'v Variant<'a>) -> &'v Variant<'a> {
    match value {
        Variant::Variant(inner) => unwrap_variant(inner),
        other => other,
    }
}

fn u64_value(value: &Variant<'_>) -> Option<u64> {
    match value {
        Variant::U64(v) => Some(*v),
        Variant::U32(v) => Some(u64::from(*v)),
        Variant::Variant(inner) => u64_value(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::ObjectPath;

    fn own(variant: Variant<'static>) -> OwnedVariant {
        OwnedVariant::try_from(variant).expect("owned variant")
    }

    #[test]
    fn extract_string_accepts_str_and_object_path_only() {
        let mut map = HashMap::new();
        map.insert("text".to_owned(), own(Variant::from("value")));
        map.insert(
            "path".to_owned(),
            own(Variant::from(ObjectPath::try_from("/a/b").unwrap())),
        );
        map.insert("number".to_owned(), own(Variant::from(7u32)));
        assert_eq!(extract_string(&map, "text").as_deref(), Some("value"));
        assert_eq!(extract_string(&map, "path").as_deref(), Some("/a/b"));
        assert_eq!(extract_string(&map, "number"), None);
        assert_eq!(extract_string(&map, "missing"), None);
    }

    #[test]
    fn extract_first_stream_reads_node_id_and_optional_pipewire_serial() {
        let mut props: HashMap<&str, Variant<'_>> = HashMap::new();
        props.insert("pipewire-serial", Variant::from(987_654u64));
        let streams = vec![(42u32, props)];
        let mut map = HashMap::new();
        map.insert("streams".to_owned(), own(Variant::from(streams)));
        assert_eq!(
            extract_first_stream(&map),
            Some(PortalStream {
                node_id: 42,
                pipewire_serial: Some(987_654),
            })
        );
    }

    #[test]
    fn extract_first_stream_tolerates_missing_serial_and_malformed_entries() {
        let empty_props: HashMap<&str, Variant<'_>> = HashMap::new();
        let streams = vec![(7u32, empty_props)];
        let mut map = HashMap::new();
        map.insert("streams".to_owned(), own(Variant::from(streams)));
        assert_eq!(
            extract_first_stream(&map),
            Some(PortalStream {
                node_id: 7,
                pipewire_serial: None,
            })
        );

        let mut empty_arr: Vec<(u32, HashMap<&str, Variant<'_>>)> = Vec::new();
        let mut empty = HashMap::new();
        empty.insert(
            "streams".to_owned(),
            own(Variant::from(std::mem::take(&mut empty_arr))),
        );
        assert_eq!(extract_first_stream(&empty), None);

        let mut wrong = HashMap::new();
        wrong.insert("streams".to_owned(), own(Variant::from("not-an-array")));
        assert_eq!(extract_first_stream(&wrong), None);
        assert_eq!(extract_first_stream(&HashMap::new()), None);
    }
}
