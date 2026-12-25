use std::path::Path;

use super::disk_doc::{DiskDoc, read_disk_doc, write_disk_doc};

fn json_remove_keys_in_object(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> usize {
    let mut removed = 0;
    for k in keys {
        if obj.remove(*k).is_some() {
            removed += 1;
        }
    }
    for val in obj.values_mut() {
        match val {
            serde_json::Value::Object(child) => {
                removed += json_remove_keys_in_object(child, keys);
            }
            serde_json::Value::Array(arr) => {
                for elem in arr {
                    if let serde_json::Value::Object(child) = elem {
                        removed += json_remove_keys_in_object(child, keys);
                    }
                }
            }
            _ => {}
        }
    }
    removed
}

fn toml_remove_keys_in_table(tbl: &mut toml::Table, keys: &[&str]) -> usize {
    let mut removed = 0;
    for k in keys {
        if tbl.remove(*k).is_some() {
            removed += 1;
        }
    }
    for (_key, val) in tbl.iter_mut() {
        match val {
            toml::Value::Table(child) => {
                removed += toml_remove_keys_in_table(child, keys);
            }
            toml::Value::Array(arr) => {
                for elem in arr {
                    if let toml::Value::Table(child) = elem {
                        removed += toml_remove_keys_in_table(child, keys);
                    }
                }
            }
            _ => {}
        }
    }
    removed
}

/// Removes any matching keys anywhere in a TOML/JSON document and asserts at least one removal.
pub fn remove_doc_keys(path: &Path, candidate_keys: &[&str]) {
    let mut doc = read_disk_doc(path);
    let count = match &mut doc {
        DiskDoc::Json(serde_json::Value::Object(map)) => {
            json_remove_keys_in_object(map, candidate_keys)
        }
        DiskDoc::Toml(tbl) => toml_remove_keys_in_table(tbl, candidate_keys),
        _ => panic!("expected root object/table in {}", path.display()),
    };
    assert!(
        count > 0,
        "expected at least one of {:?} in {} to remove",
        candidate_keys,
        path.display()
    );
    write_disk_doc(path, &doc);
}

fn json_set_first_matching_key(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
    new_val: serde_json::Value,
) -> bool {
    for k in keys {
        if obj.contains_key(*k) {
            obj.insert((*k).to_owned(), new_val);
            return true;
        }
    }
    for val in obj.values_mut() {
        match val {
            serde_json::Value::Object(child) => {
                if json_set_first_matching_key(child, keys, new_val.clone()) {
                    return true;
                }
            }
            serde_json::Value::Array(arr) => {
                for elem in arr {
                    if let serde_json::Value::Object(child) = elem
                        && json_set_first_matching_key(child, keys, new_val.clone())
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn toml_set_first_matching_key(tbl: &mut toml::Table, keys: &[&str], new_val: toml::Value) -> bool {
    for k in keys {
        if tbl.contains_key(*k) {
            tbl.insert((*k).to_owned(), new_val);
            return true;
        }
    }
    for (_key, val) in tbl.iter_mut() {
        match val {
            toml::Value::Table(child) => {
                if toml_set_first_matching_key(child, keys, new_val.clone()) {
                    return true;
                }
            }
            toml::Value::Array(arr) => {
                for elem in arr {
                    if let toml::Value::Table(child) = elem
                        && toml_set_first_matching_key(child, keys, new_val.clone())
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

/// Replaces the first matching string field inside the persisted TOML/JSON document.
pub fn replace_doc_str_field(path: &Path, candidate_keys: &[&str], value: &str) {
    let mut doc = read_disk_doc(path);
    let updated = match &mut doc {
        DiskDoc::Json(serde_json::Value::Object(map)) => json_set_first_matching_key(
            map,
            candidate_keys,
            serde_json::Value::String(value.to_owned()),
        ),
        DiskDoc::Toml(tbl) => {
            toml_set_first_matching_key(tbl, candidate_keys, toml::Value::String(value.to_owned()))
        }
        _ => panic!("expected root object/table in {}", path.display()),
    };
    assert!(
        updated,
        "expected one of {:?} in {} to update string field",
        candidate_keys,
        path.display()
    );
    write_disk_doc(path, &doc);
}

/// Replaces the first matching integer field inside the persisted TOML/JSON document.
pub fn replace_doc_int_field(path: &Path, candidate_keys: &[&str], value: i64) {
    let mut doc = read_disk_doc(path);
    let updated = match &mut doc {
        DiskDoc::Json(serde_json::Value::Object(map)) => {
            json_set_first_matching_key(map, candidate_keys, serde_json::json!(value))
        }
        DiskDoc::Toml(tbl) => {
            toml_set_first_matching_key(tbl, candidate_keys, toml::Value::Integer(value))
        }
        _ => panic!("expected root object/table in {}", path.display()),
    };
    assert!(
        updated,
        "expected one of {:?} in {} to update integer field",
        candidate_keys,
        path.display()
    );
    write_disk_doc(path, &doc);
}
