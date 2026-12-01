//! Dev tool: `cargo run --example render_samples -- <out_dir>` writes sample
//! Mermaid diagrams and a JSON graph layout as PNGs for eyeballing.

use std::fmt::Write as _;
use visual::json::{build_graph, layout_graph, Tree};
use visual::mermaid::{rasterize, render};

const FLOW: &str = "flowchart LR\n  A[Request] --> B{Valid?}\n  B -- yes --> C[Handle]\n  B -- no --> D[Reject]\n  C --> E((Done))\n  subgraph Backend\n    C --> F[(DB)]\n  end";
const SEQ: &str = "sequenceDiagram\n  participant U as User\n  participant S as Server\n  U->>S: GET /items\n  S-->>U: 200 OK\n  Note over U,S: cached\n  U->>S: POST /items";
const CLASS: &str = "classDiagram\n  class Animal {\n    +String name\n    +eat()\n  }\n  class Dog {\n    +bark()\n  }\n  Animal <|-- Dog\n  Animal <|-- Cat";
const JSON: &str = r#"{"name":"vscodium","version":"1.0.0","authors":[{"name":"a","email":"a@x.io"},{"name":"b","email":"b@x.io"}],"deps":{"gpui":{"version":"0.6","features":["x","y"]},"serde":{"version":"1"}},"scripts":{"build":"cargo build","test":"cargo test"},"private":true}"#;

fn graph_svg() -> String {
    let t = Tree::parse(JSON).unwrap();
    let mut g = build_graph(&t, &t.default_expanded(10, 1000));
    layout_graph(&mut g);
    let (w, h) = (g.width + 40.0, g.height + 40.0);
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\"><rect width=\"100%\" height=\"100%\" fill=\"#0f1117\"/><g transform=\"translate(20 20)\" font-family=\"monospace\" font-size=\"12\">"
    );
    for e in &g.edges {
        let (a, b) = (&g.nodes[e.from], &g.nodes[e.to]);
        let (x1, y1) = (
            a.x + a.w,
            a.y + visual::json::HEADER_H + (e.row as f32 + 0.5) * visual::json::ROW_H,
        );
        let (x2, y2) = (b.x, b.y + visual::json::HEADER_H / 2.0);
        let mx = (x1 + x2) / 2.0;
        let _ = write!(s, "<path d=\"M{x1} {y1} C{mx} {y1} {mx} {y2} {x2} {y2}\" fill=\"none\" stroke=\"#6366f1\"/>");
    }
    for n in &g.nodes {
        let _ = write!(s, "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"6\" fill=\"#1a1d27\" stroke=\"#a78bfa\"/>", n.x, n.y, n.w, n.h);
        let _ = write!(
            s,
            "<text x=\"{}\" y=\"{}\" fill=\"#a78bfa\" font-weight=\"bold\">{}</text>",
            n.x + 10.0,
            n.y + 17.0,
            esc(&n.title)
        );
        for (i, r) in n.rows.iter().enumerate() {
            let y = n.y + visual::json::HEADER_H + (i as f32 + 0.75) * visual::json::ROW_H;
            let _ = write!(s, "<text x=\"{}\" y=\"{y}\" fill=\"#e5e9f0\">{}: <tspan fill=\"#4ade80\">{}</tspan></text>", n.x + 10.0, esc(&r.key), esc(&r.value));
        }
    }
    s.push_str("</g></svg>");
    s
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("out dir"));
    std::fs::create_dir_all(&out).unwrap();
    let jobs = [
        ("flowchart", render(FLOW, true).unwrap()),
        ("sequence", render(SEQ, true).unwrap()),
        ("class", render(CLASS, true).unwrap()),
        ("json_graph", graph_svg()),
    ];
    for (name, svg) in jobs {
        std::fs::write(out.join(format!("{name}.svg")), &svg).unwrap();
        let r = rasterize(&svg, 2.0, Some([15, 17, 23, 255])).unwrap();
        let img = resvg::tiny_skia::PixmapRef::from_bytes(&r.rgba, r.width, r.height).unwrap();
        img.save_png(out.join(format!("{name}.png"))).unwrap();
        println!("{name}: {}x{}", r.width, r.height);
    }
}
