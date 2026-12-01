use proc_macro::{TokenStream, TokenTree};

/// Marks `fn activate(ctx: &mut Context) -> Result<(), String>` as the entry
/// point and generates `main`, which runs the IPC loop (`extension_sdk::run`).
#[proc_macro_attribute]
pub fn extension(_args: TokenStream, item: TokenStream) -> TokenStream {
    let mut tokens = item.clone().into_iter();
    let mut name = None;
    while let Some(t) = tokens.next() {
        if matches!(&t, TokenTree::Ident(i) if i.to_string() == "fn") {
            if let Some(TokenTree::Ident(n)) = tokens.next() {
                name = Some(n.to_string());
            }
            break;
        }
    }
    let Some(name) = name else {
        return "compile_error!(\"#[extension] must be applied to a fn\");".parse().unwrap();
    };
    let mut out = item;
    out.extend(format!("fn main() {{ ::extension_sdk::run({name}) }}").parse::<TokenStream>().unwrap());
    out
}
