//! Shared SVG icon catalog for the Rune shell views.

use rune::Icon;

macro_rules! stroke_icon {
    ($name:ident, $label:literal, $body:literal) => {
        pub(in crate::state::view) static $name: Icon = Icon {
            name: $label,
            view: 16.0,
            body: $body,
        };
    };
}

mod edit;
mod media;

pub(super) use edit::{COPY, CUT, DOWNLOAD, EXTERNAL_LINK, PASTE, QUOTE, REDO, SELECT_ALL, UNDO};
pub(super) use media::{
    BROADCAST, CHAT, COLLAPSE, EYE, FOCUS, FULLSCREEN, GIF, GRID, IMAGE, PAUSE, PLAY, ROTATE_CCW,
    ROTATE_CW, SEND, SMILE, STATS, VOLUME, VOLUME_OFF, ZOOM_IN, ZOOM_OUT,
};

stroke_icon!(
    MIC,
    "shell-mic",
    r#"<rect x="5.75" y="1.75" width="4.5" height="7.5" rx="2.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v2.25M5.5 14.25h5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    MIC_OFF,
    "shell-mic-off",
    r#"<rect x="5.75" y="1.75" width="4.5" height="7.5" rx="2.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v2.25M5.5 14.25h5M2.5 2.5l11 11" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    HEADPHONES,
    "shell-headphones",
    r#"<path d="M2.75 8.75V8a5.25 5.25 0 0 1 10.5 0v.75" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><rect x="2" y="8" width="3" height="5.25" rx="1.25" fill="none" stroke="currentColor" stroke-width="1.4"/><rect x="11" y="8" width="3" height="5.25" rx="1.25" fill="none" stroke="currentColor" stroke-width="1.4"/>"#
);
stroke_icon!(
    HEADPHONES_OFF,
    "shell-headphones-off",
    r#"<path d="M2.75 8.75V8a5.25 5.25 0 0 1 10.5 0v.75" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><rect x="2" y="8" width="3" height="5.25" rx="1.25" fill="none" stroke="currentColor" stroke-width="1.4"/><rect x="11" y="8" width="3" height="5.25" rx="1.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M2.5 2.5l11 11" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    CONNECT,
    "shell-connect",
    r#"<path d="M6 2.25v3M10 2.25v3M4.5 5.25h7v2a3.5 3.5 0 0 1-7 0zM8 10.75v3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    SCREEN_SHARE,
    "shell-screen-share",
    r#"<rect x="1.75" y="2.5" width="12.5" height="8.5" rx="1.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M8 9V5.25M6 7.25L8 5.25l2 2M5.5 13.75h5M8 11v2.75" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    CERTIFICATE,
    "shell-certificate",
    r#"<path d="M8 1.75l4.75 1.75v4.25c0 3.1-2.15 5.15-4.75 6.5-2.6-1.35-4.75-3.4-4.75-6.5V3.5z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="M5.75 8l1.75 1.75L10.5 6.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    COG,
    "shell-cog",
    r#"<path d="M6.65 3.29L6.87 1.6h2.26l.22 1.69 1.03.42 1.35-1.03 1.59 1.59-1.03 1.35.42 1.03 1.69.22v2.26l-1.69.22-.42 1.03 1.03 1.35-1.59 1.59-1.35-1.03-1.03.42-.22 1.69H6.87l-.22-1.69-1.03-.42-1.35 1.03-1.59-1.59 1.03-1.35-.42-1.03-1.69-.22V6.87l1.69-.22.42-1.03-1.03-1.35 1.59-1.59 1.35 1.03 1.03-.42z" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round"/><circle cx="8" cy="8" r="2.1" fill="none" stroke="currentColor" stroke-width="1.4"/>"#
);
stroke_icon!(
    DISCONNECT,
    "shell-disconnect",
    r#"<path d="M8 1.75v5.5M4.75 4.1a5.25 5.25 0 1 0 6.5 0" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    PLUS,
    "shell-plus",
    r#"<path d="M8 3v10M3 8h10" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    MINUS,
    "shell-minus",
    r#"<path d="M3 8h10" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    REFRESH,
    "shell-refresh",
    r#"<path d="M13.25 8a5.25 5.25 0 1 1-1.55-3.7M13.25 2.75v2.75H10.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    INFO,
    "shell-info",
    r#"<circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M8 7.25v4M8 4.75v.1" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#
);
stroke_icon!(
    WARNING,
    "shell-warning",
    r#"<path d="M8 2.25L14.25 13H1.75z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="M8 6v3.5M8 11.25v.1" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#
);
stroke_icon!(
    ERROR,
    "shell-error",
    r#"<circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M5.75 5.75l4.5 4.5M10.25 5.75l-4.5 4.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    LOCK,
    "shell-lock",
    r#"<rect x="3.25" y="7" width="9.5" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    UNLOCK,
    "shell-unlock",
    r#"<rect x="3.25" y="7" width="9.5" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M5.5 7V4.75a2.5 2.5 0 0 1 4.85-.85" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    ARROW_RIGHT,
    "shell-arrow-right",
    r#"<path d="M2.5 8h11M9.5 4l4 4-4 4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    CLOSE,
    "shell-close",
    r#"<path d="M3.5 3.5l9 9M12.5 3.5l-9 9" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#
);
stroke_icon!(
    USERS,
    "shell-users",
    r#"<circle cx="6" cy="5.5" r="2.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M1.75 13.5c0-2.35 1.9-4.25 4.25-4.25s4.25 1.9 4.25 4.25M10.5 3.5a2.25 2.25 0 0 1 0 4.4M11.75 9.5c1.5.45 2.5 1.8 2.5 3.4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    SPEAKING,
    "shell-speaking",
    r#"<path d="M2 6v4M5 3.5v9M8 5v6M11 2.5v11M14 6v4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    BELL,
    "shell-bell",
    r#"<path d="M3.5 11.5V7.25a4.5 4.5 0 0 1 9 0v4.25l1 1.25H2.5zM6.5 13.75a1.5 1.5 0 0 0 3 0" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    CHECK,
    "shell-check",
    r#"<path d="M3.25 8.25L6.5 11.5 12.75 5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    STAR,
    "shell-star",
    r#"<path d="M8 1.75l1.9 4 4.35.6-3.15 3.05.75 4.35L8 11.7l-3.85 2.05.75-4.35L1.75 6.35l4.35-.6z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/>"#
);
stroke_icon!(
    EDIT,
    "shell-edit",
    r#"<path d="M2.5 13.5l.75-3 8-8 2.25 2.25-8 8zM9.75 4L12 6.25" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    TRASH,
    "shell-trash",
    r#"<path d="M3 4.5h10M6 4.5V3h4v1.5M4.5 4.5l.75 9h5.5l.75-9M6.75 7v4M9.25 7v4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    CLOCK,
    "shell-clock",
    r#"<circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M8 4.5V8l2.5 1.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    LINK,
    "shell-link",
    r#"<path d="M6.75 9.25l2.5-2.5M5.25 6.75l-1.5 1.5a2.5 2.5 0 0 0 3.5 3.5l1.5-1.5M10.75 9.25l1.5-1.5a2.5 2.5 0 0 0-3.5-3.5l-1.5 1.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    GLOBE,
    "shell-globe",
    r#"<circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M1.75 8h12.5M8 1.75c2 2 2 10 0 12.5M8 1.75c-2 2-2 10 0 12.5" fill="none" stroke="currentColor" stroke-width="1.4"/>"#
);
stroke_icon!(
    USER,
    "shell-user",
    r#"<circle cx="8" cy="5.5" r="2.75" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M2.75 13.75c0-2.9 2.35-5.25 5.25-5.25s5.25 2.35 5.25 5.25" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    BAN,
    "shell-ban",
    r#"<circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M3.5 3.5l9 9" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    EXIT,
    "shell-exit",
    r#"<path d="M9.5 2.25H4A1.25 1.25 0 0 0 2.75 3.5v9A1.25 1.25 0 0 0 4 13.75h5.5M7 8h6.25M10.75 5.5L13.25 8l-2.5 2.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    SEARCH,
    "shell-search",
    r#"<circle cx="7" cy="7" r="4.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M10.5 10.5L14 14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    PALETTE,
    "shell-palette",
    r#"<path d="M8 1.75a6.25 6.25 0 1 0 0 12.5c.9 0 1.5-.6 1.5-1.4 0-.4-.15-.75-.4-1.05-.25-.3-.4-.65-.4-1.05 0-.85.7-1.5 1.55-1.5h1.1a2.9 2.9 0 0 0 2.9-2.9C14.25 3.75 11.45 1.75 8 1.75z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><circle cx="5" cy="6.5" r=".8" fill="currentColor"/><circle cx="8" cy="4.75" r=".8" fill="currentColor"/><circle cx="11" cy="6.25" r=".8" fill="currentColor"/><circle cx="4.75" cy="9.75" r=".8" fill="currentColor"/>"#
);
stroke_icon!(
    KEYBOARD,
    "shell-keyboard",
    r#"<rect x="1.75" y="4" width="12.5" height="8" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M4 7h.1M6.5 7h.1M9 7h.1M11.5 7h.1M5 9.75h6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#
);
stroke_icon!(
    WINDOW,
    "shell-window",
    r#"<rect x="2" y="2.5" width="12" height="11" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M2 6h12M4.25 4.25h.1M6 4.25h.1" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#
);
stroke_icon!(
    SLIDERS,
    "shell-sliders",
    r#"<path d="M3 4.5h10M3 8h10M3 11.5h10" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><circle cx="5.5" cy="4.5" r="1.4" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="10.5" cy="8" r="1.4" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="6.5" cy="11.5" r="1.4" fill="none" stroke="currentColor" stroke-width="1.4"/>"#
);
