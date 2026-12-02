//! Hand-mapped community palettes. See NOTICE for the upstream pins and licences.

#[path = "theme_ports_extra.rs"]
mod extra;

use crate::theme::Theme;
use gpui_kit::gpui::{rgb, rgba};

pub(crate) struct NativeTheme {
    pub(crate) label: &'static str,
    pub(crate) id: &'static str,
    pub(crate) build: fn() -> Theme,
}

pub(crate) const THEMES: &[NativeTheme] = &[
    NativeTheme {
        label: "Cursor Dark",
        id: "cursor_dark",
        build: Theme::cursor_dark,
    },
    NativeTheme {
        label: "Tokyo Night",
        id: "tokyo_night",
        build: Theme::tokyo_night,
    },
    NativeTheme {
        label: "Obsidian Black",
        id: "obsidian",
        build: Theme::obsidian,
    },
    NativeTheme {
        label: "High Contrast",
        id: "high_contrast",
        build: Theme::high_contrast,
    },
    NativeTheme {
        label: "Dark Modern",
        id: "dark-modern",
        build: || DARK_MODERN.build(false),
    },
    NativeTheme {
        label: "Light Modern",
        id: "light-modern",
        build: || LIGHT_MODERN.build(true),
    },
    NativeTheme {
        label: "Dracula",
        id: "dracula",
        build: || DRACULA.build(false),
    },
    NativeTheme {
        label: "Nord",
        id: "nord",
        build: || NORD.build(false),
    },
    NativeTheme {
        label: "Catppuccin Latte",
        id: "catppuccin-latte",
        build: || LATTE.build(true),
    },
    NativeTheme {
        label: "Catppuccin Frappé",
        id: "catppuccin-frappe",
        build: || FRAPPE.build(false),
    },
    NativeTheme {
        label: "Catppuccin Macchiato",
        id: "catppuccin-macchiato",
        build: || MACCHIATO.build(false),
    },
    NativeTheme {
        label: "Catppuccin Mocha",
        id: "catppuccin-mocha",
        build: || MOCHA.build(false),
    },
    NativeTheme {
        label: "One Dark Pro",
        id: "one-dark-pro",
        build: || extra::ONE_DARK_PRO.build(false),
    },
    NativeTheme {
        label: "One Dark Pro Darker",
        id: "one-dark-pro-darker",
        build: || extra::ONE_DARK_DARKER.build(false),
    },
    NativeTheme {
        label: "One Dark Pro Flat",
        id: "one-dark-pro-flat",
        build: || extra::ONE_DARK_FLAT.build(false),
    },
    NativeTheme {
        label: "One Dark Pro Mix",
        id: "one-dark-pro-mix",
        build: || extra::ONE_DARK_MIX.build(false),
    },
    NativeTheme {
        label: "GitHub Light Default",
        id: "github-light-default",
        build: || extra::GITHUB_LIGHT.build(true),
    },
    NativeTheme {
        label: "GitHub Dark Default",
        id: "github-dark-default",
        build: || extra::GITHUB_DARK.build(false),
    },
];

pub(crate) fn lookup(name: &str) -> Option<&'static NativeTheme> {
    let name = match name {
        "Obsidian" => "obsidian",
        "Catppuccin Frappe" => "catppuccin-frappe",
        other => other,
    };
    THEMES
        .iter()
        .find(|theme| name == theme.id || name == theme.label)
}

struct Palette {
    editor: u32,
    sidebar: u32,
    titlebar: u32,
    activity: u32,
    status: u32,
    raised: u32,
    border: u32,
    selection: u32,
    text: u32,
    muted: u32,
    comment: u32,
    accent: u32,
    keyword: u32,
    function: u32,
    ty: u32,
    string: u32,
    number: u32,
    error: u32,
    warning: u32,
    success: u32,
}

impl Palette {
    fn build(&self, light: bool) -> Theme {
        let editor = rgb(self.editor);
        let sidebar = rgb(self.sidebar);
        let raised = rgb(self.raised);
        let border = rgb(self.border);
        let accent = rgb(self.accent);
        let text = rgb(self.text);
        let muted = rgb(self.muted);
        let selection = rgba(self.selection);
        Theme {
            bg_app: editor,
            bg_titlebar: rgb(self.titlebar),
            bg_activity_bar: rgb(self.activity),
            bg_sidebar: sidebar,
            bg_editor: editor,
            bg_status_bar: rgb(self.status),
            bg_panel: sidebar,
            bg_surface: sidebar,
            bg_card: sidebar,
            bg_raised: raised,
            bg_composer: raised,
            bg_input: editor,
            bg_glass_card: sidebar.opacity(0.96),
            bg_glass_overlay: editor.opacity(0.93),
            bg_hover: accent.opacity(0.10),
            bg_active: accent.opacity(0.20),
            active_line_bg: border.opacity(0.22),
            active_line_border: accent.opacity(0.30),
            editor_foreground: text,
            editor_selection: selection,
            border_subtle: border,
            border_focus: accent,
            border_composer: border,
            border_glass: border,
            ring_focus: accent,
            text_primary: text,
            text_muted: muted,
            text_subtle: muted,
            text_on_accent: if light { rgb(0xffffff) } else { editor },
            accent,
            accent_hover: accent.opacity(0.88),
            accent_glow: accent.opacity(0.16),
            accent_gradient_from: accent,
            accent_gradient_to: accent,
            glow_accent: accent.opacity(0.16),
            glow_subtle: accent.opacity(0.07),
            pill_bg: accent.opacity(0.08),
            pill_border: accent.opacity(0.28),
            pill_hover_bg: accent.opacity(0.14),
            pill_hover_border: accent.opacity(0.38),
            status_green: rgb(self.success),
            status_yellow: rgb(self.warning),
            status_red: rgb(self.error),
            status_blue: accent,
            syn_keyword: rgb(self.keyword),
            syn_function: rgb(self.function),
            syn_type: rgb(self.ty),
            syn_string: rgb(self.string),
            syn_comment: rgb(self.comment),
            syn_number: rgb(self.number),
            syn_variable: text,
            ..if light {
                Theme::light()
            } else {
                Theme::cursor_dark()
            }
        }
    }
}

const DARK_MODERN: Palette = Palette {
    editor: 0x1f1f1f,
    sidebar: 0x181818,
    titlebar: 0x181818,
    activity: 0x181818,
    status: 0x181818,
    raised: 0x313131,
    border: 0x313131,
    selection: 0x264f78ff,
    text: 0xcccccc,
    muted: 0x9d9d9d,
    comment: 0x6a9955,
    accent: 0x0078d4,
    keyword: 0x569cd6,
    function: 0xdcdcaa,
    ty: 0x4ec9b0,
    string: 0xce9178,
    number: 0xb5cea8,
    error: 0xf48771,
    warning: 0xcca700,
    success: 0x81b88b,
};

const LIGHT_MODERN: Palette = Palette {
    editor: 0xffffff,
    sidebar: 0xf8f8f8,
    titlebar: 0xf8f8f8,
    activity: 0xf8f8f8,
    status: 0xf8f8f8,
    raised: 0xf3f3f3,
    border: 0xe5e5e5,
    selection: 0xadd6ffff,
    text: 0x3b3b3b,
    muted: 0x3b3b3b,
    comment: 0x008000,
    accent: 0x005fb8,
    keyword: 0x0000ff,
    function: 0x795e26,
    ty: 0x267f99,
    string: 0xa31515,
    number: 0x098658,
    error: 0xa1260d,
    warning: 0x895503,
    success: 0x587c0c,
};

const DRACULA: Palette = Palette {
    editor: 0x282a36,
    sidebar: 0x21222c,
    titlebar: 0x21222c,
    activity: 0x343746,
    status: 0x191a21,
    raised: 0x343746,
    border: 0x44475a,
    selection: 0x44475aff,
    text: 0xf8f8f2,
    muted: 0xb7b9c6,
    comment: 0x6272a4,
    accent: 0xbd93f9,
    keyword: 0xff79c6,
    function: 0x50fa7b,
    ty: 0x8be9fd,
    string: 0xf1fa8c,
    number: 0xbd93f9,
    error: 0xff5555,
    warning: 0xffb86c,
    success: 0x50fa7b,
};

const NORD: Palette = Palette {
    editor: 0x2e3440,
    sidebar: 0x2e3440,
    titlebar: 0x2e3440,
    activity: 0x2e3440,
    status: 0x3b4252,
    raised: 0x3b4252,
    border: 0x434c5e,
    selection: 0x434c5ecc,
    text: 0xd8dee9,
    muted: 0xb5bdcc,
    comment: 0x616e88,
    accent: 0x88c0d0,
    keyword: 0x81a1c1,
    function: 0x88c0d0,
    ty: 0x8fbcbb,
    string: 0xa3be8c,
    number: 0xb48ead,
    error: 0xbf616a,
    warning: 0xebcb8b,
    success: 0xa3be8c,
};

const LATTE: Palette = Palette {
    editor: 0xeff1f5,
    sidebar: 0xe6e9ef,
    titlebar: 0xdce0e8,
    activity: 0xdce0e8,
    status: 0xe6e9ef,
    raised: 0xccd0da,
    border: 0xacb0be,
    selection: 0xacb0be80,
    text: 0x4c4f69,
    muted: 0x6c6f85,
    comment: 0x7c7f93,
    accent: 0x1e66f5,
    keyword: 0x8839ef,
    function: 0x1e66f5,
    ty: 0xdf8e1d,
    string: 0x40a02b,
    number: 0xfe640b,
    error: 0xd20f39,
    warning: 0xdf8e1d,
    success: 0x40a02b,
};

const FRAPPE: Palette = Palette {
    editor: 0x303446,
    sidebar: 0x292c3c,
    titlebar: 0x232634,
    activity: 0x232634,
    status: 0x292c3c,
    raised: 0x414559,
    border: 0x626880,
    selection: 0x62688080,
    text: 0xc6d0f5,
    muted: 0xa5adce,
    comment: 0x949cbb,
    accent: 0x8caaee,
    keyword: 0xca9ee6,
    function: 0x8caaee,
    ty: 0xe5c890,
    string: 0xa6d189,
    number: 0xef9f76,
    error: 0xe78284,
    warning: 0xe5c890,
    success: 0xa6d189,
};

const MACCHIATO: Palette = Palette {
    editor: 0x24273a,
    sidebar: 0x1e2030,
    titlebar: 0x181926,
    activity: 0x181926,
    status: 0x1e2030,
    raised: 0x363a4f,
    border: 0x5b6078,
    selection: 0x5b607880,
    text: 0xcad3f5,
    muted: 0xa5adcb,
    comment: 0x939ab7,
    accent: 0x8aadf4,
    keyword: 0xc6a0f6,
    function: 0x8aadf4,
    ty: 0xeed49f,
    string: 0xa6da95,
    number: 0xf5a97f,
    error: 0xed8796,
    warning: 0xeed49f,
    success: 0xa6da95,
};

const MOCHA: Palette = Palette {
    editor: 0x1e1e2e,
    sidebar: 0x181825,
    titlebar: 0x11111b,
    activity: 0x11111b,
    status: 0x181825,
    raised: 0x313244,
    border: 0x585b70,
    selection: 0x585b7080,
    text: 0xcdd6f4,
    muted: 0xa6adc8,
    comment: 0x9399b2,
    accent: 0x89b4fa,
    keyword: 0xcba6f7,
    function: 0x89b4fa,
    ty: 0xf9e2af,
    string: 0xa6e3a1,
    number: 0xfab387,
    error: 0xf38ba8,
    warning: 0xf9e2af,
    success: 0xa6e3a1,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_palettes_resolve_by_label_and_persisted_id() {
        let cases = [
            ("Dark Modern", "dark-modern", 0x1f1f1f, 0xcccccc),
            ("Light Modern", "light-modern", 0xffffff, 0x3b3b3b),
            ("Dracula", "dracula", 0x282a36, 0xf8f8f2),
            ("Nord", "nord", 0x2e3440, 0xd8dee9),
            ("Catppuccin Latte", "catppuccin-latte", 0xeff1f5, 0x4c4f69),
            ("Catppuccin Frappé", "catppuccin-frappe", 0x303446, 0xc6d0f5),
            (
                "Catppuccin Macchiato",
                "catppuccin-macchiato",
                0x24273a,
                0xcad3f5,
            ),
            ("Catppuccin Mocha", "catppuccin-mocha", 0x1e1e2e, 0xcdd6f4),
            ("One Dark Pro", "one-dark-pro", 0x282c34, 0xabb2bf),
            (
                "One Dark Pro Darker",
                "one-dark-pro-darker",
                0x23272e,
                0xabb2bf,
            ),
            ("One Dark Pro Flat", "one-dark-pro-flat", 0x282c34, 0xabb2bf),
            ("One Dark Pro Mix", "one-dark-pro-mix", 0x282c34, 0xabb2bf),
            (
                "GitHub Light Default",
                "github-light-default",
                0xffffff,
                0x1f2328,
            ),
            (
                "GitHub Dark Default",
                "github-dark-default",
                0x0d1117,
                0xe6edf3,
            ),
        ];
        for (label, id, background, foreground) in cases {
            assert_eq!(Theme::builtin_id(label), Some(id));
            let theme = Theme::resolve(id, &[]).unwrap();
            assert_eq!(theme.bg_editor, rgb(background));
            assert_eq!(theme.editor_foreground, rgb(foreground));
        }
        assert_eq!(
            Theme::resolve("Nord", &[]).unwrap().editor_selection,
            rgba(0x434c5ecc)
        );
        assert_eq!(
            Theme::resolve("Dracula", &[]).unwrap().editor_selection,
            rgba(0x44475aff)
        );
    }
}
