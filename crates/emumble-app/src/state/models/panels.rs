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

const SIZE_SCALE: f32 = 256.0;
const DEFAULT_PANEL_SIZE_UNITS: u32 = (DEFAULT_PANEL_SIZE * SIZE_SCALE) as u32;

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
    if !size.is_finite() {
        return DEFAULT_PANEL_SIZE;
    }
    size.round().clamp(MIN_PANEL_SIZE, MAX_PANEL_SIZE)
}

fn sanitize_panel_size_u32(size: f32) -> u32 {
    (sanitize_panel_size(size) as u32) * SIZE_SCALE as u32
}

/// Returns the space available to panels after subtracting the divisors between them.
pub fn panel_group_panel_space(extent: f32, panel_count: usize) -> f32 {
    if !extent.is_finite() || extent <= 0.0 || panel_count == 0 {
        return 0.0;
    }
    let dividers = panel_count.saturating_sub(1) as f32 * PANEL_RESIZE_HANDLE_THICKNESS;
    (extent - dividers).max(0.0)
}

/// Per-panel resize sizes keyed by panel id.
///
/// Every panel is resizable by default: unknown ids resolve to [`DEFAULT_PANEL_SIZE`] and are
/// accepted by [`PanelLayoutState::set_size`] without registration. Adding a new panel only
/// requires rendering it through the shared panel wrapper.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelLayoutState {
    sizes: BTreeMap<String, u32>,
    group_extents: BTreeMap<String, u32>,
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
            .map_or(DEFAULT_PANEL_SIZE, |size| *size as f32 / SIZE_SCALE)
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
        self.set_size_u32(panel_id, next)
    }

    fn set_size_u32(&mut self, panel_id: String, next: u32) -> bool {
        if next == DEFAULT_PANEL_SIZE_UNITS {
            return self.sizes.remove(&panel_id).is_some();
        }
        if self.sizes.get(&panel_id) == Some(&next) {
            return false;
        }
        self.sizes.insert(panel_id, next);
        true
    }

    fn set_size_raw(&mut self, panel_id: &str, size: f32) -> bool {
        if !size.is_finite() {
            return self.set_size_u32(panel_id.to_owned(), DEFAULT_PANEL_SIZE_UNITS);
        }
        let next = (size * SIZE_SCALE)
            .round()
            .clamp(1.0, MAX_PANEL_SIZE * SIZE_SCALE) as u32;
        self.set_size_u32(panel_id.to_owned(), next)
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

    /// Records the laid-out extent of a panel group along its resize axis.
    ///
    /// Returns `true` only when the stored extent changed.
    pub fn set_group_extent(&mut self, group_key: impl Into<String>, extent: f32) -> bool {
        let group_key = group_key.into();
        if !extent.is_finite() || extent <= 0.0 {
            return self.group_extents.remove(&group_key).is_some();
        }
        let next = extent.round().clamp(0.0, MAX_PANEL_SIZE) as u32;
        if self.group_extents.get(&group_key) == Some(&next) {
            return false;
        }
        self.group_extents.insert(group_key, next);
        true
    }

    /// Returns the last recorded laid-out extent of `group_key`.
    pub fn group_extent(&self, group_key: &str) -> Option<f32> {
        self.group_extents
            .get(group_key)
            .map(|extent| *extent as f32)
    }

    /// Moves the divisor between two adjacent panels in `panel_ids` by `delta` points.
    ///
    /// The panel weights stay proportional to the group's available panel space, so the
    /// combined size of every panel never exceeds the recorded group extent.
    pub fn resize_divider(
        &mut self,
        group_key: &str,
        panel_ids: &[String],
        divider_index: usize,
        start_a: f32,
        start_b: f32,
        delta: f32,
    ) -> bool {
        if divider_index + 1 >= panel_ids.len() || !delta.is_finite() {
            return false;
        }
        let total_weight: f32 = panel_ids
            .iter()
            .enumerate()
            .map(|(index, id)| match index {
                i if i == divider_index => start_a,
                i if i == divider_index + 1 => start_b,
                _ => self.size(id),
            })
            .sum();
        if !total_weight.is_finite() || total_weight <= 0.0 {
            return false;
        }
        let panel_space = self
            .group_extent(group_key)
            .map(|extent| panel_group_panel_space(extent, panel_ids.len()))
            .filter(|space| *space > 0.0);
        let scale = panel_space.map_or(1.0, |space| total_weight / space);
        let pair_weight = (start_a + start_b).max(1.0);
        let min_weight = (MIN_PANEL_SIZE * scale).min(pair_weight * 0.5);
        let next_a = (start_a + delta * scale).clamp(min_weight, pair_weight - min_weight);
        let next_b = pair_weight - next_a;
        let changed_a = self.set_size_raw(&panel_ids[divider_index], next_a);
        let changed_b = self.set_size_raw(&panel_ids[divider_index + 1], next_b);
        changed_a || changed_b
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
