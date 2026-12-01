//! The extension's main loop: handshake, then serve requests from the IDE.

use extension_protocol::{read_frame, write_frame, Call, Frame, Reply, PROTOCOL_VERSION};

use crate::api::{Api, Context};

/// Entry point used by `#[extension]`. Never returns.
pub fn run(activate: fn(&mut Context) -> Result<(), String>) -> ! {
    let mut ctx = Context::new(Api::new());
    if let Err(e) = handshake(&mut ctx.api) {
        eprintln!("extension: {e}");
        std::process::exit(2);
    }
    loop {
        let frame = match read_frame(&mut ctx.api.reader) {
            Ok(f) => f,
            Err(_) => std::process::exit(0), // IDE closed the pipe
        };
        let Frame::Req { id, call } = frame else { continue };
        let reply = match call {
            Call::Shutdown => std::process::exit(0),
            Call::Activate => to_reply(activate(&mut ctx)),
            Call::RunCommand { id } => run_command(&mut ctx, &id),
            Call::Complete { path, line, column } => match ctx.complete.take() {
                Some(mut f) => {
                    let items = f(&mut ctx.api, &path, line, column);
                    ctx.complete = Some(f);
                    Reply::Completions(items)
                }
                None => Reply::Completions(Vec::new()),
            },
            Call::Hover { path, line, column } => match ctx.hover.take() {
                Some(mut f) => {
                    let text = f(&mut ctx.api, &path, line, column);
                    ctx.hover = Some(f);
                    Reply::Hover(text)
                }
                None => Reply::Hover(None),
            },
            _ => Reply::Err("not a request an extension handles".into()),
        };
        if write_frame(&mut ctx.api.writer, &Frame::Res { id, reply }).is_err() {
            std::process::exit(0);
        }
    }
}

fn to_reply(r: Result<(), String>) -> Reply {
    r.map_or_else(Reply::Err, |_| Reply::Ok)
}

fn run_command(ctx: &mut Context, id: &str) -> Reply {
    match ctx.commands.remove(id) {
        Some(mut h) => {
            let r = h(&mut ctx.api);
            ctx.commands.insert(id.to_string(), h);
            to_reply(r)
        }
        None => Reply::Err(format!("unknown command `{id}`")),
    }
}

fn handshake(api: &mut Api) -> Result<(), String> {
    write_frame(&mut api.writer, &Frame::Hello { version: PROTOCOL_VERSION }).map_err(|e| e.to_string())?;
    match read_frame(&mut api.reader).map_err(|e| e.to_string())? {
        Frame::Welcome { version } if version == PROTOCOL_VERSION => Ok(()),
        Frame::Reject { reason } => Err(format!("IDE rejected this extension: {reason}")),
        _ => Err("bad handshake".into()),
    }
}
