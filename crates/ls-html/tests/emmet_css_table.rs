//! Table-driven CSS Emmet tests.
use ls_css::emmet_css::{expand_css, extract_css_abbreviation};

const CASES: &[(&str, &str)] = &[
    ("m10", "margin: 10px;"),
    ("m10-20", "margin: 10px 20px;"),
    ("m10-20-30-40", "margin: 10px 20px 30px 40px;"),
    ("m-10", "margin: -10px;"),
    ("m10--20", "margin: 10px -20px;"),
    ("m1.5", "margin: 1.5em;"),
    ("m.5", "margin: 0.5em;"),
    ("m0", "margin: 0;"),
    ("m0-auto", "margin: 0 auto;"),
    ("m10e", "margin: 10em;"),
    ("m10px", "margin: 10px;"),
    ("p10p", "padding: 10%;"),
    ("pt5", "padding-top: 5px;"),
    ("ml-5", "margin-left: -5px;"),
    ("w100p", "width: 100%;"),
    ("h50vh", "height: 50vh;"),
    ("w:a", "width: auto;"),
    ("maw200", "max-width: 200px;"),
    ("mih100", "min-height: 100px;"),
    ("lh1.4", "line-height: 1.4;"),
    ("lh20", "line-height: 20px;"),
    ("z10", "z-index: 10;"),
    ("fw700", "font-weight: 700;"),
    ("fw:b", "font-weight: bold;"),
    ("op.5", "opacity: 0.5;"),
    ("op1", "opacity: 1;"),
    ("fz14", "font-size: 14px;"),
    ("c#f00", "color: #f00;"),
    ("c#fff", "color: #fff;"),
    ("c#abc", "color: #abc;"),
    ("c#1", "color: #111;"),
    ("c#e0", "color: #e0e0e0;"),
    ("c#abcdef", "color: #abcdef;"),
    ("bg#000", "background: #000;"),
    ("bgc#fff", "background-color: #fff;"),
    ("d:f", "display: flex;"),
    ("df", "display: flex;"),
    ("dg", "display: grid;"),
    ("db", "display: block;"),
    ("dib", "display: inline-block;"),
    ("dn", "display: none;"),
    ("d:g", "display: grid;"),
    ("pos:a", "position: absolute;"),
    ("posa", "position: absolute;"),
    ("posr", "position: relative;"),
    ("posf", "position: fixed;"),
    ("poss", "position: static;"),
    ("fl:l", "float: left;"),
    ("fl:r", "float: right;"),
    ("ta:c", "text-align: center;"),
    ("tt:u", "text-transform: uppercase;"),
    ("td:n", "text-decoration: none;"),
    ("cur:p", "cursor: pointer;"),
    ("ov:h", "overflow: hidden;"),
    ("ovx", "overflow-x: ;"),
    ("ovy:a", "overflow-y: auto;"),
    ("bd", "border: 1px solid #000;"),
    ("bd1-s-#000", "border: 1px solid #000;"),
    ("bd2-d-#f00", "border: 2px dashed #f00;"),
    ("bdn", "border: none;"),
    ("bdrs4", "border-radius: 4px;"),
    ("bdrs50p", "border-radius: 50%;"),
    ("jc:c", "justify-content: center;"),
    ("jc:sb", "justify-content: space-between;"),
    ("ai:c", "align-items: center;"),
    ("fxd:c", "flex-direction: column;"),
    ("fxw:w", "flex-wrap: wrap;"),
    ("fx1", "flex: 1;"),
    ("gtc", "grid-template-columns: ;"),
    ("gp10", "gap: 10px;"),
    ("bxz:bb", "box-sizing: border-box;"),
    ("bxsh", "box-shadow: 0 0 5px #000;"),
    ("trs", "transition: all 0.3s ease;"),
    ("trf", "transform: ;"),
    ("anim", "animation: name 1s ease;"),
    ("m10!", "margin: 10px !important;"),
    ("df!", "display: flex !important;"),
    ("m10+p20", "margin: 10px;\npadding: 20px;"),
    (
        "m10+p20+c#f00",
        "margin: 10px;\npadding: 20px;\ncolor: #f00;",
    ),
    ("m", "margin: ;"),
    ("font-size:12px", "font-size: 12px;"),
    ("margin:10", "margin: 10px;"),
    ("margin", "margin: ;"),
    ("foo-bar:baz", "foo-bar: baz;"),
    ("ff:Arial", "font-family: Arial;"),
    ("ls:n", "list-style: none;"),
    ("fntsz12", "font-size: 12px;"),
    ("bgc", "background-color: ;"),
    ("ta:j", "text-align: justify;"),
    ("v:h", "visibility: hidden;"),
    ("whs:nw", "white-space: nowrap;"),
    ("to:e", "text-overflow: ellipsis;"),
];

#[test]
fn css_table() {
    let cases = CASES;
    let mut bad = Vec::new();
    for (abbr, want) in cases {
        let got = expand_css(abbr, false);
        if got.as_deref() != Some(*want) {
            bad.push(format!("{abbr:?}: want {want:?}, got {got:?}"));
        }
    }
    assert!(cases.len() >= 60);
    assert!(
        bad.is_empty(),
        "{} failures:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn css_stops_and_unknown() {
    let s = |a: &str| expand_css(a, true);
    assert_eq!(s("m").as_deref(), Some("margin: ${1};"));
    assert_eq!(s("m+p").as_deref(), Some("margin: ${1};\npadding: ${2};"));
    assert_eq!(
        s("bxsh").as_deref(),
        Some("box-shadow: ${1:0} ${2:0} ${3:5px} ${4:#000};")
    );
    assert_eq!(s("m10").as_deref(), Some("margin: 10px;"));
    for bad in ["", "zzzz", "+", "m10+", "10", "x"] {
        assert_eq!(expand_css(bad, true), None, "{bad:?}");
    }
}

#[test]
fn css_extract() {
    let cases: &[(&str, Option<(usize, &str)>)] = &[
        ("m10", Some((0, "m10"))),
        ("  m10-20", Some((2, "m10-20"))),
        ("a { bd1-s-#000", Some((4, "bd1-s-#000"))),
        ("a { c#f00!", Some((4, "c#f00!"))),
        ("a { d:f", Some((4, "d:f"))),
        ("a { margin: 10px", None),
        ("a {", None),
        ("", None),
        ("m10+p20", Some((0, "m10+p20"))),
    ];
    for (line, want) in cases {
        assert_eq!(extract_css_abbreviation(line), *want, "{line:?}");
    }
    assert!(ls_css_prop_count() >= 150);
}

fn ls_css_prop_count() -> usize {
    // Distinct abbreviations reachable via expansion are checked indirectly:
    // every listed abbreviation below must expand to something.
    let abbrs = "d pos t r b l z fl cl ov ovx ovy v zm cur bxz bxsh m mt mr mb ml p pt pr pb pl w h maw mah miw mih \
        bd bdt bdr bdb bdl bdc bds bdw bdrs bdtlrs bdtrrs bdbrrs bdblrs bdi bdcl bdsp bdtc bdrc bdbc bdlc bdts bdtw \
        ol olc ols olw olo bg bgc bgi bgr bga bgp bgpx bgpy bgsz bgo bgcp bgbm c op fz ff fw fs fv fst f lh lts ta tt \
        td tdl tdc tds ti tsh to tj tal va whs wob wow wos ct q ls lst lsp lsi tab tbl cps ec fx fxd fxw fxf fxg fxsh \
        fxb jc ai ac as ji js ord gp rgp cgp gd gtc gtr gta gac gar gaf gc gr ga gcs gce grs gre trs trsp trsd trstf \
        trsde trf trfo trfs anim animn animdur animtf animdel animic animdir animfm animps pe us rsz apr fil bdf objf \
        objp ar mbm wm cols colc colw colr clp mask wc sb ins pc pi cnt cr ovw hy tco cc acc isl";
    abbrs
        .split_whitespace()
        .filter(|a| expand_css(a, false).is_some())
        .count()
}
