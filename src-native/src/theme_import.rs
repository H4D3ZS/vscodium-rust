use crate::theme::Theme;
use gpui_kit::gpui::{rgb, rgba};
use openvsx::themes::{ThemeColors, ThemeSource};

impl Theme {
    pub(crate) fn builtin_id(name: &str) -> Option<&'static str> {
        crate::theme_ports::lookup(name).map(|theme| theme.id)
    }

    pub(crate) fn resolve(name: &str, themes: &[ThemeSource]) -> openvsx::Result<Self> {
        if let Some(theme) = crate::theme_ports::lookup(name) {
            return Ok((theme.build)());
        }

        let source = themes
            .iter()
            .find(|source| source.key == name)
            .ok_or_else(|| openvsx::Error::Invalid("color theme is unavailable".into()))?;
        let colors = source.load()?;
        let fallback = match (source.light, source.high_contrast) {
            (true, true) => Self {
                border_subtle: rgb(0x333333),
                border_focus: rgb(0x005a9e),
                ..Self::light()
            },
            (true, false) => Self::light(),
            (false, true) => Self::high_contrast(),
            (false, false) => Self::cursor_dark(),
        };
        Ok(fallback.with_extension_colors(&colors))
    }

    fn with_extension_colors(mut self, colors: &ThemeColors) -> Self {
        macro_rules! workbench {
            ($field:ident, $($key:literal),+ $(,)?) => {
                if let Some(color) = [$($key),+].iter().find_map(|key| colors.workbench.get(*key)) {
                    self.$field = rgba(*color);
                }
            };
        }
        workbench!(bg_editor, "editor.background");
        workbench!(
            bg_titlebar,
            "titleBar.activeBackground",
            "editorGroupHeader.tabsBackground"
        );
        workbench!(
            bg_activity_bar,
            "activityBar.background",
            "sideBar.background"
        );
        workbench!(bg_sidebar, "sideBar.background", "editor.background");
        workbench!(bg_app, "editorGroup.emptyBackground", "editor.background");
        workbench!(bg_status_bar, "statusBar.background", "editor.background");
        workbench!(bg_panel, "panel.background", "editor.background");
        workbench!(bg_input, "input.background", "editor.background");
        workbench!(bg_composer, "input.background", "sideBar.background");
        workbench!(bg_card, "editorWidget.background", "sideBar.background");
        workbench!(
            bg_raised,
            "dropdown.background",
            "editorWidget.background",
            "sideBar.background"
        );
        workbench!(bg_surface, "editorWidget.background", "sideBar.background");
        workbench!(
            bg_glass_card,
            "editorWidget.background",
            "sideBar.background"
        );
        workbench!(
            bg_glass_overlay,
            "quickInput.background",
            "editor.background"
        );
        workbench!(bg_hover, "list.hoverBackground");
        workbench!(bg_active, "list.activeSelectionBackground");
        workbench!(
            border_subtle,
            "contrastBorder",
            "panel.border",
            "sideBar.border",
            "widget.border"
        );
        workbench!(border_focus, "contrastActiveBorder", "focusBorder");
        workbench!(border_composer, "input.border", "focusBorder");
        workbench!(border_glass, "widget.border", "panel.border");
        workbench!(ring_focus, "focusBorder");
        workbench!(active_line_bg, "editor.lineHighlightBackground");
        workbench!(active_line_border, "editor.lineHighlightBorder");
        workbench!(editor_selection, "editor.selectionBackground");
        workbench!(text_primary, "foreground", "editor.foreground");
        self.editor_foreground = self.text_primary;
        workbench!(editor_foreground, "editor.foreground");
        self.syn_variable = self.editor_foreground;
        workbench!(text_muted, "descriptionForeground", "sideBar.foreground");
        workbench!(
            text_subtle,
            "disabledForeground",
            "editorLineNumber.foreground"
        );
        workbench!(accent, "button.background", "focusBorder");
        workbench!(accent_hover, "button.hoverBackground", "button.background");
        workbench!(text_on_accent, "button.foreground");
        workbench!(status_green, "gitDecoration.addedResourceForeground");
        workbench!(status_yellow, "editorWarning.foreground");
        workbench!(status_red, "editorError.foreground", "errorForeground");
        workbench!(status_blue, "editorInfo.foreground");
        self.accent_gradient_from = self.accent;
        self.accent_gradient_to = self.accent_hover;
        self.accent_glow = self.accent.opacity(0.16);
        self.glow_accent = self.accent.opacity(0.16);

        self.apply_extension_syntax(colors);
        self
    }

    fn apply_extension_syntax(&mut self, colors: &ThemeColors) {
        for (role, semantic, scopes) in [
            (
                &mut self.syn_keyword,
                &["keyword"][..],
                &["keyword", "keyword.control", "storage.type"][..],
            ),
            (
                &mut self.syn_function,
                &["function", "method"],
                &["entity.name.function", "support.function"],
            ),
            (
                &mut self.syn_type,
                &["type", "class", "enum"],
                &["entity.name.type", "entity.name.class", "support.type"],
            ),
            (
                &mut self.syn_string,
                &["string"],
                &["string", "string.quoted"],
            ),
            (
                &mut self.syn_comment,
                &["comment"],
                &["comment", "comment.line"],
            ),
            (&mut self.syn_number, &["number"], &["constant.numeric"]),
            (
                &mut self.syn_variable,
                &["variable", "parameter"],
                &["variable", "variable.other", "variable.parameter"],
            ),
        ] {
            if let Some(color) = semantic
                .iter()
                .find_map(|key| colors.semantic.get(*key))
                .or_else(|| scopes.iter().find_map(|key| colors.syntax.get(*key)))
            {
                *role = rgba(*color);
            }
        }
    }

    pub(crate) fn high_contrast() -> Self {
        Self {
            bg_app: rgb(0x080808),
            bg_editor: rgb(0x080808),
            bg_sidebar: rgb(0x101010),
            text_primary: rgb(0xffffff),
            editor_foreground: rgb(0xffffff),
            text_muted: rgb(0xe5e5e5),
            text_subtle: rgb(0xc0c0c0),
            border_subtle: rgb(0x818181),
            border_focus: rgb(0xffdf66),
            ring_focus: rgb(0xffdf66),
            ..Self::cursor_dark()
        }
    }

    pub(crate) fn light() -> Self {
        let canvas = rgb(0xffffff);
        let surface = rgb(0xf4f5f7);
        let foreground = rgb(0x20242b);
        let accent = rgb(0x1759a6);
        Self {
            bg_app: canvas,
            bg_editor: canvas,
            bg_panel: canvas,
            bg_input: canvas,
            bg_composer: canvas,
            bg_titlebar: surface,
            bg_activity_bar: surface,
            bg_sidebar: surface,
            bg_status_bar: surface,
            bg_surface: surface,
            bg_card: surface,
            bg_raised: surface,
            bg_glass_card: surface,
            bg_glass_overlay: canvas,
            border_glass: rgb(0xcbd1d9),
            bg_hover: rgba(0x1759a612),
            bg_active: rgba(0x1759a624),
            active_line_bg: rgba(0x1759a60d),
            active_line_border: rgba(0x1759a640),
            editor_selection: rgba(0x1759a63b),
            editor_foreground: foreground,
            border_subtle: rgb(0xd0d5dd),
            border_composer: rgb(0xcbd1d9),
            border_focus: accent,
            ring_focus: accent,
            text_primary: foreground,
            text_muted: rgb(0x454d59),
            text_subtle: rgb(0x596474),
            text_on_accent: canvas,
            accent,
            accent_hover: rgb(0x124780),
            accent_gradient_from: accent,
            accent_gradient_to: rgb(0x124780),
            accent_glow: rgba(0x1759a61f),
            glow_accent: rgba(0x1759a61f),
            glow_subtle: rgba(0x1759a612),
            pill_bg: rgba(0x1759a60d),
            pill_border: rgba(0x1759a633),
            pill_hover_bg: rgba(0x1759a61a),
            pill_hover_border: rgba(0x1759a64d),
            syn_keyword: rgb(0x813b9b),
            syn_function: rgb(0x1759a6),
            syn_type: rgb(0x006e65),
            syn_string: rgb(0x386925),
            syn_comment: rgb(0x606977),
            syn_number: rgb(0x884516),
            syn_variable: foreground,
            status_green: rgb(0x256c32),
            status_yellow: rgb(0x855600),
            status_red: rgb(0xb42136),
            status_blue: accent,
            ..Self::cursor_dark()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openvsx::themes::ThemeContribution;

    #[test]
    fn saved_extension_key_restores_workbench_and_editor_colors() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(
            directory.path().join("theme.json"),
            r##"{
                "colors":{
                    "foreground":"#102030",
                    "editor.foreground":"#405060",
                    "editor.selectionBackground":"#3456"
                },
                "tokenColors":[{"scope":"keyword","settings":{"foreground":"#A12"}}]
            }"##,
        )
        .unwrap();
        let source = ThemeSource::new(
            "acme.sample",
            directory.path(),
            &ThemeContribution {
                id: Some("test-light".into()),
                label: "Test Light".into(),
                path: "theme.json".into(),
                ui_theme: Some("vs".into()),
            },
        )
        .unwrap();
        let saved = serde_json::to_string(&source.key).unwrap();
        let restored: String = serde_json::from_str(&saved).unwrap();
        let theme = Theme::resolve(&restored, &[source]).unwrap();
        assert_eq!(theme.bg_editor, rgb(0xffffff));
        assert_eq!(theme.text_primary, rgb(0x102030));
        assert_eq!(theme.editor_foreground, rgb(0x405060));
        assert_eq!(theme.editor_selection, rgba(0x33445566));
        assert_eq!(theme.syn_keyword, rgb(0xaa1122));
        assert!(Theme::resolve(&restored, &[]).is_err());
        assert_eq!(Theme::builtin_id("Tokyo Night"), Some("tokyo_night"));
    }
}
