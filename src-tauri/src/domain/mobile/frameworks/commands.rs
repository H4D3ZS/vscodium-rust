//! Per-framework build / run / dev-server **command model** — pure data.
//!
//! Maps `(framework, platform, profile)` to the CLI invocation the toolchain
//! should spawn. Returning plain [`CommandSpec`] data (not spawning here) keeps
//! this layer Tauri-independent and unit-testable; the gpui/process layer turns
//! a spec into a real child process (resolving `.cmd`/`.bat` shims on Windows).
//!
//! Flutter and React Native (incl. Expo) are first-class; Kotlin Multiplatform,
//! Xamarin/.NET MAUI and Cordova have working defaults.

use super::detect::MobileFramework;

/// The two mobile platforms these frameworks target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Ios,
    Android,
}

impl Platform {
    pub fn id(&self) -> &'static str {
        match self {
            Platform::Ios => "ios",
            Platform::Android => "android",
        }
    }
}

/// Build profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Debug,
    Release,
}

/// A spawnable command: the program and its argument vector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
}

impl CommandSpec {
    fn new(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.to_string(),
            args: args.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// `program arg1 arg2 …`, for logs and UI.
    pub fn display(&self) -> String {
        if self.args.is_empty() {
            self.program.clone()
        } else {
            format!("{} {}", self.program, self.args.join(" "))
        }
    }
}

/// The command that produces an installable artifact for `platform`/`profile`.
pub fn build_command(fw: MobileFramework, platform: Platform, profile: Profile) -> CommandSpec {
    use MobileFramework::*;
    use Platform::*;
    use Profile::*;

    match (fw, platform, profile) {
        // ── Flutter ──────────────────────────────────────────────────────────
        (Flutter, Ios, Release) => CommandSpec::new("flutter", &["build", "ipa", "--release"]),
        (Flutter, Ios, Debug) => {
            CommandSpec::new("flutter", &["build", "ios", "--debug", "--no-codesign"])
        }
        (Flutter, Android, Release) => {
            CommandSpec::new("flutter", &["build", "appbundle", "--release"])
        }
        (Flutter, Android, Debug) => CommandSpec::new("flutter", &["build", "apk", "--debug"]),

        // ── React Native / Expo ──────────────────────────────────────────────
        (ReactNative { expo: true }, Ios, prof) => {
            let mut c = CommandSpec::new("npx", &["expo", "run:ios"]);
            if prof == Release {
                c.args.push("--configuration".into());
                c.args.push("Release".into());
            }
            c
        }
        (ReactNative { expo: true }, Android, prof) => {
            let mut c = CommandSpec::new("npx", &["expo", "run:android"]);
            if prof == Release {
                c.args.push("--variant".into());
                c.args.push("release".into());
            }
            c
        }
        (ReactNative { expo: false }, Ios, prof) => {
            let mut c = CommandSpec::new("npx", &["react-native", "run-ios"]);
            if prof == Release {
                c.args.push("--mode".into());
                c.args.push("Release".into());
            }
            c
        }
        (ReactNative { expo: false }, Android, prof) => {
            let mut c = CommandSpec::new("npx", &["react-native", "run-android"]);
            if prof == Release {
                c.args.push("--mode".into());
                c.args.push("release".into());
            }
            c
        }

        // ── Kotlin Multiplatform (Gradle) ────────────────────────────────────
        (KotlinMultiplatform, Android, Release) => {
            CommandSpec::new("./gradlew", &["assembleRelease"])
        }
        (KotlinMultiplatform, Android, Debug) => CommandSpec::new("./gradlew", &["assembleDebug"]),
        (KotlinMultiplatform, Ios, _) => {
            // KMP iOS links a framework consumed by an Xcode project.
            CommandSpec::new("./gradlew", &["linkDebugFrameworkIosArm64"])
        }

        // ── Xamarin / .NET MAUI ──────────────────────────────────────────────
        (Xamarin, p, prof) => {
            let tfm = if p == Ios { "net8.0-ios" } else { "net8.0-android" };
            let config = if prof == Release { "Release" } else { "Debug" };
            CommandSpec::new("dotnet", &["build", "-f", tfm, "-c", config])
        }

        // ── Cordova ──────────────────────────────────────────────────────────
        (Cordova, p, prof) => {
            let mut c = CommandSpec::new("cordova", &["build", p.id()]);
            if prof == Release {
                c.args.push("--release".into());
            }
            c
        }
    }
}

/// The command that builds *and launches* on a connected device/simulator.
pub fn run_command(fw: MobileFramework, platform: Platform) -> CommandSpec {
    use MobileFramework::*;
    match fw {
        Flutter => CommandSpec::new("flutter", &["run"]),
        ReactNative { expo: true } => CommandSpec::new(
            "npx",
            &["expo", if platform == Platform::Ios { "run:ios" } else { "run:android" }],
        ),
        ReactNative { expo: false } => CommandSpec::new(
            "npx",
            &[
                "react-native",
                if platform == Platform::Ios { "run-ios" } else { "run-android" },
            ],
        ),
        // Non-RN/Flutter frameworks build then install via the platform tooling;
        // reuse the debug build command as the closest "run" step.
        _ => build_command(fw, platform, Profile::Debug),
    }
}

/// The JS dev server (Metro / Expo) for hot-reload frameworks, if any.
pub fn dev_server_command(fw: MobileFramework) -> Option<CommandSpec> {
    match fw {
        MobileFramework::ReactNative { expo: true } => {
            Some(CommandSpec::new("npx", &["expo", "start"]))
        }
        MobileFramework::ReactNative { expo: false } => {
            Some(CommandSpec::new("npx", &["react-native", "start"]))
        }
        // Flutter's hot reload is built into `flutter run`; the others have no
        // separate JS bundler.
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MobileFramework::*;

    #[test]
    fn flutter_build_specs() {
        assert_eq!(
            build_command(Flutter, Platform::Ios, Profile::Release).display(),
            "flutter build ipa --release"
        );
        assert_eq!(
            build_command(Flutter, Platform::Android, Profile::Debug).display(),
            "flutter build apk --debug"
        );
        assert_eq!(run_command(Flutter, Platform::Ios).display(), "flutter run");
        assert!(dev_server_command(Flutter).is_none());
    }

    #[test]
    fn bare_react_native_specs() {
        assert_eq!(
            build_command(ReactNative { expo: false }, Platform::Ios, Profile::Debug).display(),
            "npx react-native run-ios"
        );
        assert_eq!(
            build_command(ReactNative { expo: false }, Platform::Android, Profile::Release)
                .display(),
            "npx react-native run-android --mode release"
        );
        assert_eq!(
            dev_server_command(ReactNative { expo: false }).unwrap().display(),
            "npx react-native start"
        );
    }

    #[test]
    fn expo_specs() {
        assert_eq!(
            run_command(ReactNative { expo: true }, Platform::Android).display(),
            "npx expo run:android"
        );
        assert_eq!(
            dev_server_command(ReactNative { expo: true }).unwrap().display(),
            "npx expo start"
        );
    }

    #[test]
    fn other_frameworks_have_working_defaults() {
        assert_eq!(
            build_command(KotlinMultiplatform, Platform::Android, Profile::Release).display(),
            "./gradlew assembleRelease"
        );
        assert_eq!(
            build_command(Xamarin, Platform::Ios, Profile::Release).display(),
            "dotnet build -f net8.0-ios -c Release"
        );
        assert_eq!(
            build_command(Cordova, Platform::Android, Profile::Release).display(),
            "cordova build android --release"
        );
    }
}
