use std::collections::BTreeMap;
use std::fmt;

use emumble_core::CaptureSourceDto;
use emumble_core::config::{VdoEncoderPreference, VdoPreset};

use super::shell_fields::FieldBuffer;

const DEFAULT_GAIN_MILLIS: u16 = 1_000;
const DEFAULT_SHARE_CUSTOM_BITRATE_KBPS: u32 = 4_000;

/// Video stage arrangement mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StageLayout {
    #[default]
    Grid,
    Focus,
    Fullscreen,
}

impl StageLayout {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Grid => "Grid",
            Self::Focus => "Focus",
            Self::Fullscreen => "Fullscreen",
        }
    }
}

/// Per-stream tile audio and stats-overlay state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamControl {
    pub gain_millis: u16,
    pub muted: bool,
    pub stats_overlay: bool,
}

impl Default for StreamControl {
    fn default() -> Self {
        Self {
            gain_millis: DEFAULT_GAIN_MILLIS,
            muted: false,
            stats_overlay: false,
        }
    }
}

/// Window foreground activity used to auto-pause local screen-share previews.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowActivityState {
    pub focused: bool,
    pub visible: bool,
}

impl Default for WindowActivityState {
    fn default() -> Self {
        Self {
            focused: true,
            visible: true,
        }
    }
}

impl WindowActivityState {
    /// Returns `true` when the app window is unfocused or hidden/occluded.
    pub const fn is_background(self) -> bool {
        !self.focused || !self.visible
    }
}

/// Multi-stream stage layout, focused stream, and per-stream controls.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoStageState {
    pub layout: StageLayout,
    pub focused_stream: Option<String>,
    pub controls: BTreeMap<String, StreamControl>,
    pub share_audio_muted: bool,
    pub local_preview_paused: bool,
    pub window_activity: WindowActivityState,
}

impl VideoStageState {
    pub fn control(&self, stream_id: &str) -> StreamControl {
        self.controls.get(stream_id).copied().unwrap_or_default()
    }

    pub fn control_mut(&mut self, stream_id: &str) -> &mut StreamControl {
        self.controls.entry(stream_id.to_owned()).or_default()
    }
}

/// Computes a responsive `(columns, rows)` grid for `count` concurrent streams.
pub fn grid_dimensions(count: usize) -> (usize, usize) {
    if count == 0 {
        return (0, 0);
    }
    let cols = (count as f64).sqrt().ceil() as usize;
    let rows = count.div_ceil(cols);
    (cols.max(1), rows.max(1))
}

/// Screen share source picker state.
#[derive(Clone)]
pub struct SharePickerState {
    pub open: bool,
    pub loading: bool,
    pub sources: Vec<CaptureSourceDto>,
    pub selected_source: Option<String>,
    pub has_native_display_selector: bool,
    pub show_advanced: bool,
    pub label: String,
    pub preset: VdoPreset,
    pub custom_bitrate_kbps: u32,
    pub encoder: VdoEncoderPreference,
    pub include_system_audio: bool,
    pub password: String,
    pub error: Option<String>,
    pub(crate) label_buf: FieldBuffer,
    pub(crate) password_buf: FieldBuffer,
}

impl Default for SharePickerState {
    fn default() -> Self {
        let label = "Screen Share".to_owned();
        Self {
            open: false,
            loading: false,
            sources: Vec::new(),
            selected_source: None,
            has_native_display_selector: false,
            show_advanced: false,
            label_buf: FieldBuffer::new(label.clone()),
            password_buf: FieldBuffer::secure(String::new()),
            label,
            preset: VdoPreset::default(),
            custom_bitrate_kbps: DEFAULT_SHARE_CUSTOM_BITRATE_KBPS,
            encoder: VdoEncoderPreference::default(),
            include_system_audio: false,
            password: String::new(),
            error: None,
        }
    }
}

impl PartialEq for SharePickerState {
    fn eq(&self, other: &Self) -> bool {
        self.open == other.open
            && self.loading == other.loading
            && self.sources == other.sources
            && self.selected_source == other.selected_source
            && self.has_native_display_selector == other.has_native_display_selector
            && self.show_advanced == other.show_advanced
            && self.label == other.label
            && self.preset == other.preset
            && self.custom_bitrate_kbps == other.custom_bitrate_kbps
            && self.encoder == other.encoder
            && self.include_system_audio == other.include_system_audio
            && self.password == other.password
            && self.error == other.error
    }
}

impl Eq for SharePickerState {}

impl fmt::Debug for SharePickerState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharePickerState")
            .field("open", &self.open)
            .field("loading", &self.loading)
            .field("sources", &self.sources)
            .field("selected_source", &self.selected_source)
            .field(
                "has_native_display_selector",
                &self.has_native_display_selector,
            )
            .field("show_advanced", &self.show_advanced)
            .field("label", &self.label)
            .field("preset", &self.preset)
            .field("custom_bitrate_kbps", &self.custom_bitrate_kbps)
            .field("encoder", &self.encoder)
            .field("include_system_audio", &self.include_system_audio)
            .field(
                "password",
                &(!self.password.is_empty()).then_some("[REDACTED]"),
            )
            .field("error", &self.error)
            .finish()
    }
}

impl SharePickerState {
    pub(crate) fn sync_from_fields(&mut self) {
        self.label_buf.sync_from(&self.label);
        self.password_buf.sync_from(&self.password);
    }

    pub(crate) fn sync_label(&mut self) {
        self.label_buf.sync_to(&mut self.label);
    }

    pub(crate) fn sync_password(&mut self) {
        self.password_buf.sync_to(&mut self.password);
    }

    pub(crate) fn collect_fields(&mut self) {
        self.label_buf.reconcile(&mut self.label);
        self.password_buf.reconcile(&mut self.password);
    }
}
