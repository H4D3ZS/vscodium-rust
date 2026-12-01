//! `vscodium-rust-acp`: the IDE's built-in agent as an ACP server on stdio, for
//! ACP editors such as Zed. Register it as a custom agent server whose command
//! is this binary. See `domain::acp::builtin` for the environment variables
//! (`VSCODIUM_ACP_MODEL`, `VSCODIUM_ACP_URL`, ...); `VSCODIUM_ACP_BACKEND=echo`
//! selects a model-free test backend.
//!
//! The engine prints diagnostics with `println!`, which would corrupt the
//! JSON-RPC stream, so on unix fd 1 is pointed at stderr and ACP gets a private
//! duplicate of the original stdout.

#[cfg(feature = "tauri")]
fn main() {
    eprintln!("vscodium-rust-acp needs the headless engine: build with --no-default-features");
    std::process::exit(2);
}

#[cfg(not(feature = "tauri"))]
fn main() {
    use std::sync::Arc;
    use vscode_rust_app_lib::domain::acp::{builtin::BuiltinBackend, echo::EchoBackend, server, AgentBackend};

    let transport = transport();
    let backend: Arc<dyn AgentBackend> = match std::env::var("VSCODIUM_ACP_BACKEND").as_deref() {
        Ok("echo") => Arc::new(EchoBackend),
        _ => {
            let dir = dirs::config_dir().unwrap_or_else(|| ".".into()).join("vscodium-rust");
            Arc::new(BuiltinBackend::new(dir))
        }
    };
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    if let Err(e) = runtime.block_on(server::serve(backend, transport)) {
        eprintln!("vscodium-rust-acp: {e}");
        std::process::exit(1);
    }
}

#[cfg(all(not(feature = "tauri"), unix))]
fn transport() -> impl agent_client_protocol::ConnectTo<agent_client_protocol::Agent> {
    use std::os::fd::FromRawFd;
    use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};
    extern "C" {
        fn dup(fd: i32) -> i32;
        fn dup2(src: i32, dst: i32) -> i32;
    }
    // SAFETY: plain fd plumbing at startup, before any other thread exists.
    let acp_out = unsafe {
        let saved = dup(1);
        assert!(saved >= 0, "dup(stdout) failed");
        dup2(2, 1);
        std::fs::File::from_raw_fd(saved)
    };
    let out = tokio::fs::File::from_std(acp_out).compat_write();
    agent_client_protocol::ByteStreams::new(out, tokio::io::stdin().compat())
}

#[cfg(all(not(feature = "tauri"), not(unix)))]
fn transport() -> impl agent_client_protocol::ConnectTo<agent_client_protocol::Agent> {
    agent_client_protocol::Stdio::new()
}
