//! Test extension process used by the integration tests (built by `cargo test`).

use extension_sdk::{extension, Context, Level};

#[extension]
fn activate(ctx: &mut Context) -> Result<(), String> {
    ctx.command("go", "Go", |api| api.notify(Level::Info, "hello"))?;
    ctx.command("write_ok", "Write", |api| api.write_file("out.txt", b"hi"))?;
    ctx.command("write_escape", "Escape", |api| api.write_file("../escape.txt", b"x"))?;
    ctx.command("http", "Http", |api| api.http_get("http://example.com/").map(|_| ()))?;
    ctx.command("crash", "Crash", |_| std::process::exit(1))?;
    ctx.command("hang", "Hang", |_| {
        std::thread::sleep(std::time::Duration::from_secs(60));
        Ok(())
    })?;
    ctx.status_item("st", "ready", None)
}
