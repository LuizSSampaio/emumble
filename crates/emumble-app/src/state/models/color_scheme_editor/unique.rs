//! Unique color scheme id slug generation.

/// Generates a unique lowercase slug id from a color scheme display name.
pub fn unique_color_scheme_id<'a>(name: &str, existing: impl Iterator<Item = &'a str>) -> String {
    let mut base = String::new();
    let mut pending_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !base.is_empty() {
                base.push('-');
            }
            pending_dash = false;
            base.push(ch.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    while base.len() > 40 {
        base.pop();
    }
    while base.ends_with('-') {
        base.pop();
    }
    if base.is_empty() {
        base.push_str("custom-scheme");
    }
    let taken: Vec<&str> = existing.collect();
    if !taken.contains(&base.as_str()) {
        return base;
    }
    let mut suffix = 2u32;
    loop {
        let candidate = format!("{base}-{suffix}");
        if !taken.contains(&candidate.as_str()) {
            return candidate;
        }
        suffix += 1;
    }
}
