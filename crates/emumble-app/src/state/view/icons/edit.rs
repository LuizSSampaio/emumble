//! Clipboard, editing, navigation, and quote SVG icons for context menus.

use rune::Icon;

stroke_icon!(
    CUT,
    "shell-cut",
    r#"<circle cx="4.25" cy="11.75" r="2" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="11.75" cy="11.75" r="2" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M5.65 10.35L11.75 2.5M10.35 10.35L4.25 2.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    COPY,
    "shell-copy",
    r#"<rect x="5.5" y="5.5" width="8" height="8" rx="1.25" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M10.5 5.5V3.75A1.25 1.25 0 0 0 9.25 2.5H3.75A1.25 1.25 0 0 0 2.5 3.75v5.5a1.25 1.25 0 0 0 1.25 1.25H5.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    PASTE,
    "shell-paste",
    r#"<rect x="5.5" y="2" width="5" height="2.5" rx="0.8" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M5.5 3.25H4A1.25 1.25 0 0 0 2.75 4.5v8.25A1.25 1.25 0 0 0 4 14h8a1.25 1.25 0 0 0 1.25-1.25V4.5A1.25 1.25 0 0 0 12 3.25h-1.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
stroke_icon!(
    SELECT_ALL,
    "shell-select-all",
    r#"<rect x="2.5" y="2.5" width="11" height="11" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.3" stroke-dasharray="2.2 1.8"/><path d="M5 6h6M5 8.5h6M5 11h4" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#
);
stroke_icon!(
    UNDO,
    "shell-undo",
    r#"<path d="M4.25 6.25H10a3.5 3.5 0 1 1 0 7H7.5M4.25 6.25L7 3.5M4.25 6.25L7 9" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    REDO,
    "shell-redo",
    r#"<path d="M11.75 6.25H6a3.5 3.5 0 1 0 0 7h2.5M11.75 6.25L9 3.5M11.75 6.25L9 9" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    DOWNLOAD,
    "shell-download",
    r#"<path d="M8 2.5v7.5M5 7.25L8 10.25l3-3M2.75 12.75h10.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    EXTERNAL_LINK,
    "shell-external-link",
    r#"<path d="M9.5 2.5h4v4M13.5 2.5L7.5 8.5M11.5 9.25v3a1.25 1.25 0 0 1-1.25 1.25h-6.5A1.25 1.25 0 0 1 2.5 12.25v-6.5A1.25 1.25 0 0 1 3.75 4.5h3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
stroke_icon!(
    QUOTE,
    "shell-quote",
    r#"<path d="M3.25 6.25h3v3.25c0 1.65-.8 2.6-2.25 3.25M9.75 6.25h3v3.25c0 1.65-.8 2.6-2.25 3.25M3.25 6.25V4.5h3v1.75M9.75 6.25V4.5h3v1.75" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#
);
