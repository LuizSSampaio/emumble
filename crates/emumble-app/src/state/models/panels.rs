use std::collections::BTreeMap;

/// Default size (in logical points) assigned to any panel without a saved size.
pub const DEFAULT_PANEL_SIZE: f32 = 260.0;
/// Smallest size (in logical points) a panel can be resized to.
pub const MIN_PANEL_SIZE: f32 = 80.0;
/// Largest size (in logical points) a panel can be resized to.
pub const MAX_PANEL_SIZE: f32 = 4096.0;
/// Thickness (in logical points) of a panel resize handle.
pub const PANEL_RESIZE_HANDLE_THICKNESS: f32 = 6.0;
/// Suffix appended to a panel key to form its resize-handle key.
pub const PANEL_RESIZE_HANDLE_SUFFIX: &str = "-resize-handle";

const DEFAULT_PANEL_SIZE_U32: u32 = DEFAULT_PANEL_SIZE as u32;

/// Axis along which a panel can be resized.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PanelAxis {
    /// Panel width changes (vertical divider in a row).
    #[default]
    Width,
    /// Panel height changes (horizontal divider in a column).
    Height,
}

/// Returns the stable element key for a panel's resize handle.
pub fn panel_resize_handle_key(panel_id: &str) -> String {
    format!("{panel_id}{PANEL_RESIZE_HANDLE_SUFFIX}")
}

/// Clamps and sanitizes a requested panel size to the shared resize bounds.
pub fn sanitize_panel_size(size: f32) -> f32 {
    sanitize_panel_size_u32(size) as f32
}

fn sanitize_panel_size_u32(size: f32) -> u32 {
    if !size.is_finite() {
        return DEFAULT_PANEL_SIZE_U32;
    }
    size.round().clamp(MIN_PANEL_SIZE, MAX_PANEL_SIZE) as u32
}

/// Per-panel resize sizes keyed by panel id.
///
/// Every panel is resizable by default: unknown ids resolve to [`DEFAULT_PANEL_SIZE`] and are
/// accepted by [`PanelLayoutState::set_size`] without registration. Adding a new panel only
/// requires rendering it through the shared panel wrapper.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelLayoutState {
    sizes: BTreeMap<String, u32>,
}

impl PanelLayoutState {
    /// Returns `true` for every panel id, including panels not seen before.
    pub fn is_resizable(&self, _panel_id: &str) -> bool {
        true
    }

    /// Returns the current size of `panel_id` in logical points.
    pub fn size(&self, panel_id: &str) -> f32 {
        self.sizes
            .get(panel_id)
            .map_or(DEFAULT_PANEL_SIZE, |size| *size as f32)
    }

    /// Returns `true` when `panel_id` has an explicit non-default size.
    pub fn has_custom_size(&self, panel_id: &str) -> bool {
        self.sizes.contains_key(panel_id)
    }

    /// Sets `panel_id`'s size, clamping non-finite values and bounds.
    ///
    /// Returns `true` only when the stored state changed.
    pub fn set_size(&mut self, panel_id: impl Into<String>, size: f32) -> bool {
        let panel_id = panel_id.into();
        let next = sanitize_panel_size_u32(size);
        if next == DEFAULT_PANEL_SIZE_U32 {
            return self.sizes.remove(&panel_id).is_some();
        }
        if self.sizes.get(&panel_id) == Some(&next) {
            return false;
        }
        self.sizes.insert(panel_id, next);
        true
    }

    /// Resizes `panel_id` by `delta` logical points from its current size.
    pub fn resize_by(&mut self, panel_id: &str, delta: f32) -> bool {
        if !delta.is_finite() || delta == 0.0 {
            return false;
        }
        let next = self.size(panel_id) + delta;
        self.set_size(panel_id, next)
    }

    /// Resizes `panel_id` relative to an explicit `start` size.
    pub fn resize_from(&mut self, panel_id: &str, start: f32, delta: f32) -> bool {
        if !delta.is_finite() {
            return self.set_size(panel_id, start);
        }
        self.set_size(panel_id, start + delta)
    }

    /// Restores `panel_id` to the default size.
    pub fn reset(&mut self, panel_id: &str) -> bool {
        self.sizes.remove(panel_id).is_some()
    }

    /// Restores every panel to its default size.
    pub fn reset_all(&mut self) -> bool {
        let had_custom_sizes = !self.sizes.is_empty();
        self.sizes.clear();
        had_custom_sizes
    }

    /// Borrows all explicit panel sizes.
    pub fn sizes(&self) -> &BTreeMap<String, u32> {
        &self.sizes
    }
}

#[cfg(test)]
#[path = "panels/tests.rs"]
mod tests;
