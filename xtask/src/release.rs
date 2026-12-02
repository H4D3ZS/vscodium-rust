//! `cargo xtask package [--skip-build] [--stage-only]` and `cargo xtask msi`.
//!
//! Build the release binary, stage `release-bundle/`, then package for the host
//! OS (macOS universal .dmg, Windows Inno Setup .exe, Linux .deb/.rpm/AppImage)
//! and write `dist/SHA256SUMS.txt`. `VERSION` (default 1.0.0) names the output.

use crate::{fail, on_path, output, repo_root, run, staging::copy_for_release};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const APP_NAME: &str = "VSCodium Rust";
const BIN: &str = "vscodium-rust";

fn version() -> String {
    std::env::var("VERSION").unwrap_or_else(|_| "1.0.0".into())
}

fn exe_ext() -> &'static str {
    if cfg!(windows) { ".exe" } else { "" }
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &to)?;
        } else {
            copy_for_release(&e.path(), &to)?;
        }
    }
    Ok(())
}

/// Copy `crates/engine/<dir>` (when present) into `dst/<dir>`.
fn copy_engine_dirs(root: &Path, dirs: &[&str], dst: &Path) -> Result<(), String> {
    for d in dirs {
        let src = root.join("crates/engine").join(d);
        if src.is_dir() {
            copy_tree(&src, &dst.join(d)).map_err(|e| format!("copy {}: {e}", src.display()))?;
        }
    }
    Ok(())
}

fn copy_font_licenses(root: &Path, destination: &Path) -> Result<(), String> {
    copy_tree(&root.join("src-native/assets/fonts/licenses"), destination)
        .map_err(|e| format!("copy font licenses to {}: {e}", destination.display()))
}

fn cargo_build(root: &Path, target: Option<&str>) -> Result<(), String> {
    let mut c = Command::new("cargo");
    c.args(["build", "--release", "--manifest-path"]).arg(root.join("src-native/Cargo.toml"));
    if let Some(t) = target {
        c.args(["--target", t]);
    }
    if cfg!(windows) {
        c.env("RUST_MIN_STACK", "67108864");
    }
    run(&mut c)
}

fn stage_bundle(root: &Path) -> Result<PathBuf, String> {
    let ext = exe_ext();
    let bin = Some(root.join("target/release").join(format!("{BIN}{ext}")))
        .filter(|p| p.is_file())
        .ok_or("release binary not found; run without --skip-build first")?;
    let bundle = root.join("release-bundle");
    fs::create_dir_all(&bundle).map_err(|e| e.to_string())?;
    // The IP panel is the same binary launched with --device-window.
    for name in [BIN, "vscodium-ip-panel"] {
        copy_for_release(&bin, &bundle.join(format!("{name}{ext}"))).map_err(|e| e.to_string())?;
    }
    for item in [format!("ios{ext}"), format!("frida{ext}"), "mcp_config.json".to_string()] {
        if root.join(&item).is_file() {
            copy_for_release(&root.join(&item), &bundle.join(&item)).map_err(|e| e.to_string())?;
        }
    }
    copy_engine_dirs(root, &["binaries", "bundles", "devimages"], &bundle)?;
    copy_font_licenses(root, &bundle.join("font-licenses"))?;
    println!("release bundle assembled -> {}", bundle.display());
    Ok(bin)
}

pub fn package(args: &[String]) {
    let (mut skip_build, mut stage_only) = (false, false);
    for a in args {
        match a.as_str() {
            "--skip-build" => skip_build = true,
            "--stage-only" => stage_only = true,
            o => fail(&format!("unknown argument `{o}`")),
        }
    }
    let root = repo_root();
    let r = (|| {
        // The macOS packager builds both architectures itself.
        if !skip_build && (stage_only || !cfg!(target_os = "macos")) {
            cargo_build(&root, None)?;
            crate::tools::stage_native_ls(&root)?;
        }
        if cfg!(target_os = "macos") && !stage_only {
            let dist = root.join("dist");
            fs::create_dir_all(&dist).map_err(|e| e.to_string())?;
            macos_dmg(&root, &dist)?;
            return checksums(&dist);
        }
        let bin = stage_bundle(&root)?;
        if stage_only {
            return Ok(());
        }
        let dist = root.join("dist");
        fs::create_dir_all(&dist).map_err(|e| e.to_string())?;
        if cfg!(windows) { windows_inno(&root, &dist)? } else { linux(&root, &dist, &bin)? }
        checksums(&dist)
    })();
    if let Err(e) = r {
        fail(&e);
    }
}

fn checksums(dist: &Path) -> Result<(), String> {
    let mut lines = Vec::new();
    let mut names: Vec<_> = fs::read_dir(dist).map_err(|e| e.to_string())?.flatten().collect();
    names.sort_by_key(|e| e.file_name());
    for e in names {
        let name = e.file_name().to_string_lossy().into_owned();
        if ["exe", "deb", "rpm", "AppImage", "dmg", "zip"].iter().any(|x| name.ends_with(&format!(".{x}"))) {
            let bytes = fs::read(e.path()).map_err(|e| e.to_string())?;
            lines.push(format!("{}  {name}", crate::hex(&Sha256::digest(bytes))));
        }
    }
    if lines.is_empty() {
        println!("no artifacts in {} for checksums", dist.display());
        return Ok(());
    }
    fs::write(dist.join("SHA256SUMS.txt"), lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    println!("SHA256SUMS.txt -> {}", dist.display());
    Ok(())
}

fn windows_inno(root: &Path, dist: &Path) -> Result<(), String> {
    let pf = |v: &str| std::env::var(v).unwrap_or_default();
    let iscc = [
        format!(r"{}\Inno Setup 6\ISCC.exe", pf("ProgramFiles(x86)")),
        format!(r"{}\Inno Setup 6\ISCC.exe", pf("ProgramFiles")),
        format!(r"{}\Programs\Inno Setup 6\ISCC.exe", pf("LOCALAPPDATA")),
    ]
    .into_iter()
    .find(|p| Path::new(p).is_file())
    .unwrap_or_else(|| "iscc".into());
    let v = version();
    let name = format!("VSCodium-Rust-Setup-v{v}-windows-x64");
    run(Command::new(iscc)
        .arg(format!("/DMyAppVersion={v}"))
        .arg(format!("/O{}", dist.display()))
        .arg(format!("/F{name}"))
        .arg(root.join("packaging/windows/installer.iss")))
    .map_err(|e| format!("Inno Setup failed (install from https://jrsoftware.org/isinfo.php): {e}"))
}

/// What the RPM source tarball needs to build the workspace offline of the git checkout.
const RPM_SOURCES: [&str; 10] =
    ["Cargo.toml", "Cargo.lock", ".cargo", "src-native", "crates", "xtask", "third_party", "packaging", "LICENSE", "README.md"];

/// `dpkg-buildpackage` only looks for `debian/` at the build root: stage
/// `packaging/debian` there for the build and remove it afterwards.
fn dpkg_build(root: &Path) -> Result<(), String> {
    let staged = root.join("debian");
    let _ = fs::remove_dir_all(&staged);
    run(Command::new("cp").arg("-R").arg(root.join("packaging/debian")).arg(&staged))?;
    let r = run(Command::new("dpkg-buildpackage").args(["-us", "-uc", "-b", "--no-check-builddeps"]).current_dir(root));
    let _ = fs::remove_dir_all(&staged);
    r
}

fn linux(root: &Path, dist: &Path, bin: &Path) -> Result<(), String> {
    let v = version();
    if on_path("dpkg-buildpackage") {
        dpkg_build(root)?;
        for e in fs::read_dir(root.parent().unwrap_or(root)).map_err(|e| e.to_string())?.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with("vscodium-rust_") && n.ends_with(".deb") {
                fs::rename(e.path(), dist.join(&n)).map_err(|e| e.to_string())?;
            }
        }
    } else {
        println!("dpkg-buildpackage not found, skipping .deb");
    }
    if on_path("rpmbuild") {
        let top = root.join("rpmbuild");
        for d in ["SOURCES", "SPECS", "BUILD", "RPMS", "SRPMS"] {
            fs::create_dir_all(top.join(d)).map_err(|e| e.to_string())?;
        }
        fs::copy(root.join("packaging/rpm/vscodium-rust.spec"), top.join("SPECS/vscodium-rust.spec")).map_err(|e| e.to_string())?;
        let base = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        run(Command::new("tar")
            .arg("czf")
            .arg(top.join(format!("SOURCES/vscodium-rust-{v}.tar.gz")))
            .arg("-C")
            .arg(root.parent().unwrap_or(root))
            .arg(format!("--transform=s/^{base}/vscodium-rust-{v}/"))
            .args(RPM_SOURCES.map(|d| format!("{base}/{d}"))))?;
        run(Command::new("rpmbuild")
            .arg("--define")
            .arg(format!("_topdir {}", top.display()))
            .arg("--define")
            .arg(format!("version {v}"))
            .arg("-bb")
            .arg(top.join("SPECS/vscodium-rust.spec")))?;
        collect(&top.join("RPMS"), "rpm", dist)?;
    } else {
        println!("rpmbuild not found, skipping .rpm");
    }
    appimage(root, dist, bin)
}

/// Move every `*.<ext>` under `dir` (recursively) into `dist`.
fn collect(dir: &Path, ext: &str, dist: &Path) -> Result<(), String> {
    for e in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, ext, dist)?;
        } else if p.extension().is_some_and(|x| x == ext) {
            fs::rename(&p, dist.join(e.file_name())).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn appimage(root: &Path, dist: &Path, bin: &Path) -> Result<(), String> {
    let local = root.join("tools/linuxdeploy-x86_64.AppImage");
    let Some(linuxdeploy) = local.is_file().then_some(local).or_else(|| on_path("linuxdeploy").then(|| "linuxdeploy".into())) else {
        println!("linuxdeploy not found, skipping AppImage (https://github.com/linuxdeploy/linuxdeploy/releases)");
        return Ok(());
    };
    let appdir = root.join("AppDir");
    let _ = fs::remove_dir_all(&appdir);
    let (apps, icons) = (appdir.join("usr/share/applications"), appdir.join("usr/share/icons/hicolor/512x512/apps"));
    for d in [appdir.join("usr/bin"), apps.clone(), icons.clone()] {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    fs::copy(bin, appdir.join("usr/bin/vscodium-rust")).map_err(|e| e.to_string())?;
    fs::copy(root.join("packaging/appimage/vscodium-rust.desktop"), apps.join("vscodium-rust.desktop")).map_err(|e| e.to_string())?;
    fs::copy(root.join("crates/engine/icons/icon.png"), icons.join("vscodium-rust.png")).map_err(|e| e.to_string())?;
    copy_engine_dirs(root, &["binaries"], &appdir.join("usr/bin"))?;
    copy_font_licenses(root, &appdir.join("usr/share/doc/vscodium-rust/font-licenses"))?;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        a => a,
    };
    run(Command::new(linuxdeploy)
        .env("OUTPUT", format!("VSCodium_Rust-{}-{arch}.AppImage", version()))
        .current_dir(root)
        .arg("--appdir")
        .arg(&appdir)
        .arg("--desktop-file")
        .arg(apps.join("vscodium-rust.desktop"))
        .arg("--icon-file")
        .arg(icons.join("vscodium-rust.png"))
        .args(["--output", "appimage"]))?;
    for e in fs::read_dir(root).map_err(|e| e.to_string())?.flatten() {
        if e.file_name().to_string_lossy().ends_with(".AppImage") {
            fs::rename(e.path(), dist.join(e.file_name())).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Universal (x86_64 + aarch64) `.app` bundle in a compressed `.dmg`.
fn macos_dmg(root: &Path, dist: &Path) -> Result<(), String> {
    let v = version();
    // Universal when both arch toolchains are installed; otherwise package the
    // installed arch alone (an Apple-Silicon-only machine ships an arm64 .dmg).
    let installed = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let mut targets: Vec<&str> = ["x86_64-apple-darwin", "aarch64-apple-darwin"]
        .into_iter()
        .filter(|t| installed.contains(*t))
        .collect();
    if targets.is_empty() {
        targets.push("aarch64-apple-darwin");
    }
    for t in &targets {
        cargo_build(root, Some(*t))?;
    }
    let universal = root.join("target/universal-release");
    fs::create_dir_all(&universal).map_err(|e| e.to_string())?;
    let mut lipo = Command::new("lipo");
    lipo.arg("-create");
    for t in &targets {
        lipo.arg(root.join(format!("target/{t}/release/{BIN}")));
    }
    run(lipo.arg("-output").arg(universal.join(BIN)))?;

    let app = root.join(format!("target/{APP_NAME}.app"));
    let _ = fs::remove_dir_all(&app);
    let (macos, res) = (app.join("Contents/MacOS"), app.join("Contents/Resources"));
    for d in [&macos, &res] {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    fs::copy(universal.join(BIN), macos.join(BIN)).map_err(|e| e.to_string())?;
    let plist = fs::read_to_string(root.join("packaging/macos/Info.plist")).map_err(|e| e.to_string())?;
    fs::write(app.join("Contents/Info.plist"), plist.replace("1.0.0", &v)).map_err(|e| e.to_string())?;
    app_icon(root, &res);
    copy_font_licenses(root, &res.join("font-licenses"))?;
    copy_engine_dirs(root, &["binaries"], &res)?;
    stage_universal_ls(root, &targets, &res.join("binaries/lsp"))?;
    if root.join("mcp_config.json").is_file() {
        fs::copy(root.join("mcp_config.json"), res.join("mcp_config.json")).map_err(|e| e.to_string())?;
    }

    let dmg = dist.join(format!("VSCodium-Rust-{v}-macos-universal.dmg"));
    let staging = root.join("target/dmg-staging");
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_file(&dmg);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    run(Command::new("cp").arg("-R").arg(&app).arg(&staging))?;
    run(Command::new("ln").args(["-s", "/Applications"]).arg(staging.join("Applications")))?;
    run(Command::new("hdiutil").args(["create", "-volname", APP_NAME, "-ov", "-format", "UDZO"]).arg("-srcfolder").arg(&staging).arg(&dmg))?;
    let _ = fs::remove_dir_all(&staging);
    println!("DMG -> {}", dmg.display());
    Ok(())
}

fn stage_universal_ls(
    root: &Path,
    targets: &[&str],
    dest: &Path,
) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    // Single arch: copy each language server straight across (no lipo needed).
    if targets.len() < 2 {
        for (name, path) in crate::tools::build_ls_artifacts(root, Some(targets[0]))? {
            fs::copy(&path, dest.join(&name)).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let intel = crate::tools::build_ls_artifacts(root, Some(targets[0]))?;
    let arm = crate::tools::build_ls_artifacts(root, Some(targets[1]))?;
    for ((name, intel), (_, arm)) in intel.into_iter().zip(arm) {
        run(Command::new("lipo")
            .arg("-create")
            .arg(&intel)
            .arg(&arm)
            .arg("-output")
            .arg(dest.join(name)))?;
    }
    Ok(())
}

/// Prefer a prebuilt `.icns`; otherwise build one from the PNG with sips/iconutil.
fn app_icon(root: &Path, res: &Path) {
    let icons = root.join("crates/engine/icons");
    if icons.join("icon.icns").is_file() {
        let _ = fs::copy(icons.join("icon.icns"), res.join("AppIcon.icns"));
        return;
    }
    let png = icons.join("icon.png");
    if !png.is_file() {
        return;
    }
    let set = res.join("AppIcon.iconset");
    let _ = fs::create_dir_all(&set);
    for size in [16, 32, 64, 128, 256, 512] {
        for (px, suffix) in [(size, ""), (size * 2, "@2x")] {
            let _ = Command::new("sips").args(["-z", &px.to_string(), &px.to_string()]).arg(&png).arg("--out").arg(set.join(format!("icon_{size}x{size}{suffix}.png"))).output();
        }
    }
    let _ = Command::new("iconutil").args(["-c", "icns"]).arg(&set).arg("-o").arg(res.join("AppIcon.icns")).output();
    let _ = fs::remove_dir_all(&set);
}

// ---------- MSI ----------

/// Files the static `installer.wxs` already installs from the bundle root.
const WXS_ROOT_FILES: &[&str] =
    &["vscodium-rust.exe", "vscodium-ip-panel.exe", "browser-agent.exe", "rg.exe", "frida.exe", "ios.exe", "mcp_config.json"];

fn wix_id(prefix: &str, rel: &str) -> String {
    let h = Sha256::digest(rel.to_lowercase().as_bytes());
    format!("{prefix}_{}", &crate::hex(&h)[..32])
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn sorted_entries(dir: &Path) -> Vec<fs::DirEntry> {
    let mut v: Vec<_> = fs::read_dir(dir).map(|r| r.flatten().collect()).unwrap_or_default();
    v.sort_by_key(|e| e.file_name());
    v
}

fn wix_dirs(dir: &Path, base: &Path, indent: usize, out: &mut String) {
    for e in sorted_entries(dir).into_iter().filter(|e| e.path().is_dir()) {
        let rel = e.path().strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
        let (id, name) = (wix_id("d", &rel), xml_escape(&e.file_name().to_string_lossy()));
        let pad = " ".repeat(indent);
        if sorted_entries(&e.path()).iter().any(|c| c.path().is_dir()) {
            out.push_str(&format!("{pad}<Directory Id=\"{id}\" Name=\"{name}\">\n"));
            wix_dirs(&e.path(), base, indent + 2, out);
            out.push_str(&format!("{pad}</Directory>\n"));
        } else {
            out.push_str(&format!("{pad}<Directory Id=\"{id}\" Name=\"{name}\" />\n"));
        }
    }
}

fn wix_components(dir: &Path, base: &Path, out: &mut String, count: &mut usize) {
    for e in sorted_entries(dir) {
        let p = e.path();
        if p.is_dir() {
            wix_components(&p, base, out, count);
            continue;
        }
        let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
        let in_root = dir == base;
        if in_root && WXS_ROOT_FILES.contains(&e.file_name().to_string_lossy().as_ref()) {
            continue;
        }
        let dir_id = if in_root { "INSTALLFOLDER".to_string() } else { wix_id("d", &rel[..rel.rfind('/').unwrap()]) };
        out.push_str(&format!(
            "      <Component Id=\"{}\" Directory=\"{dir_id}\" Guid=\"*\">\n        <File Id=\"{}\" Source=\"{}\" KeyPath=\"yes\" />\n      </Component>\n",
            wix_id("c", &rel),
            wix_id("f", &rel),
            xml_escape(&p.to_string_lossy())
        ));
        *count += 1;
    }
}

/// WiX fragment that installs everything staged in `release-bundle/`.
fn wix_manifest(base: &Path) -> (String, usize) {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Wix xmlns=\"http://wixtoolset.org/schemas/v4/wxs\">\n  <Fragment>\n    <DirectoryRef Id=\"INSTALLFOLDER\">\n");
    wix_dirs(base, base, 6, &mut s);
    s.push_str("    </DirectoryRef>\n    <ComponentGroup Id=\"BundleComponents\">\n");
    let mut count = 0;
    wix_components(base, base, &mut s, &mut count);
    s.push_str("    </ComponentGroup>\n  </Fragment>\n</Wix>\n");
    (s, count)
}

/// `cargo xtask msi`: generate `bundle_components.wxs` from `release-bundle/`
/// (stage it with `cargo xtask package --stage-only`) and run `wix build`.
pub fn msi() {
    let root = repo_root();
    let base = root.join("release-bundle");
    if !base.is_dir() {
        fail("release-bundle/ missing; run `cargo xtask package --stage-only` first");
    }
    if output(Command::new("wix").arg("--version")).is_none() {
        println!("installing WiX (dotnet tool)");
        if let Err(e) = run(Command::new("dotnet").args(["tool", "install", "--global", "wix"])) {
            fail(&e);
        }
    }
    let ui = "WixToolset.UI.wixext/4.0.5";
    let _ = Command::new("wix").args(["extension", "add", ui]).output();
    let license = root.join("LICENSE.rtf");
    if !license.is_file() {
        // WixUI_InstallDir requires a license file.
        let _ = fs::write(&license, "{\\rtf1\\ansi{\\fonttbl\\f0\\fswiss Helvetica;}\\f0\\pard VSCodium Rust is provided under the MIT License.\\par}");
    }
    let (xml, n) = wix_manifest(&base);
    let wxs = root.join("bundle_components.wxs");
    if let Err(e) = fs::write(&wxs, xml) {
        fail(&e.to_string());
    }
    println!("generated bundle_components.wxs with {n} components");
    let out = format!("VSCodium-Rust-v{}-x64.msi", version());
    let r = run(Command::new("wix")
        .current_dir(&root)
        .args(["build", "packaging/windows/installer.wxs", "bundle_components.wxs", "-ext", ui, "-arch", "x64", "-o", &out]));
    if let Err(e) = r {
        fail(&e);
    }
    println!("MSI -> {}", root.join(out).display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_skips_static_root_files_and_nests_dirs() {
        let d = std::env::temp_dir().join(format!("xtask-wix-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("a/b")).unwrap();
        for f in ["vscodium-rust.exe", "extra.dll", "a/x.txt", "a/b/y.txt"] {
            fs::write(d.join(f), "x").unwrap();
        }
        let (xml, n) = wix_manifest(&d);
        assert_eq!(n, 3);
        assert!(xml.contains("Directory=\"INSTALLFOLDER\"") && !xml.contains("vscodium-rust.exe"));
        assert!(xml.contains(&format!("Directory=\"{}\"", wix_id("d", "a/b"))));
        let _ = fs::remove_dir_all(&d);
    }
}
