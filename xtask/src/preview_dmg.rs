//! Package the standalone Apple Silicon workbench preview.

use serde_json::Value;
use sha2::{Digest as _, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BINARY: &str = "vscodium-workbench-preview";
const APP: &str = "VSCodium Rust Workbench Preview";
const DISK_IMAGE: &str = "VSCodium-Rust-Workbench-Preview-macos-arm64.dmg";

pub fn package(args: &[String]) {
    if !args.is_empty() || !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        crate::fail("Run cargo xtask preview-dmg on an Apple Silicon Mac.");
    }
    if let Err(error) = build_image(&crate::repo_root()) {
        crate::fail(&error);
    }
}

fn build_image(root: &Path) -> Result<(), String> {
    let binary = build_binary(root)?;
    let dist = root.join("dist");
    fs::create_dir_all(&dist).map_err(|error| error.to_string())?;
    let scratch = tempfile::tempdir_in(&dist).map_err(|error| error.to_string())?;
    let staging = scratch.path().join("contents");
    let app = staging.join(format!("{APP}.app"));
    // Keep the app payload explicit. Only the preview executable, icon, and its plist belong here.
    fs::create_dir_all(app.join("Contents/MacOS")).map_err(|error| error.to_string())?;
    fs::create_dir_all(app.join("Contents/Resources")).map_err(|error| error.to_string())?;
    fs::copy(binary, app.join("Contents/MacOS").join(BINARY)).map_err(|error| error.to_string())?;
    fs::copy(
        root.join("packaging/macos/WorkbenchPreview.plist"),
        app.join("Contents/Info.plist"),
    )
    .map_err(|error| error.to_string())?;
    fs::copy(
        root.join("crates/engine/icons/icon.icns"),
        app.join("Contents/Resources/AppIcon.icns"),
    )
    .map_err(|error| error.to_string())?;
    crate::run(
        Command::new("plutil")
            .arg("-lint")
            .arg(app.join("Contents/Info.plist")),
    )?;
    crate::run(
        Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app),
    )?;
    crate::run(
        Command::new("codesign")
            .args(["--verify", "--strict"])
            .arg(&app),
    )?;
    crate::run(
        Command::new("ln")
            .args(["-s", "/Applications"])
            .arg(staging.join("Applications")),
    )?;

    let staged_image = scratch.path().join(DISK_IMAGE);
    crate::run(
        Command::new("hdiutil")
            .args(["create", "-volname", APP, "-format", "UDZO", "-srcfolder"])
            .arg(&staging)
            .arg(&staged_image),
    )?;
    crate::run(Command::new("hdiutil").arg("verify").arg(&staged_image))?;
    let release = dist.join(DISK_IMAGE);
    fs::rename(&staged_image, &release).map_err(|error| error.to_string())?;
    let checksum = crate::hex(&Sha256::digest(
        fs::read(&release).map_err(|error| error.to_string())?,
    ));
    fs::write(
        dist.join(format!("{DISK_IMAGE}.sha256")),
        format!("{checksum}  {DISK_IMAGE}\n"),
    )
    .map_err(|error| error.to_string())?;
    println!("{}", release.display());
    Ok(())
}

fn build_binary(root: &Path) -> Result<PathBuf, String> {
    let result = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--release",
            "-p",
            BINARY,
            "--bin",
            BINARY,
            "--message-format=json-render-diagnostics",
        ])
        .current_dir(root)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| error.to_string())?;
    let messages = String::from_utf8_lossy(&result.stdout);
    if !result.status.success() {
        for line in messages
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        {
            if let Some(diagnostic) = line["message"]["rendered"].as_str() {
                eprint!("{diagnostic}");
            }
        }
        return Err("The workbench preview build failed.".into());
    }
    messages
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|line| {
            (line["reason"] == "compiler-artifact" && line["target"]["name"] == BINARY)
                .then(|| line["executable"].as_str().map(PathBuf::from))
                .flatten()
        })
        .ok_or_else(|| "Cargo did not report a preview executable.".into())
}
