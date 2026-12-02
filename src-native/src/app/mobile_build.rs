use crate::{state::MobileBuildState, HadesAppView};
use ::engine::domain::mobile::frameworks::{self, Platform, Profile};
use gpui_kit::{Context, Window};
use std::{path::PathBuf, time::Duration};
use tokio::sync::mpsc;

const PENDING_OUTPUT_LINES: usize = 256;
const OUTPUT_BATCH_LINES: usize = 256;
const OUTPUT_UPDATE_INTERVAL: Duration = Duration::from_millis(32);

enum BuildEvent {
    Output(String, bool),
    Finished(String),
}

impl HadesAppView {
    pub(super) fn mobile_workspace_root(&mut self, cx: &mut Context<Self>) -> Option<PathBuf> {
        let workspace = &self.state.workspace;
        let error = if !workspace.is_open {
            "Open a mobile project folder first"
        } else if !workspace.trusted {
            "Trust this workspace before launching a mobile job"
        } else {
            return Some(workspace.root.clone());
        };
        self.state.toast_manager.push_error(error);
        cx.notify();
        None
    }

    /// Build or run the detected project, streaming logs from a worker thread.
    pub fn start_mobile_build(
        &mut self,
        run_on_device: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.devices.mobile_build.is_building {
            return;
        }
        let Some(root) = self.mobile_workspace_root(cx) else {
            return;
        };
        let build = &mut self.state.devices.mobile_build;
        if build.detected.is_none() {
            self.state.toast_manager.push_error(
                "No Flutter / React Native / KMP / Xamarin / Cordova project detected here",
            );
            cx.notify();
            return;
        }
        let platform = if build.target_ios {
            Platform::Ios
        } else {
            Platform::Android
        };
        let profile = if build.release {
            Profile::Release
        } else {
            Profile::Debug
        };
        let (tx, mut rx) = mpsc::channel(PENDING_OUTPUT_LINES);
        let worker = std::thread::Builder::new()
            .name("mobile-build".into())
            .spawn(move || {
                let output = |line: &str, is_stderr| {
                    let _ = tx.blocking_send(BuildEvent::Output(line.to_owned(), is_stderr));
                };
                let result = if run_on_device {
                    frameworks::run(&root, platform, output)
                } else {
                    frameworks::build(&root, platform, profile, output)
                };
                let status = match result {
                    Ok(status) if status.success() => "✓ Finished successfully".into(),
                    Ok(status) => format!("✗ Mobile command failed ({status})"),
                    Err(error) => format!("✗ {error:#}"),
                };
                let _ = tx.blocking_send(BuildEvent::Finished(status));
            });

        build.output.clear();
        if let Err(error) = worker {
            build.last_status = Some(format!("✗ Could not start the mobile worker ({error})"));
            cx.notify();
            return;
        }
        build.is_building = true;
        build.last_status = None;
        cx.notify();

        cx.spawn_in(window, async move |view, cx| {
            let mut batch = Vec::with_capacity(OUTPUT_BATCH_LINES);
            loop {
                rx.recv_many(&mut batch, OUTPUT_BATCH_LINES).await;
                let finished = view.update_in(cx, |app, _, cx| {
                    let finished =
                        apply_build_batch(&mut app.state.devices.mobile_build, &mut batch);
                    cx.notify();
                    finished
                });
                if !matches!(finished, Ok(false)) {
                    break;
                }
                cx.background_executor().timer(OUTPUT_UPDATE_INTERVAL).await;
            }
        })
        .detach();
    }
}

// An empty batch means the worker closed its channel without a final status.
fn apply_build_batch(build: &mut MobileBuildState, batch: &mut Vec<BuildEvent>) -> bool {
    let mut status = batch
        .is_empty()
        .then(|| "✗ Mobile build worker stopped unexpectedly".into());
    build.extend_output(batch.drain(..).filter_map(|event| match event {
        BuildEvent::Output(line, is_stderr) => Some((line, is_stderr)),
        BuildEvent::Finished(message) => {
            status = Some(message);
            None
        }
    }));
    if let Some(status) = status {
        build.is_building = false;
        build.last_status = Some(status);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{apply_build_batch, BuildEvent, MobileBuildState};

    #[test]
    fn build_batch_keeps_recent_logs_and_finish_status() {
        let mut build = MobileBuildState {
            is_building: true,
            ..Default::default()
        };
        let mut batch = (0..1100)
            .map(|index| BuildEvent::Output(index.to_string(), index == 1099))
            .collect::<Vec<_>>();
        batch.push(BuildEvent::Finished("✗ Mobile command failed".into()));

        assert!(apply_build_batch(&mut build, &mut batch));
        assert!(batch.is_empty());
        assert_eq!(build.output.len(), 1000);
        assert_eq!(build.output[0].0, "100");
        assert_eq!(build.output[999], ("1099".into(), true));
        assert!(!build.is_building);
        assert_eq!(
            build.last_status.as_deref(),
            Some("✗ Mobile command failed")
        );
    }

    #[test]
    fn worker_disconnect_releases_build_after_delivering_queued_logs() {
        let mut build = MobileBuildState {
            is_building: true,
            ..Default::default()
        };
        let mut batch = vec![BuildEvent::Output("last available line".into(), true)];

        assert!(!apply_build_batch(&mut build, &mut batch));
        assert!(build.is_building);
        assert!(apply_build_batch(&mut build, &mut batch));
        assert!(!build.is_building);
        assert_eq!(
            build.last_status.as_deref(),
            Some("✗ Mobile build worker stopped unexpectedly")
        );
        assert_eq!(build.output, [("last available line".into(), true)]);
    }
}
