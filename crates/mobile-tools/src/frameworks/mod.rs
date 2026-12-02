//! Cross-platform mobile frameworks — detection, the build/run command model,
//! and the process-exec layer that runs them.
//!
//! The focus is cross-platform mobile development: Flutter and React Native are
//! first-class priorities, with Kotlin Multiplatform, Xamarin/.NET MAUI and
//! Cordova supported. The lower layers are pure (read manifests, return command
//! data) and Tauri-independent; [`runner`] turns a [`CommandSpec`] into a real
//! streaming build/run. The gpui mobile panel drives the thin wrappers below.

mod commands;
mod detect;
mod runner;

pub use commands::{
    build_command, dev_server_command, run_command, CommandSpec, Platform, Profile,
};
pub use detect::{detect, DetectedProject, MobileFramework};
pub use runner::{resolve_program, run_streaming, DevServer};

use anyhow::{anyhow, Context, Result};
use std::path::Path;

/// Detect the project at `root` or return a clear error.
fn require_project(root: &Path) -> Result<DetectedProject> {
    detect(root).ok_or_else(|| {
        anyhow!(
            "{} is not a recognized Flutter / React Native / KMP / Xamarin / Cordova project",
            root.display()
        )
    })
}

/// Build the detected project for `platform`/`profile`, streaming each output
/// line to `on_line(text, is_stderr)`. Blocking — run on a background thread.
pub fn build(
    root: &Path,
    platform: Platform,
    profile: Profile,
    on_line: impl FnMut(&str, bool),
) -> Result<std::process::ExitStatus> {
    let project = require_project(root)?;
    let spec = build_command(project.framework, platform, profile);
    run_streaming(&spec, root, on_line)
        .with_context(|| format!("Could not run {} in {}", spec.program, root.display()))
}

/// Build and launch the detected project on a connected device/simulator,
/// streaming output. Blocking — run on a background thread.
pub fn run(
    root: &Path,
    platform: Platform,
    on_line: impl FnMut(&str, bool),
) -> Result<std::process::ExitStatus> {
    let project = require_project(root)?;
    let spec = run_command(project.framework, platform);
    run_streaming(&spec, root, on_line)
        .with_context(|| format!("Could not run {} in {}", spec.program, root.display()))
}

/// Start the JS dev server (Metro/Expo) for a hot-reload project, if the
/// detected framework has one. Returns `Ok(None)` for Flutter (hot reload is in
/// `flutter run`) and the non-JS frameworks.
pub fn start_dev_server(root: &Path) -> Result<Option<DevServer>> {
    let project = require_project(root)?;
    match dev_server_command(project.framework) {
        Some(spec) => Ok(Some(DevServer::start(&spec, root)?)),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_clearly_on_a_non_mobile_directory() {
        let d = tempfile::tempdir().unwrap();
        let err = build(d.path(), Platform::Ios, Profile::Debug, |_, _| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("not a recognized"));
    }

    #[test]
    fn flutter_has_no_dev_server() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join("pubspec.yaml"),
            "name: a\ndependencies:\n  flutter:\n",
        )
        .unwrap();
        assert!(start_dev_server(d.path()).unwrap().is_none());
    }
}
