mod identity_paths;
mod linux;
mod windows;

use std::collections::HashMap;
use std::ffi::OsString;

fn env_from<'a>(
    pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> impl Fn(&str) -> Option<OsString> {
    let map: HashMap<String, OsString> = pairs
        .into_iter()
        .map(|(k, v)| (k.to_owned(), OsString::from(v)))
        .collect();
    move |key| map.get(key).cloned()
}
