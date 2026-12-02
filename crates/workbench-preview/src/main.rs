mod local;
mod shell;
mod view;

use anyhow::Result;
use gpui_kit::component::{
    button::Button,
    input::{Editor, EditorState, Input, InputEvent, InputState},
    Disableable, Root, Sizable, Theme, ThemeMode,
};
use gpui_kit::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

const FILE_LIMIT: u64 = 2 * 1024 * 1024;

struct Workbench {
    document: Entity<EditorState>,
    file: Option<PathBuf>,
    saved: String,
    file_busy: bool,
    status: String,
    command: Entity<InputState>,
    shell: Option<shell::Shell>,
    shell_text: String,
    shell_revision: u64,
    endpoint: Entity<InputState>,
    model: Entity<InputState>,
    question: Entity<InputState>,
    turns: Vec<local::Turn>,
    transcript: String,
    waiting: bool,
}

impl Workbench {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let document = cx.new(|cx| EditorState::new(window, cx).language("rust"));
        let command = input(window, cx, "Shell command", "");
        let endpoint = input(window, cx, "Local server URL", "http://127.0.0.1:13305");
        let model = input(window, cx, "Model ID (optional)", "");
        let question = input(window, cx, "Ask about your code", "");
        cx.subscribe_in(&command, window, |view, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                view.run_command(window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&question, window, |view, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                view.send(false, window, cx);
            }
        })
        .detach();
        cx.spawn_in(window, async move |view, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            if view
                .update_in(cx, |view, _, cx| {
                    if let Some(text) = view
                        .shell
                        .as_ref()
                        .and_then(|shell| shell.snapshot(&mut view.shell_revision))
                    {
                        view.shell_text = text;
                        cx.notify();
                    }
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
        Self {
            document,
            file: None,
            saved: String::new(),
            file_busy: false,
            status: String::new(),
            command,
            shell: None,
            shell_text: String::new(),
            shell_revision: 0,
            endpoint,
            model,
            question,
            turns: vec![],
            transcript: String::new(),
            waiting: false,
        }
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_busy {
            return;
        }
        let dirty = self.document.read(cx).value().as_ref() != self.saved;
        self.file_busy = true;
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let confirmed = !dirty
                || rfd::AsyncMessageDialog::new()
                    .set_title("Open another file?")
                    .set_description("Discard the unsaved edits in this document?")
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    .await
                    == rfd::MessageDialogResult::Yes;
            let result = if confirmed {
                match rfd::AsyncFileDialog::new().pick_file().await {
                    Some(handle) => {
                        let path = handle.path().to_path_buf();
                        Some(
                            cx.background_executor()
                                .spawn(async move {
                                    core_kit::capped_io::read_text_capped(&path, FILE_LIMIT)
                                        .map(|text| (path, text))
                                })
                                .await,
                        )
                    }
                    None => None,
                }
            } else {
                None
            };
            let _ = view.update_in(cx, |view, window, cx| {
                view.file_busy = false;
                match result {
                    Some(Ok((path, text))) => {
                        let language = editor::languages::language_for_path(&path);
                        view.document = cx.new(|cx| {
                            let mut document = EditorState::new(window, cx).language(language);
                            document.set_value(&text, window, cx);
                            document
                        });
                        view.saved = text;
                        view.file = Some(path);
                        view.status.clear();
                    }
                    Some(Err(error)) => view.status = error.to_string(),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_busy {
            return;
        }
        let text = self.document.read(cx).value().to_string();
        let path = self.file.clone();
        self.file_busy = true;
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let path = match path {
                Some(path) => Some(path),
                None => rfd::AsyncFileDialog::new()
                    .save_file()
                    .await
                    .map(|file| file.path().to_path_buf()),
            };
            let result = match path {
                Some(path) => Some(
                    cx.background_executor()
                        .spawn(async move { write_document(&path, &text).map(|()| (path, text)) })
                        .await,
                ),
                None => None,
            };
            let _ = view.update_in(cx, |view, _, cx| {
                view.file_busy = false;
                match result {
                    Some(Ok((path, text))) => {
                        view.file = Some(path);
                        view.saved = text;
                        view.status = "Saved".into();
                    }
                    Some(Err(error)) => view.status = error.to_string(),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_shell(&mut self, cx: &mut Context<Self>) {
        let cwd = self
            .file
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"));
        match shell::Shell::start(&cwd, 80) {
            Ok(shell) => {
                self.shell = Some(shell);
                self.shell_revision = 0;
                self.shell_text.clear();
                self.status.clear();
            }
            Err(error) => self.status = error.to_string(),
        }
        cx.notify();
    }

    fn run_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = &self.shell else { return };
        let mut bytes = self.command.read(cx).value().as_bytes().to_vec();
        if bytes.len() > 16_384 {
            self.status = "Shell input exceeds 16 KiB.".into();
        } else {
            bytes.push(b'\n');
            match shell.write(bytes) {
                Ok(()) => self
                    .command
                    .update(cx, |input, cx| input.set_value("", window, cx)),
                Err(error) => self.status = error.to_string(),
            }
        }
        cx.notify();
    }

    fn send(&mut self, review: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting {
            return;
        }
        let value = self.question.read(cx).value();
        let question = value.trim();
        if (!review && question.is_empty()) || question.len() > 8_192 {
            return;
        }
        let source = if review {
            let excerpt = self
                .file
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("Open a source file to review it."))
                .and_then(|file| local::excerpt(file, self.document.read(cx).value().as_ref()));
            match excerpt {
                Ok(evidence) => Some(evidence),
                Err(error) => {
                    self.status = error.to_string();
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let request = local::Request {
            endpoint: self.endpoint.read(cx).value().to_string(),
            model: self.model.read(cx).value().to_string(),
            question: if question.is_empty() {
                "Review the open file for source findings and remediation.".into()
            } else {
                question.into()
            },
            history: if review { vec![] } else { self.turns.clone() },
            source,
        };
        self.waiting = true;
        self.status = "Waiting for the local model…".into();
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { local::reply(request) })
                .await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.waiting = false;
                match result {
                    Ok(turn) => {
                        if review {
                            view.transcript = turn.answer;
                        } else {
                            view.turns.push(turn);
                            if view.turns.len() > 4 {
                                view.turns.remove(0);
                            }
                            view.transcript = view
                                .turns
                                .iter()
                                .map(|turn| {
                                    format!(
                                        "You\n{}\n\nLocal model\n{}",
                                        turn.question, turn.answer
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join("\n\n");
                        }
                        view.question
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        view.status.clear();
                    }
                    Err(error) => view.status = error.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn input(
    window: &mut Window,
    cx: &mut Context<Workbench>,
    hint: &str,
    value: &str,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).placeholder(hint.to_owned());
        state.set_value(value, window, cx);
        state
    })
}

fn write_document(path: &Path, text: &str) -> Result<()> {
    let target = if path.exists() {
        path.canonicalize()?
    } else {
        path.to_path_buf()
    };
    let directory = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Choose a file location"))?;
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    if let Ok(existing) = target.metadata() {
        temp.as_file().set_permissions(existing.permissions())?;
    }
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(target)?;
    Ok(())
}

fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        println!(
            "VSCodium Rust Workbench Preview {}",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }
    gpui_kit::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            let window_bounds = WindowBounds::centered(size(px(1120.), px(760.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(window_bounds),
                    window_min_size: Some(size(px(720.), px(560.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("VSCodium Rust Workbench Preview".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(|cx| Workbench::new(window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                },
            )
            .expect("open the Workbench Preview window");
        });
}
