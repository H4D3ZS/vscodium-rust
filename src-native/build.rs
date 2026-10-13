fn main() {
    // `winresource` is a Windows-only build-dependency, so its use has to be
    // compiled out, not merely skipped at runtime M-bM-^@M-^T a `CARGO_CFG_TARGET_OS`
    // check still leaves the call in the build script, which then fails to
    // compile on any other host.
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        // The IDE's UI-tree construction (notably the Devices/Mobile panel) is
        // deep enough to exhaust Rust's default 2 MB main-thread stack, which
        // surfaces as a `thread 'main' has overflowed its stack` crash on
        // Windows. Bump the main thread's initial stack to 16 MB via the PE
        // THREADMODEL resource. (GPUI also caps its own worker stacks at 2 MB,
        // so the main thread is the one that needs headroom here.)
        res.append_rc_content(
            "1 THREADMODEL\n{\n    16777216  // StackSize (bytes): 16 MB\n    0        // StackCommitSize (bytes)\n}",
        );
        res.set_icon("app_icon.ico");
        if let Err(e) = res.compile() {
            eprintln!("cargo:warning=Failed to compile Windows resource icon: {}", e);
        }
    }
}
