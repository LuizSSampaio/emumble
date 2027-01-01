//! Pure state model and action enum for the chat image zoom/rotate viewer modal.

mod ops;

/// Default zoom factor (`100%`) when opening or resetting the image viewer.
pub const DEFAULT_IMAGE_VIEWER_ZOOM: f32 = 1.0;
/// Minimum supported zoom factor (`25%`).
pub const MIN_IMAGE_VIEWER_ZOOM: f32 = 0.25;
/// Maximum supported zoom factor (`800%`).
pub const MAX_IMAGE_VIEWER_ZOOM: f32 = 8.0;
/// Incremental zoom step (`25%`) for buttons and keyboard shortcuts.
pub const IMAGE_VIEWER_ZOOM_STEP: f32 = 0.25;
/// Target zoom factor (`200%`) toggled by double-clicking the viewport.
pub const IMAGE_VIEWER_DOUBLE_CLICK_ZOOM: f32 = 2.0;
/// Fallback viewer viewport dimensions before layout reports the real size.
pub const DEFAULT_VIEWER_VIEWPORT: [f32; 2] = [820.0, 480.0];

const DEFAULT_ZOOM_MILLI: u32 = 1_000;
const MIN_ZOOM_MILLI: u32 = 250;
const MAX_ZOOM_MILLI: u32 = 8_000;
const ZOOM_STEP_MILLI: u32 = 250;
const DOUBLE_CLICK_ZOOM_MILLI: u32 = 2_000;
const DOUBLE_CLICK_RESET_THRESHOLD_MILLI: u32 = 1_050;
const ROTATE_THRESHOLD_TENTHS: i32 = 450;
const QUARTER_TURN_TENTHS: i32 = 900;
const MIN_VIEWPORT_DIM: f32 = 64.0;
const MAX_VIEWPORT_DIM: f32 = 8_192.0;
const VIEWPORT_PADDING: f32 = 32.0;

/// User and gesture actions targeting the chat image viewer modal.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageViewerAction {
    Open {
        src: String,
        sender: Option<String>,
        return_focus_key: String,
    },
    Close,
    ZoomIn,
    ZoomOut,
    ZoomByFactor(f32),
    ToggleDoubleClickZoom,
    ResetZoom,
    RotateClockwise,
    RotateCounterClockwise,
    RotateGesture {
        degrees: f32,
        ended: bool,
    },
    SetPan {
        x: f32,
        y: f32,
    },
    PanBy {
        dx: f32,
        dy: f32,
    },
    SetViewport {
        width: f32,
        height: f32,
    },
    ResetView,
}

/// Fixed-point viewer state for an opened inline chat image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatImageViewerState {
    pub src: String,
    pub sender: Option<String>,
    pub return_focus_key: String,
    zoom_milli: u32,
    rotation_quarters: i32,
    pan_x_tenths: i32,
    pan_y_tenths: i32,
    viewport_w: u32,
    viewport_h: u32,
    rotate_gesture_tenths: i32,
}

impl ChatImageViewerState {
    /// Opens a viewer centered at `100%` zoom, `(0, 0)` pan, and `0°` rotation.
    pub fn open(
        src: impl Into<String>,
        sender: Option<String>,
        return_focus_key: impl Into<String>,
    ) -> Self {
        Self {
            src: src.into(),
            sender,
            return_focus_key: return_focus_key.into(),
            zoom_milli: DEFAULT_ZOOM_MILLI,
            rotation_quarters: 0,
            pan_x_tenths: 0,
            pan_y_tenths: 0,
            viewport_w: 0,
            viewport_h: 0,
            rotate_gesture_tenths: 0,
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom_milli as f32 / 1_000.0
    }

    pub fn zoom_percent(&self) -> u16 {
        ((self.zoom_milli + 5) / 10) as u16
    }

    pub fn can_zoom_in(&self) -> bool {
        self.zoom_milli < MAX_ZOOM_MILLI
    }

    pub fn can_zoom_out(&self) -> bool {
        self.zoom_milli > MIN_ZOOM_MILLI
    }

    /// Returns `true` when resetting zoom or pan would change the view.
    pub fn can_reset_zoom(&self) -> bool {
        self.zoom_milli != DEFAULT_ZOOM_MILLI || self.pan_x_tenths != 0 || self.pan_y_tenths != 0
    }

    /// Returns `true` when resetting zoom, pan, and rotation would change the view.
    pub fn can_reset_view(&self) -> bool {
        self.can_reset_zoom() || self.rotation_quarters != 0 || self.rotate_gesture_tenths != 0
    }

    pub fn rotation_quarters(&self) -> i32 {
        self.rotation_quarters
    }

    pub fn rotation_degrees(&self) -> u16 {
        (self.rotation_quarters.rem_euclid(4) as u16) * 90
    }

    pub fn rotation_radians(&self) -> f32 {
        self.rotation_quarters as f32 * std::f32::consts::FRAC_PI_2
    }

    pub fn is_quarter_turned(&self) -> bool {
        self.rotation_quarters.rem_euclid(2) == 1
    }

    pub fn pan(&self) -> [f32; 2] {
        [
            self.pan_x_tenths as f32 / 10.0,
            self.pan_y_tenths as f32 / 10.0,
        ]
    }

    pub fn viewport_size(&self) -> [f32; 2] {
        if self.viewport_w == 0 || self.viewport_h == 0 {
            DEFAULT_VIEWER_VIEWPORT
        } else {
            [self.viewport_w as f32, self.viewport_h as f32]
        }
    }
}

#[cfg(test)]
#[path = "image_viewer/tests.rs"]
mod tests;
