use std::collections::BTreeMap;

use emumble_core::CaptureSourceDto;
use emumble_core::config::{VdoEncoderPreference, VdoPreset};

const DEFAULT_GAIN_MILLIS: u16 = 1_000;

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

/// Multi-stream stage layout, focused stream, and per-stream controls.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoStageState {
    pub layout: StageLayout,
    pub focused_stream: Option<String>,
    pub controls: BTreeMap<String, StreamControl>,
    pub share_audio_muted: bool,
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharePickerState {
    pub open: bool,
    pub loading: bool,
    pub sources: Vec<CaptureSourceDto>,
    pub selected_source: Option<String>,
    pub label: String,
    pub preset: VdoPreset,
    pub encoder: VdoEncoderPreference,
    pub include_system_audio: bool,
    pub password: String,
    pub error: Option<String>,
}

impl Default for SharePickerState {
    fn default() -> Self {
        Self {
            open: false,
            loading: false,
            sources: Vec::new(),
            selected_source: None,
            label: "Screen Share".to_owned(),
            preset: VdoPreset::default(),
            encoder: VdoEncoderPreference::default(),
            include_system_audio: false,
            password: String::new(),
            error: None,
        }
    }
}
