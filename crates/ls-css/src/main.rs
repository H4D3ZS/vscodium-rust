//! `vscodium-css-ls`: CSS/SCSS/Less language server over stdio.

use ls_css::rpc::serve;
use ls_css::server::CssServer;
use std::io::{stdin, stdout, BufReader, BufWriter};

fn main() {
    let mut server = CssServer::default();
    let mut r = BufReader::new(stdin().lock());
    let mut w = BufWriter::new(stdout().lock());
    std::process::exit(serve(&mut server, &mut r, &mut w));
}
