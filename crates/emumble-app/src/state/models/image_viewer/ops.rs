//! Zoom, rotation, pan, viewport, and orientation-aware fitting operations.

use super::{
    ChatImageViewerState, DEFAULT_ZOOM_MILLI, DOUBLE_CLICK_RESET_THRESHOLD_MILLI,
    DOUBLE_CLICK_ZOOM_MILLI, MAX_VIEWPORT_DIM, MAX_ZOOM_MILLI, MIN_VIEWPORT_DIM, MIN_ZOOM_MILLI,
    QUARTER_TURN_TENTHS, ROTATE_THRESHOLD_TENTHS, VIEWPORT_PADDING, ZOOM_STEP_MILLI,
};

impl ChatImageViewerState {
    pub fn zoom_in(&mut self) -> bool {
        self.set_zoom_milli(self.zoom_milli.saturating_add(ZOOM_STEP_MILLI))
    }

    pub fn zoom_out(&mut self) -> bool {
        self.set_zoom_milli(self.zoom_milli.saturating_sub(ZOOM_STEP_MILLI))
    }

    pub fn zoom_by_factor(&mut self, factor: f32) -> bool {
        if !factor.is_finite() || factor <= 0.0 {
            return false;
        }
        let next = (self.zoom_milli as f32 * factor)
            .clamp(MIN_ZOOM_MILLI as f32, MAX_ZOOM_MILLI as f32)
            .round() as u32;
        self.set_zoom_milli(next)
    }

    pub fn toggle_double_click_zoom(&mut self) -> bool {
        if self.zoom_milli <= DOUBLE_CLICK_RESET_THRESHOLD_MILLI {
            self.set_zoom_milli(DOUBLE_CLICK_ZOOM_MILLI)
        } else {
            self.reset_zoom()
        }
    }

    pub fn reset_zoom(&mut self) -> bool {
        let zoom_changed = self.set_zoom_milli(DEFAULT_ZOOM_MILLI);
        let pan_changed = self.clear_pan();
        zoom_changed || pan_changed
    }

    pub fn rotate_clockwise(&mut self) -> bool {
        self.rotation_quarters = self.rotation_quarters.saturating_add(1);
        self.rotate_gesture_tenths = 0;
        self.clamp_pan();
        true
    }

    pub fn rotate_counter_clockwise(&mut self) -> bool {
        self.rotation_quarters = self.rotation_quarters.saturating_sub(1);
        self.rotate_gesture_tenths = 0;
        self.clamp_pan();
        true
    }

    /// Accumulates trackpad/touch rotation (`degrees` positive counter-clockwise)
    /// and snaps in unwrapped 90° quarter turns past each 45° threshold.
    pub fn apply_rotate_gesture(&mut self, degrees: f32, ended: bool) -> bool {
        let prev_quarters = self.rotation_quarters;
        let prev_accum = self.rotate_gesture_tenths;
        if degrees.is_finite() {
            let delta = (degrees.clamp(-3_600.0, 3_600.0) * 10.0).round() as i32;
            self.rotate_gesture_tenths = self.rotate_gesture_tenths.saturating_add(delta);
        }
        while self.rotate_gesture_tenths >= ROTATE_THRESHOLD_TENTHS {
            self.rotation_quarters = self.rotation_quarters.saturating_sub(1);
            self.rotate_gesture_tenths -= QUARTER_TURN_TENTHS;
        }
        while self.rotate_gesture_tenths <= -ROTATE_THRESHOLD_TENTHS {
            self.rotation_quarters = self.rotation_quarters.saturating_add(1);
            self.rotate_gesture_tenths += QUARTER_TURN_TENTHS;
        }
        if ended {
            self.rotate_gesture_tenths = 0;
        }
        let pan_changed = if self.rotation_quarters != prev_quarters {
            self.clamp_pan()
        } else {
            false
        };
        self.rotation_quarters != prev_quarters
            || self.rotate_gesture_tenths != prev_accum
            || pan_changed
    }

    pub fn set_pan(&mut self, x: f32, y: f32) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let [max_x, max_y] = self.max_pan_tenths();
        let next_x = (x * 10.0).clamp(-max_x as f32, max_x as f32).round() as i32;
        let next_y = (y * 10.0).clamp(-max_y as f32, max_y as f32).round() as i32;
        let changed = self.pan_x_tenths != next_x || self.pan_y_tenths != next_y;
        self.pan_x_tenths = next_x;
        self.pan_y_tenths = next_y;
        changed
    }

    pub fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        if !dx.is_finite() || !dy.is_finite() {
            return false;
        }
        let [cur_x, cur_y] = self.pan();
        self.set_pan(cur_x + dx, cur_y + dy)
    }

    pub fn set_viewport(&mut self, width: f32, height: f32) -> bool {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return false;
        }
        let next_w = width.round().clamp(MIN_VIEWPORT_DIM, MAX_VIEWPORT_DIM) as u32;
        let next_h = height.round().clamp(MIN_VIEWPORT_DIM, MAX_VIEWPORT_DIM) as u32;
        let changed = self.viewport_w != next_w || self.viewport_h != next_h;
        self.viewport_w = next_w;
        self.viewport_h = next_h;
        let pan_changed = self.clamp_pan();
        changed || pan_changed
    }

    pub fn reset_view(&mut self) -> bool {
        let changed = self.zoom_milli != DEFAULT_ZOOM_MILLI
            || self.rotation_quarters != 0
            || self.pan_x_tenths != 0
            || self.pan_y_tenths != 0
            || self.rotate_gesture_tenths != 0;
        self.zoom_milli = DEFAULT_ZOOM_MILLI;
        self.rotation_quarters = 0;
        self.pan_x_tenths = 0;
        self.pan_y_tenths = 0;
        self.rotate_gesture_tenths = 0;
        changed
    }

    /// Computes unscaled layout dimensions that fit `natural` inside the viewport
    /// even when rotated 90° or 270°.
    pub fn fitted_image_size(&self, natural: Option<[u32; 2]>) -> [f32; 2] {
        let [vw, vh] = self.viewport_size();
        let avail_w = (vw - VIEWPORT_PADDING).max(MIN_VIEWPORT_DIM);
        let avail_h = (vh - VIEWPORT_PADDING).max(MIN_VIEWPORT_DIM);
        match natural {
            Some([iw, ih]) if iw > 0 && ih > 0 => {
                let (iw, ih) = (iw as f32, ih as f32);
                let scale = if self.is_quarter_turned() {
                    (avail_w / ih).min(avail_h / iw)
                } else {
                    (avail_w / iw).min(avail_h / ih)
                };
                [iw * scale, ih * scale]
            }
            _ => {
                let side = avail_w.min(avail_h);
                [side, side]
            }
        }
    }

    fn set_zoom_milli(&mut self, next: u32) -> bool {
        let clamped = next.clamp(MIN_ZOOM_MILLI, MAX_ZOOM_MILLI);
        let zoom_changed = self.zoom_milli != clamped;
        self.zoom_milli = clamped;
        let pan_changed = self.clamp_pan();
        zoom_changed || pan_changed
    }

    fn max_pan_tenths(&self) -> [i32; 2] {
        let excess = (self.zoom() - 1.0).max(0.0);
        let [vw, vh] = self.viewport_size();
        let max_x = (vw * excess * 0.5 * 10.0).round() as i32;
        let max_y = (vh * excess * 0.5 * 10.0).round() as i32;
        [max_x, max_y]
    }

    fn clamp_pan(&mut self) -> bool {
        let [max_x, max_y] = self.max_pan_tenths();
        let next_x = self.pan_x_tenths.clamp(-max_x, max_x);
        let next_y = self.pan_y_tenths.clamp(-max_y, max_y);
        let changed = self.pan_x_tenths != next_x || self.pan_y_tenths != next_y;
        self.pan_x_tenths = next_x;
        self.pan_y_tenths = next_y;
        changed
    }

    fn clear_pan(&mut self) -> bool {
        let changed = self.pan_x_tenths != 0 || self.pan_y_tenths != 0;
        self.pan_x_tenths = 0;
        self.pan_y_tenths = 0;
        changed
    }
}
