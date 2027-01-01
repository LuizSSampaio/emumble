//! Chat, media, stage, and image-viewer SVG icons.

use rune::Icon;

stroke_icon!(
    CHAT,
    "shell-chat",
    r#"<path d="M2.25 3.75a1.5 1.5 0 0 1 1.5-1.5h8.5a1.5 1.5 0 0 1 1.5 1.5v5.5a1.5 1.5 0 0 1-1.5 1.5H7.25L4 13.75V10.75h-.25a1.5 1.5 0 0 1-1.5-1.5z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/>"#
);
stroke_icon!(
    IMAGE,
    "shell-image",
    r#"<rect x="2" y="3" width="12" height="10" rx="1.25" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="5.75" cy="6.25" r="1" fill="currentColor"/><path d="M2.75 11.5l3-3 2.25 2.25 1.75-1.75 3.5 3.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    GIF,
    "shell-gif",
    r#"<rect x="1.5" y="3.25" width="13" height="9.5" rx="2" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M6.85 6.5H5.7A1.3 1.3 0 0 0 4.4 7.8v.4a1.3 1.3 0 0 0 1.3 1.3h1.15V8.15H5.7" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/><path d="M8.15 6.4v3.4M11.6 6.4H9.75v3.4M9.75 8h1.6" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    SMILE,
    "shell-smile",
    r#"<circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="5.75" cy="6.25" r="0.75" fill="currentColor"/><circle cx="10.25" cy="6.25" r="0.75" fill="currentColor"/><path d="M5.25 9.5a3.25 3.25 0 0 0 5.5 0" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    SEND,
    "shell-send",
    r#"<path d="M2 8l12-5.5L11 14l-3-4.5L2 8zM8 9.5L14 2.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    GRID,
    "shell-grid",
    r#"<rect x="2" y="2" width="5" height="5" rx="1" fill="none" stroke="currentColor" stroke-width="1.4"/><rect x="9" y="2" width="5" height="5" rx="1" fill="none" stroke="currentColor" stroke-width="1.4"/><rect x="2" y="9" width="5" height="5" rx="1" fill="none" stroke="currentColor" stroke-width="1.4"/><rect x="9" y="9" width="5" height="5" rx="1" fill="none" stroke="currentColor" stroke-width="1.4"/>"#
);
stroke_icon!(
    FOCUS,
    "shell-focus",
    r#"<path d="M2.5 5.5V3.5a1 1 0 0 1 1-1h2M10.5 2.5h2a1 1 0 0 1 1 1v2M13.5 10.5v2a1 1 0 0 1-1 1h-2M5.5 13.5h-2a1 1 0 0 1-1-1v-2" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    FULLSCREEN,
    "shell-fullscreen",
    r#"<path d="M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    COLLAPSE,
    "shell-collapse",
    r#"<path d="M6 2.5V6H2.5M13.5 6H10V2.5M10 13.5V10h3.5M2.5 10H6v3.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    VOLUME,
    "shell-volume",
    r#"<path d="M2 6.25h2.5L8 3.25v9.5L4.5 9.75H2z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="M10.25 5.75a3.25 3.25 0 0 1 0 4.5M12.25 4a6 6 0 0 1 0 8" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    VOLUME_OFF,
    "shell-volume-off",
    r#"<path d="M2 6.25h2.5L8 3.25v9.5L4.5 9.75H2z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="M10.5 6l3.5 4M14 6l-3.5 4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    STATS,
    "shell-stats",
    r#"<path d="M2.5 13.5V9M6 13.5V6.5M9.5 13.5V8M13 13.5V3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#
);
stroke_icon!(
    BROADCAST,
    "shell-broadcast",
    r#"<circle cx="8" cy="8" r="1.5" fill="currentColor"/><path d="M5.15 5.15a4 4 0 0 0 0 5.7M10.85 5.15a4 4 0 0 1 0 5.7M3.4 3.4a6.5 6.5 0 0 0 0 9.2M12.6 3.4a6.5 6.5 0 0 1 0 9.2" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    EYE,
    "shell-eye",
    r#"<path d="M1.5 8s2.4-4 6.5-4 6.5 4 6.5 4-2.4 4-6.5 4S1.5 8 1.5 8z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><circle cx="8" cy="8" r="1.75" fill="none" stroke="currentColor" stroke-width="1.4"/>"#
);
stroke_icon!(
    ZOOM_IN,
    "shell-zoom-in",
    r#"<circle cx="7" cy="7" r="4.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M10.5 10.5L14 14M7 5v4M5 7h4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    ZOOM_OUT,
    "shell-zoom-out",
    r#"<circle cx="7" cy="7" r="4.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M10.5 10.5L14 14M5 7h4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    ROTATE_CCW,
    "shell-rotate-ccw",
    r#"<path d="M2.75 8a5.25 5.25 0 1 0 1.55-3.7M2.75 2.75v2.75H5.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    ROTATE_CW,
    "shell-rotate-cw",
    r#"<path d="M13.25 8a5.25 5.25 0 1 1-1.55-3.7M13.25 2.75v2.75H10.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    PAUSE,
    "shell-pause",
    r#"<rect x="4" y="3" width="2.75" height="10" rx="0.75" fill="none" stroke="currentColor" stroke-width="1.4"/><rect x="9.25" y="3" width="2.75" height="10" rx="0.75" fill="none" stroke="currentColor" stroke-width="1.4"/>"#
);
stroke_icon!(
    PLAY,
    "shell-play",
    r#"<path d="M4.5 3.25L12.5 8l-8 4.75z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/>"#
);
