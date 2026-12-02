//! Detect Cargo tooling from project manifests without invoking Cargo on workspace open.

use std::path::Path;
use toml::Value;

/// A project task loaded from configuration or discovered from a manifest.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VsCodeTask {
    pub label: String,
    #[serde(rename = "type", default)]
    pub task_type: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(rename = "isDefault", default)]
    pub is_default: bool,
}

const MAX_MANIFEST_BYTES: u64 = 512 * 1024;

pub(crate) fn discovered_tasks(root: &Path) -> Vec<VsCodeTask> {
    if root.as_os_str().is_empty() {
        return Vec::new();
    }
    let manifest = read_manifest(&root.join("Cargo.toml"));
    if is_vscodium(root) {
        return vscodium_tasks();
    }
    let Some(manifest) = manifest else {
        return Vec::new();
    };
    let mut tasks = vec![
        task("Cargo: Check", "cargo", &["check"], "build", true),
        task("Cargo: Test", "cargo", &["test"], "test", false),
        task(
            "Cargo: Clippy",
            "cargo",
            &["clippy", "--all-targets"],
            "test",
            false,
        ),
        task(
            "Cargo: Format Check",
            "cargo",
            &["fmt", "--all", "--", "--check"],
            "test",
            false,
        ),
        task("Cargo: Build", "cargo", &["build"], "build", false),
        task(
            "Cargo: Preview Workspace Clean",
            "cargo",
            &["clean", "--workspace", "--dry-run"],
            "build",
            false,
        ),
    ];
    let workspace = manifest
        .get("workspace")
        .and_then(|m| m.get("dependencies"));
    if manifest.get("package").is_some() && uses_laravel(&manifest, workspace) {
        tasks.extend([
            task("Laravel: Dev", "laravel", &["dev"], "run", false),
            task(
                "Laravel: List Routes",
                "cargo",
                &["run", "--", "route:list"],
                "run",
                false,
            ),
        ]);
        if let Some(package) = read_package_json(&root.join("package.json")) {
            for (script, label) in [
                ("types:check", "Laravel: Check Frontend Types"),
                ("check", "Laravel: Check Frontend"),
            ] {
                if package
                    .get("scripts")
                    .and_then(|scripts| scripts.get(script))
                    .and_then(serde_json::Value::as_str)
                    .is_some()
                {
                    tasks.push(task(label, "npm", &["run", script], "test", false));
                }
            }
        }
    }
    tasks
}

pub(crate) fn is_vscodium(root: &Path) -> bool {
    if root.as_os_str().is_empty() {
        return false;
    }
    read_manifest(&root.join("src-native/Cargo.toml"))
        .and_then(|manifest| {
            Some(manifest.get("package")?.get("name")?.as_str()? == "vscodium-rust")
        })
        .unwrap_or(false)
}

fn vscodium_tasks() -> Vec<VsCodeTask> {
    [
        ("cargo check (vscodium-rust)", "check", "build"),
        ("cargo test (vscodium-rust)", "test", "test"),
        ("cargo build --release", "build", "build"),
    ]
    .into_iter()
    .map(|(label, command, group)| {
        let mut args = vec![command, "--bin", "vscodium-rust"];
        if command == "build" {
            args.push("--release");
        }
        let mut task = task(label, "cargo", &args, group, command == "check");
        task.cwd = Some("${workspaceFolder}/src-native".into());
        task
    })
    .collect()
}

fn task(label: &str, program: &str, args: &[&str], group: &str, is_default: bool) -> VsCodeTask {
    VsCodeTask {
        label: label.into(),
        task_type: Some("process".into()),
        command: Some(program.into()),
        args: args.iter().map(|arg| (*arg).into()).collect(),
        cwd: Some("${workspaceFolder}".into()),
        group: (group != "run").then(|| group.into()),
        is_default,
    }
}

fn read_manifest(path: &Path) -> Option<Value> {
    let text = core_kit::read_text_capped(path, MAX_MANIFEST_BYTES).ok()?;
    toml::from_str(&text).ok()
}

fn read_package_json(path: &Path) -> Option<serde_json::Value> {
    let text = core_kit::read_text_capped(path, MAX_MANIFEST_BYTES).ok()?;
    serde_json::from_str(&text).ok()
}

fn uses_laravel(manifest: &Value, inherited: Option<&Value>) -> bool {
    let Some(deps) = manifest.get("dependencies").and_then(Value::as_table) else {
        return false;
    };
    deps.iter().any(|(name, spec)| {
        let spec = if spec.get("workspace").and_then(Value::as_bool) == Some(true) {
            let Some(shared) = inherited.and_then(|deps| deps.get(name)) else {
                return false;
            };
            shared
        } else {
            spec
        };
        spec.get("package").and_then(Value::as_str).unwrap_or(name) == "laravel-rust"
    })
}

pub(crate) fn has_laravel_npm_dev(project: &Path) -> bool {
    read_package_json(&project.join("package.json"))
        .and_then(|manifest| manifest.get("scripts").cloned())
        .is_some_and(|scripts| {
            ["dev", "dev:server", "dev:queue", "dev:vite"]
                .iter()
                .all(|name| {
                    scripts
                        .get(*name)
                        .and_then(serde_json::Value::as_str)
                        .is_some()
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_framework_dependency_in_registry_and_starter_layouts() {
        for dependencies in [
            "[dependencies]\nlaravel-rust = \"0.1\"",
            "[dependencies]\nlaravel-rust = { path = \"../rust-framework\" }",
            "[dependencies]\nframework = { package = \"laravel-rust\", version = \"0.1\" }",
        ] {
            assert!(uses_laravel(&toml::from_str(dependencies).unwrap(), None));
        }
        assert!(!uses_laravel(
            &toml::from_str("[dependencies]\nlaravel-rust-package = \"0.1\"").unwrap(),
            None
        ));
        assert!(!uses_laravel(
            &toml::from_str("[package]\nname = \"laravel\"").unwrap(),
            None
        ));
    }

    #[test]
    fn cargo_tasks_preserve_arguments_and_use_the_workspace_directory() {
        let task = task(
            "Cargo: Test",
            "cargo",
            &["test", "--", "one name"],
            "test",
            false,
        );
        assert_eq!(task.task_type.as_deref(), Some("process"));
        assert_eq!(task.args, ["test", "--", "one name"]);
        assert_eq!(task.cwd.as_deref(), Some("${workspaceFolder}"));
    }
    #[test]
    fn ordinary_and_laravel_projects_offer_different_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("Cargo.toml");
        let package = "[package]\nname = \"starter\"\nversion = \"0.1.0\"";
        std::fs::write(&manifest, package).unwrap();
        let ordinary = discovered_tasks(dir.path());
        assert_eq!(ordinary[0].args, ["check"]);
        assert!(ordinary
            .iter()
            .all(|task| task.command.as_deref() == Some("cargo")));
        std::fs::write(
            &manifest,
            format!("{package}\n[dependencies]\nlaravel-rust = \"0.1\""),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("package.json"),
            r#"{"scripts":{"dev":"runner","dev:server":"server","dev:queue":"queue","dev:vite":"vite","check":"check"}}"#,
        ).unwrap();
        let laravel = discovered_tasks(dir.path());
        assert!(laravel
            .iter()
            .any(|task| task.label == "Laravel: Dev" && task.args == ["dev"]));
        assert!(laravel
            .iter()
            .any(|task| task.label == "Laravel: List Routes"
                && task.args == ["run", "--", "route:list"]));
        assert!(laravel
            .iter()
            .any(|task| task.label == "Laravel: Check Frontend"));
        assert!(!laravel
            .iter()
            .any(|task| task.label == "Laravel: Check Frontend Types"));
        assert!(has_laravel_npm_dev(dir.path()));
    }
}
