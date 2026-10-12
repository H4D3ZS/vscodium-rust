fn main() {
    // `winresource` is a Windows-only build-dependency, so its use has to be
    // compiled out, not merely skipped at runtime — a `CARGO_CFG_TARGET_OS`
    // check still leaves the call in the build script, which then fails to
    // compile on any other host.
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("app_icon.ico");
        if let Err(e) = res.compile() {
            eprintln!("cargo:warning=Failed to compile Windows resource icon: {}", e);
        }
    }
}
