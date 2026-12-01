//! Static tables for CSS Emmet: property abbreviations, whole-abbreviation
//! templates, keyword values and unitless properties.

/// Property abbreviation -> canonical property.
pub const PROPS: &[(&str, &str)] = &[
    ("d", "display"), ("pos", "position"), ("t", "top"), ("r", "right"), ("b", "bottom"), ("l", "left"),
    ("z", "z-index"), ("fl", "float"), ("cl", "clear"), ("ov", "overflow"), ("ovx", "overflow-x"),
    ("ovy", "overflow-y"), ("v", "visibility"), ("zm", "zoom"), ("cur", "cursor"), ("bxz", "box-sizing"),
    ("bxsh", "box-shadow"), ("m", "margin"), ("mt", "margin-top"), ("mr", "margin-right"),
    ("mb", "margin-bottom"), ("ml", "margin-left"), ("p", "padding"), ("pt", "padding-top"),
    ("pr", "padding-right"), ("pb", "padding-bottom"), ("pl", "padding-left"), ("w", "width"),
    ("h", "height"), ("maw", "max-width"), ("mah", "max-height"), ("miw", "min-width"),
    ("mih", "min-height"), ("bd", "border"), ("bdt", "border-top"), ("bdr", "border-right"),
    ("bdb", "border-bottom"), ("bdl", "border-left"), ("bdc", "border-color"), ("bds", "border-style"),
    ("bdw", "border-width"), ("bdrs", "border-radius"), ("bdtlrs", "border-top-left-radius"),
    ("bdtrrs", "border-top-right-radius"), ("bdbrrs", "border-bottom-right-radius"),
    ("bdblrs", "border-bottom-left-radius"), ("bdi", "border-image"), ("bdcl", "border-collapse"),
    ("bdsp", "border-spacing"), ("bdtc", "border-top-color"), ("bdrc", "border-right-color"),
    ("bdbc", "border-bottom-color"), ("bdlc", "border-left-color"), ("bdts", "border-top-style"),
    ("bdtw", "border-top-width"), ("ol", "outline"), ("olc", "outline-color"), ("ols", "outline-style"),
    ("olw", "outline-width"), ("olo", "outline-offset"), ("bg", "background"), ("bgc", "background-color"),
    ("bgi", "background-image"), ("bgr", "background-repeat"), ("bga", "background-attachment"),
    ("bgp", "background-position"), ("bgpx", "background-position-x"), ("bgpy", "background-position-y"),
    ("bgsz", "background-size"), ("bgo", "background-origin"), ("bgcp", "background-clip"),
    ("bgbm", "background-blend-mode"), ("c", "color"), ("op", "opacity"), ("fz", "font-size"),
    ("ff", "font-family"), ("fw", "font-weight"), ("fs", "font-style"), ("fv", "font-variant"),
    ("fst", "font-stretch"), ("f", "font"), ("lh", "line-height"), ("lts", "letter-spacing"),
    ("ta", "text-align"), ("tt", "text-transform"), ("td", "text-decoration"), ("tdl", "text-decoration-line"),
    ("tdc", "text-decoration-color"), ("tds", "text-decoration-style"), ("ti", "text-indent"),
    ("tsh", "text-shadow"), ("to", "text-overflow"), ("tj", "text-justify"), ("tal", "text-align-last"),
    ("va", "vertical-align"), ("whs", "white-space"), ("wob", "word-break"), ("wow", "word-wrap"),
    ("wos", "word-spacing"), ("ct", "content"), ("q", "quotes"), ("ls", "list-style"),
    ("lst", "list-style-type"), ("lsp", "list-style-position"), ("lsi", "list-style-image"),
    ("tab", "tab-size"), ("tbl", "table-layout"), ("cps", "caption-side"), ("ec", "empty-cells"),
    ("fx", "flex"), ("fxd", "flex-direction"), ("fxw", "flex-wrap"), ("fxf", "flex-flow"),
    ("fxg", "flex-grow"), ("fxsh", "flex-shrink"), ("fxb", "flex-basis"), ("jc", "justify-content"),
    ("ai", "align-items"), ("ac", "align-content"), ("as", "align-self"), ("ji", "justify-items"),
    ("js", "justify-self"), ("ord", "order"), ("gp", "gap"), ("rgp", "row-gap"), ("cgp", "column-gap"),
    ("gd", "grid"), ("gtc", "grid-template-columns"), ("gtr", "grid-template-rows"),
    ("gta", "grid-template-areas"), ("gac", "grid-auto-columns"), ("gar", "grid-auto-rows"),
    ("gaf", "grid-auto-flow"), ("gc", "grid-column"), ("gr", "grid-row"), ("ga", "grid-area"),
    ("gcs", "grid-column-start"), ("gce", "grid-column-end"), ("grs", "grid-row-start"),
    ("gre", "grid-row-end"), ("trs", "transition"), ("trsp", "transition-property"),
    ("trsd", "transition-duration"), ("trstf", "transition-timing-function"), ("trsde", "transition-delay"),
    ("trf", "transform"), ("trfo", "transform-origin"), ("trfs", "transform-style"), ("anim", "animation"),
    ("animn", "animation-name"), ("animdur", "animation-duration"), ("animtf", "animation-timing-function"),
    ("animdel", "animation-delay"), ("animic", "animation-iteration-count"), ("animdir", "animation-direction"),
    ("animfm", "animation-fill-mode"), ("animps", "animation-play-state"), ("pe", "pointer-events"),
    ("us", "user-select"), ("rsz", "resize"), ("apr", "appearance"), ("fil", "filter"),
    ("bdf", "backdrop-filter"), ("objf", "object-fit"), ("objp", "object-position"), ("ar", "aspect-ratio"),
    ("mbm", "mix-blend-mode"), ("wm", "writing-mode"), ("cols", "columns"), ("colc", "column-count"),
    ("colw", "column-width"), ("colr", "column-rule"), ("clp", "clip-path"), ("mask", "mask"),
    ("wc", "will-change"), ("sb", "scroll-behavior"), ("ins", "inset"), ("pc", "place-content"),
    ("pi", "place-items"), ("cnt", "counter-increment"), ("cr", "counter-reset"), ("ovw", "overflow-wrap"),
    ("hy", "hyphens"), ("fsm", "font-smoothing"), ("tco", "touch-action"), ("cc", "caret-color"),
    ("acc", "accent-color"), ("isl", "isolation"), ("ofs", "object-fit"),
];

/// Whole abbreviation -> template (`${n:default}` stops). Checked before `PROPS`.
pub const SPECIAL: &[(&str, &str)] = &[
    ("df", "display: flex"), ("dif", "display: inline-flex"), ("dg", "display: grid"),
    ("db", "display: block"), ("dib", "display: inline-block"), ("di", "display: inline"),
    ("dn", "display: none"), ("dt", "display: table"), ("dtc", "display: table-cell"),
    ("posa", "position: absolute"), ("posr", "position: relative"), ("posf", "position: fixed"),
    ("poss", "position: static"), ("posst", "position: sticky"), ("fll", "float: left"),
    ("flr", "float: right"), ("fln", "float: none"), ("bd", "border: 1px solid #000"),
    ("bdn", "border: none"), ("bxsh", "box-shadow: ${1:0} ${2:0} ${3:5px} ${4:#000}"),
    ("trs", "transition: ${1:all} ${2:0.3s} ${3:ease}"), ("trf", "transform: ${1}"),
    ("anim", "animation: ${1:name} ${2:1s} ${3:ease}"), ("ovh", "overflow: hidden"),
    ("ova", "overflow: auto"), ("ovs", "overflow: scroll"), ("tac", "text-align: center"),
];

const ALIGN: &[(&str, &str)] = &[
    ("c", "center"), ("fs", "flex-start"), ("fe", "flex-end"), ("s", "stretch"), ("b", "baseline"),
    ("st", "start"), ("e", "end"), ("sb", "space-between"), ("sa", "space-around"), ("se", "space-evenly"),
];
const BORDER: &[(&str, &str)] = &[
    ("n", "none"), ("s", "solid"), ("d", "dashed"), ("dt", "dotted"), ("db", "double"), ("h", "hidden"),
];
const OVERFLOW: &[(&str, &str)] =
    &[("v", "visible"), ("h", "hidden"), ("s", "scroll"), ("a", "auto"), ("c", "clip")];
const TIMING: &[(&str, &str)] =
    &[("e", "ease"), ("ei", "ease-in"), ("eo", "ease-out"), ("eio", "ease-in-out"), ("l", "linear")];

/// Comma separated canonical properties -> keyword abbreviations.
pub const KEYWORDS: &[(&str, &[(&str, &str)])] = &[
    ("display", &[("f", "flex"), ("if", "inline-flex"), ("g", "grid"), ("ig", "inline-grid"), ("b", "block"),
        ("ib", "inline-block"), ("i", "inline"), ("n", "none"), ("t", "table"), ("tc", "table-cell"),
        ("tr", "table-row"), ("c", "contents"), ("li", "list-item"), ("fr", "flow-root")]),
    ("position", &[("s", "static"), ("a", "absolute"), ("r", "relative"), ("f", "fixed"), ("st", "sticky")]),
    ("float,clear", &[("l", "left"), ("r", "right"), ("n", "none"), ("b", "both")]),
    ("text-align,text-align-last", &[("l", "left"), ("c", "center"), ("r", "right"), ("j", "justify"),
        ("s", "start"), ("e", "end")]),
    ("text-transform", &[("n", "none"), ("c", "capitalize"), ("u", "uppercase"), ("l", "lowercase")]),
    ("text-decoration,text-decoration-line", &[("n", "none"), ("u", "underline"), ("o", "overline"),
        ("l", "line-through")]),
    ("cursor", &[("p", "pointer"), ("d", "default"), ("a", "auto"), ("h", "help"), ("m", "move"),
        ("t", "text"), ("c", "crosshair"), ("w", "wait"), ("na", "not-allowed"), ("g", "grab"),
        ("gb", "grabbing"), ("z", "zoom-in")]),
    ("overflow,overflow-x,overflow-y", OVERFLOW),
    ("visibility", &[("v", "visible"), ("h", "hidden"), ("c", "collapse")]),
    ("white-space", &[("n", "normal"), ("nw", "nowrap"), ("p", "pre"), ("pw", "pre-wrap"), ("pl", "pre-line")]),
    ("font-style", &[("n", "normal"), ("i", "italic"), ("o", "oblique")]),
    ("font-weight", &[("n", "normal"), ("b", "bold"), ("l", "lighter"), ("br", "bolder")]),
    ("vertical-align", &[("b", "baseline"), ("t", "top"), ("m", "middle"), ("bt", "bottom"),
        ("tt", "text-top"), ("tb", "text-bottom"), ("s", "sub"), ("sp", "super")]),
    ("flex-direction", &[("r", "row"), ("rr", "row-reverse"), ("c", "column"), ("cr", "column-reverse")]),
    ("flex-wrap", &[("n", "nowrap"), ("w", "wrap"), ("wr", "wrap-reverse")]),
    ("justify-content,align-content,align-items,align-self,justify-items,justify-self,place-content,place-items", ALIGN),
    ("box-sizing", &[("cb", "content-box"), ("bb", "border-box")]),
    ("background-repeat", &[("r", "repeat"), ("n", "no-repeat"), ("x", "repeat-x"), ("y", "repeat-y")]),
    ("background-size,object-fit", &[("c", "cover"), ("ct", "contain"), ("f", "fill"), ("sd", "scale-down")]),
    ("background-attachment", &[("f", "fixed"), ("s", "scroll"), ("l", "local")]),
    ("border,border-top,border-right,border-bottom,border-left,border-style,outline,outline-style", BORDER),
    ("text-overflow", &[("e", "ellipsis"), ("c", "clip")]),
    ("word-break", &[("n", "normal"), ("b", "break-all"), ("k", "keep-all"), ("ba", "break-word")]),
    ("pointer-events", &[("n", "none"), ("a", "auto")]),
    ("user-select", &[("n", "none"), ("a", "auto"), ("t", "text"), ("al", "all")]),
    ("resize", &[("n", "none"), ("b", "both"), ("h", "horizontal"), ("v", "vertical")]),
    ("list-style,list-style-type", &[("n", "none"), ("d", "disc"), ("c", "circle"), ("s", "square"),
        ("dc", "decimal")]),
    ("border-collapse", &[("c", "collapse"), ("s", "separate")]),
    ("table-layout", &[("a", "auto"), ("f", "fixed")]),
    ("transition-timing-function,animation-timing-function", TIMING),
    ("color,background-color,border-color,outline-color", &[("t", "transparent"), ("cc", "currentColor")]),
];

/// Global fallback keywords for any property.
pub const COMMON: &[(&str, &str)] = &[("a", "auto"), ("n", "none"), ("i", "inherit"), ("u", "unset")];

/// Properties whose bare numbers stay unitless.
pub const UNITLESS: &[&str] = &[
    "z-index", "opacity", "font-weight", "flex", "flex-grow", "flex-shrink", "order", "zoom",
    "tab-size", "column-count", "animation-iteration-count", "grid-column", "grid-row", "columns",
    "aspect-ratio",
];
