use extension_sdk::{extension, Context, Level};

#[extension]
fn activate(ctx: &mut Context) -> Result<(), String> {
    ctx.command("hello.say", "Hello: say hello", |api| api.notify(Level::Info, "Hello from a native extension"))?;
    ctx.status_item("hello.status", "Hello", Some("hello-extension-rs is running"))
}
