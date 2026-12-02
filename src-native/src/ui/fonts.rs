use gpui_kit::gpui::{App, FontFeatures};
use std::borrow::Cow;
use std::sync::OnceLock;

pub(crate) const EDITOR_FAMILY: &str = "CommitMono";
pub(crate) const TERMINAL_FAMILY: &str = "Cascadia Code NF";
pub(crate) const EDITOR_FONT_SIZE: f32 = 14.0;

pub(crate) fn install(cx: &App) {
    let faces: [&[u8]; 4] = [
        include_bytes!("../../assets/fonts/CommitMono-400-Regular.otf"),
        include_bytes!("../../assets/fonts/CommitMono-700-Regular.otf"),
        include_bytes!("../../assets/fonts/CascadiaCodeNF.ttf"),
        include_bytes!("../../assets/fonts/CascadiaCodeNFItalic.ttf"),
    ];
    if let Err(error) = cx
        .text_system()
        .add_fonts(faces.into_iter().map(Cow::Borrowed).collect())
    {
        eprintln!("Could not load the bundled editor and terminal fonts: {error}");
    }
}

pub(crate) fn editor_features() -> FontFeatures {
    static FEATURES: OnceLock<FontFeatures> = OnceLock::new();
    FEATURES
        .get_or_init(FontFeatures::disable_ligatures)
        .clone()
}
