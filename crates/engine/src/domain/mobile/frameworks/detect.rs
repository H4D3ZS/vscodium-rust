//! Cross-platform mobile **project detection** — pure, file-based, no tooling.
//!
//! Given a workspace root, decide which mobile framework it is so the rest of
//! the toolchain (build / run / hot-reload / cloud-build) can act on it. Flutter
//! and React Native are first-class; Kotlin Multiplatform, Xamarin/.NET MAUI and
//! Cordova are detected too. Detection reads project manifests only, so it is
//! fully testable without any SDK.

use std::path::Path;

/// A detected cross-platform mobile framework.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MobileFramework {
    Flutter,
    /// React Native. `expo` is true for the managed/Expo flavor (different CLI).
    ReactNative { expo: bool },
    KotlinMultiplatform,
    /// Xamarin or its successor, .NET MAUI.
    Xamarin,
    Cordova,
}

impl MobileFramework {
    /// Stable lowercase identifier for logs, UI, and config.
    pub fn id(&self) -> &'static str {
        match self {
            MobileFramework::Flutter => "flutter",
            MobileFramework::ReactNative { expo: true } => "expo",
            MobileFramework::ReactNative { expo: false } => "react-native",
            MobileFramework::KotlinMultiplatform => "kmp",
            MobileFramework::Xamarin => "xamarin",
            MobileFramework::Cordova => "cordova",
        }
    }

    /// Human-readable name for the UI.
    pub fn display_name(&self) -> &'static str {
        match self {
            MobileFramework::Flutter => "Flutter",
            MobileFramework::ReactNative { expo: true } => "React Native (Expo)",
            MobileFramework::ReactNative { expo: false } => "React Native",
            MobileFramework::KotlinMultiplatform => "Kotlin Multiplatform",
            MobileFramework::Xamarin => "Xamarin / .NET MAUI",
            MobileFramework::Cordova => "Cordova",
        }
    }

    /// Whether this framework is a current priority (Flutter + React Native).
    pub fn is_priority(&self) -> bool {
        matches!(
            self,
            MobileFramework::Flutter | MobileFramework::ReactNative { .. }
        )
    }
}

/// A detected project: its framework and the display name pulled from its
/// manifest, when available.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedProject {
    pub framework: MobileFramework,
    pub app_name: Option<String>,
}

fn read(root: &Path, rel: &str) -> Option<String> {
    std::fs::read_to_string(root.join(rel)).ok()
}

fn exists(root: &Path, rel: &str) -> bool {
    root.join(rel).exists()
}

/// Detect the mobile framework at `root`. Returns `None` if the directory is not
/// a recognized cross-platform mobile project.
///
/// Markers are checked most-specific first so that, e.g., a Cordova app (which
/// also has a `package.json`) is not mistaken for React Native.
pub fn detect(root: &Path) -> Option<DetectedProject> {
    // Flutter: a pubspec.yaml that references the Flutter SDK.
    if let Some(pubspec) = read(root, "pubspec.yaml") {
        if pubspec.contains("flutter") {
            return Some(DetectedProject {
                framework: MobileFramework::Flutter,
                app_name: yaml_scalar(&pubspec, "name"),
            });
        }
    }

    // Cordova: config.xml plus either a cordova dependency or a www/ dir.
    if exists(root, "config.xml")
        && (exists(root, "www")
            || read(root, "package.json")
                .map(|p| p.contains("cordova"))
                .unwrap_or(false))
    {
        return Some(DetectedProject {
            framework: MobileFramework::Cordova,
            app_name: read(root, "package.json").and_then(|p| json_string(&p, "name")),
        });
    }

    // React Native / Expo: package.json with a react-native dependency.
    if let Some(pkg) = read(root, "package.json") {
        let has_rn = pkg.contains("\"react-native\"");
        let has_expo = pkg.contains("\"expo\"")
            || exists(root, "app.json")
            || exists(root, "app.config.js")
            || exists(root, "app.config.ts");
        if has_rn || (has_expo && pkg.contains("react")) {
            return Some(DetectedProject {
                framework: MobileFramework::ReactNative { expo: has_expo && !has_rn_native(root) },
                app_name: json_string(&pkg, "name"),
            });
        }
    }

    // Kotlin Multiplatform: a Gradle build applying the multiplatform plugin.
    for gradle in ["build.gradle.kts", "settings.gradle.kts", "build.gradle"] {
        if let Some(contents) = read(root, gradle) {
            if contents.contains("multiplatform")
                || contents.contains("org.jetbrains.kotlin.multiplatform")
            {
                return Some(DetectedProject {
                    framework: MobileFramework::KotlinMultiplatform,
                    app_name: None,
                });
            }
        }
    }

    // Xamarin / .NET MAUI: a csproj opting into MAUI or referencing Xamarin.
    if let Some(csproj) = first_csproj(root) {
        if csproj.contains("UseMaui")
            || csproj.contains("Microsoft.Maui")
            || csproj.contains("Xamarin")
        {
            return Some(DetectedProject {
                framework: MobileFramework::Xamarin,
                app_name: None,
            });
        }
    }

    None
}

/// A React Native project with bare native folders (ios/ + android/) is treated
/// as bare RN even if Expo is present, since it uses the RN CLI build path.
fn has_rn_native(root: &Path) -> bool {
    exists(root, "ios") && exists(root, "android")
}

/// Pull a top-level scalar `key: value` from simple YAML (no full parser — this
/// only needs pubspec's flat top-level keys).
fn yaml_scalar(yaml: &str, key: &str) -> Option<String> {
    for line in yaml.lines() {
        let trimmed = line.trim_end();
        if let Some(rest) = trimmed.strip_prefix(&format!("{key}:")) {
            let v = rest.trim().trim_matches(['"', '\'']);
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// Pull a top-level string field from a JSON document.
fn json_string(json: &str, key: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()?
        .get(key)?
        .as_str()
        .map(|s| s.to_string())
}

/// Read the first `*.csproj` in `root` (project-level detection only).
fn first_csproj(root: &Path) -> Option<String> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("csproj") {
            if let Ok(contents) = std::fs::read_to_string(&path) {
                return Some(contents);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch() -> tempfile::TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    #[test]
    fn detects_flutter_from_pubspec() {
        let d = scratch();
        fs::write(
            d.path().join("pubspec.yaml"),
            "name: my_app\ndescription: demo\nenvironment:\n  sdk: '>=3.0.0'\ndependencies:\n  flutter:\n    sdk: flutter\n",
        )
        .unwrap();
        let p = detect(d.path()).expect("detected");
        assert_eq!(p.framework, MobileFramework::Flutter);
        assert_eq!(p.app_name.as_deref(), Some("my_app"));
        assert!(p.framework.is_priority());
    }

    #[test]
    fn detects_bare_react_native() {
        let d = scratch();
        fs::write(
            d.path().join("package.json"),
            r#"{"name":"RnApp","dependencies":{"react":"18.2.0","react-native":"0.74.0"}}"#,
        )
        .unwrap();
        fs::create_dir(d.path().join("ios")).unwrap();
        fs::create_dir(d.path().join("android")).unwrap();
        let p = detect(d.path()).expect("detected");
        assert_eq!(p.framework, MobileFramework::ReactNative { expo: false });
        assert_eq!(p.app_name.as_deref(), Some("RnApp"));
    }

    #[test]
    fn detects_expo_managed() {
        let d = scratch();
        fs::write(
            d.path().join("package.json"),
            r#"{"name":"ExpoApp","dependencies":{"react":"18.2.0","react-native":"0.74.0","expo":"51.0.0"}}"#,
        )
        .unwrap();
        fs::write(d.path().join("app.json"), r#"{"expo":{"name":"ExpoApp"}}"#).unwrap();
        // No bare ios/android dirs → managed Expo flavor.
        let p = detect(d.path()).expect("detected");
        assert_eq!(p.framework, MobileFramework::ReactNative { expo: true });
    }

    #[test]
    fn detects_kotlin_multiplatform() {
        let d = scratch();
        fs::write(
            d.path().join("build.gradle.kts"),
            "plugins {\n  kotlin(\"multiplatform\") version \"2.0.0\"\n}\n",
        )
        .unwrap();
        assert_eq!(
            detect(d.path()).unwrap().framework,
            MobileFramework::KotlinMultiplatform
        );
    }

    #[test]
    fn detects_cordova_over_react_native() {
        let d = scratch();
        fs::write(d.path().join("config.xml"), "<widget id=\"com.x.app\"/>").unwrap();
        fs::write(
            d.path().join("package.json"),
            r#"{"name":"CdvApp","dependencies":{"cordova-android":"12.0.0"},"cordova":{}}"#,
        )
        .unwrap();
        assert_eq!(detect(d.path()).unwrap().framework, MobileFramework::Cordova);
    }

    #[test]
    fn detects_maui_csproj() {
        let d = scratch();
        fs::write(
            d.path().join("App.csproj"),
            "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><UseMaui>true</UseMaui></PropertyGroup></Project>",
        )
        .unwrap();
        assert_eq!(detect(d.path()).unwrap().framework, MobileFramework::Xamarin);
    }

    #[test]
    fn returns_none_for_plain_directory() {
        let d = scratch();
        fs::write(d.path().join("README.md"), "# not a mobile app").unwrap();
        assert!(detect(d.path()).is_none());
    }
}
