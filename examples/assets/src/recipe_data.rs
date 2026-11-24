//! Shared asset names and package-relative paths for native loading and Cargo compilation.

/// Atlas dimensions in pixels; every provider uses the same packing recipe.
pub const SIZE: (u32, u32) = (512, 256);
/// Opaque white tile used for solid geometry.
pub const WHITE: &str = "assets/WHITE.png";
/// Icon name and relative PNG path, in catalog order.
pub const ICONS: &[(&str, &str)] = &[
    ("close", "assets/CLOSE.png"),
    ("expand", "assets/PLUS.png"),
    ("collapse", "assets/MINUS.png"),
    ("check", "assets/CHECK.png"),
    ("expand_down", "assets/EXPAND_DOWN.png"),
    ("open_folder", "assets/OPEN_FOLDER_16.png"),
    ("closed_folder", "assets/CLOSED_FOLDER_16.png"),
    ("file", "assets/FILE_16.png"),
    ("format-text-fields", "assets/FORMAT_TEXT_FIELDS.png"),
    ("format-title", "assets/FORMAT_TITLE.png"),
    ("format-size", "assets/FORMAT_SIZE.png"),
    ("choose-font", "assets/CHOOSE_FONT.png"),
    ("format-code", "assets/FORMAT_CODE.png"),
    ("format-color-text", "assets/FORMAT_COLOR_TEXT.png"),
    ("format-highlight", "assets/FORMAT_HIGHLIGHT.png"),
    ("format-underlined", "assets/FORMAT_UNDERLINED.png"),
    ("format-underlined-off", "assets/FORMAT_UNDERLINED_OFF.png"),
    ("format-align-left", "assets/FORMAT_ALIGN_LEFT.png"),
    ("format-align-center", "assets/FORMAT_ALIGN_CENTER.png"),
    ("format-align-right", "assets/FORMAT_ALIGN_RIGHT.png"),
    ("undo", "assets/UNDO.png"),
    ("redo", "assets/REDO.png"),
];
/// Semantic font name, relative TrueType path and pixel size, in catalog order.
pub const FONTS: &[(&str, &str, u32)] = &[
    ("body", "assets/NORMAL.ttf", 12),
    ("small", "assets/NORMAL.ttf", 10),
    ("title", "assets/BOLD.ttf", 12),
    ("heading", "assets/NORMAL.ttf", 18),
    ("document_title", "assets/BOLD.ttf", 24),
    ("mono", "assets/CONSOLE.ttf", 14),
    ("calculator-display", "assets/CONSOLE.ttf", 28),
];

/// Generated module name and authored theme definition; both build modes share these source owners.
#[allow(dead_code, reason = "shared recipe consumers without external themes do not open these files")]
pub const THEMES: &[(&str, &str)] = &[
    ("windows_311", "themes/windows-3.11/theme.json"),
    ("windows_95", "themes/windows-95/theme.json"),
    ("mac_os_9", "themes/mac-os-9/theme.json"),
];
