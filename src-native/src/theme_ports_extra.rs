//! Hand-mapped One Dark Pro and GitHub palettes from the pinned upstream sources.

use super::Palette;

pub(super) const ONE_DARK_PRO: Palette = Palette {
    editor: 0x282c34,
    sidebar: 0x21252b,
    titlebar: 0x282c34,
    activity: 0x282c34,
    status: 0x21252b,
    raised: 0x1d1f23,
    border: 0x3e4451,
    selection: 0x67769660,
    text: 0xabb2bf,
    muted: 0x828997,
    comment: 0x5c6370,
    accent: 0x61afef,
    keyword: 0xc678dd,
    function: 0x61afef,
    ty: 0xe5c07b,
    string: 0x98c379,
    number: 0xd19a66,
    error: 0xc24038,
    warning: 0xd19a66,
    success: 0x98c379,
};

pub(super) const ONE_DARK_DARKER: Palette = Palette {
    editor: 0x23272e,
    sidebar: 0x1e2227,
    titlebar: 0x23272e,
    activity: 0x23272e,
    status: 0x1e2227,
    ..ONE_DARK_PRO
};

pub(super) const ONE_DARK_FLAT: Palette = Palette {
    sidebar: 0x282c34,
    status: 0x282c34,
    raised: 0x21252b,
    ..ONE_DARK_PRO
};

pub(super) const ONE_DARK_MIX: Palette = Palette {
    titlebar: 0x21252b,
    activity: 0x21252b,
    ..ONE_DARK_PRO
};

pub(super) const GITHUB_LIGHT: Palette = Palette {
    editor: 0xffffff,
    sidebar: 0xf6f8fa,
    titlebar: 0xf6f8fa,
    activity: 0xf6f8fa,
    status: 0xf6f8fa,
    raised: 0xf6f8fa,
    border: 0xd0d7de,
    selection: 0x0969da33,
    text: 0x1f2328,
    muted: 0x656d76,
    comment: 0x6e7781,
    accent: 0x0969da,
    keyword: 0xcf222e,
    function: 0x8250df,
    ty: 0x116329,
    string: 0x0a3069,
    number: 0x0550ae,
    error: 0xcf222e,
    warning: 0x9a6700,
    success: 0x1a7f37,
};

pub(super) const GITHUB_DARK: Palette = Palette {
    editor: 0x0d1117,
    sidebar: 0x010409,
    titlebar: 0x161b22,
    activity: 0x0d1117,
    status: 0x0d1117,
    raised: 0x161b22,
    border: 0x30363d,
    selection: 0x2f81f74d,
    text: 0xe6edf3,
    muted: 0x7d8590,
    comment: 0x8b949e,
    accent: 0x2f81f7,
    keyword: 0xff7b72,
    function: 0xd2a8ff,
    ty: 0x7ee787,
    string: 0xa5d6ff,
    number: 0x79c0ff,
    error: 0xf85149,
    warning: 0xd29922,
    success: 0x3fb950,
};
