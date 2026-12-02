//! Editor navigation commands: back/forward, line operations, expand/shrink
//! selection, reopen closed tab. One table drives both the command palette and
//! the keyboard shortcuts, so the two cannot drift apart.

use super::{Command, CommandRegistry};
use crate::app_state::{FocusedPanel, HadesNativeState};
use crate::state::LineOp;
use crate::ui::icons::IconName;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::Arc;

type Run = fn(&mut HadesNativeState);

#[derive(Clone, Copy)]
enum Action {
    Line(LineOp),
    Custom(Run),
}

impl Action {
    fn run(self, st: &mut HadesNativeState) {
        match self {
            Action::Line(op) => {
                st.line_op(op);
            }
            Action::Custom(f) => f(st),
        }
    }
}

struct Spec {
    id: &'static str,
    title: &'static str,
    category: &'static str,
    shortcut: Option<&'static str>,
    icon: IconName,
    action: Action,
}

fn specs() -> Vec<Spec> {
    let s = |id, title, shortcut, icon, action| Spec { id, title, category: "Edit", shortcut, icon, action };
    vec![
        Spec {
            id: "workbench.action.navigateBack",
            title: "Go: Back",
            category: "Go",
            shortcut: Some("Alt+Left"),
            icon: IconName::ChevronLeft,
            action: Action::Custom(|st| {
                if !st.nav_back() {
                    st.toast_manager.push_info("Nothing to go back to");
                }
            }),
        },
        Spec {
            id: "workbench.action.navigateForward",
            title: "Go: Forward",
            category: "Go",
            shortcut: Some("Alt+Right"),
            icon: IconName::ArrowRight,
            action: Action::Custom(|st| {
                if !st.nav_forward() {
                    st.toast_manager.push_info("Nothing to go forward to");
                }
            }),
        },
        s("editor.action.moveLinesUpAction", "Edit: Move Line Up", Some("Alt+Up"), IconName::ChevronUp, Action::Line(LineOp::MoveUp)),
        s("editor.action.moveLinesDownAction", "Edit: Move Line Down", Some("Alt+Down"), IconName::ChevronDown, Action::Line(LineOp::MoveDown)),
        s("editor.action.copyLinesUpAction", "Edit: Copy Line Up", Some("Shift+Alt+Up"), IconName::Copy, Action::Line(LineOp::CopyUp)),
        s("editor.action.copyLinesDownAction", "Edit: Copy Line Down", Some("Shift+Alt+Down"), IconName::Copy, Action::Line(LineOp::CopyDown)),
        s("editor.action.deleteLines", "Edit: Delete Line", Some("Ctrl+Shift+K"), IconName::Trash, Action::Line(LineOp::Delete)),
        s("editor.action.joinLines", "Edit: Join Lines", None, IconName::FileText, Action::Line(LineOp::Join)),
        s("editor.action.indentLines", "Edit: Indent Line", Some("Ctrl+]"), IconName::FileCode, Action::Line(LineOp::Indent)),
        s("editor.action.outdentLines", "Edit: Outdent Line", Some("Ctrl+["), IconName::FileCode, Action::Line(LineOp::Outdent)),
        s("editor.action.commentLine", "Edit: Toggle Line Comment", Some("Ctrl+/"), IconName::FileCode, Action::Line(LineOp::ToggleComment)),
        s("editor.action.smartSelect.expand", "Selection: Expand Selection", Some("Shift+Alt+Right"), IconName::FileCode, Action::Custom(|st| {
            st.expand_selection();
        })),
        s("editor.action.smartSelect.shrink", "Selection: Shrink Selection", Some("Shift+Alt+Left"), IconName::FileCode, Action::Custom(|st| {
            st.shrink_selection();
        })),
        s("workbench.action.reopenClosedEditor", "File: Reopen Closed Editor", Some("Ctrl+Shift+T"), IconName::RefreshCw, Action::Custom(|st| {
            if !st.reopen_closed_tab() {
                st.toast_manager.push_info("No closed editors to reopen");
            }
        })),
    ]
}

pub fn register(registry: &mut CommandRegistry) {
    let sort_commands = crate::editor::sort_lines::COMMANDS
        .iter()
        .map(|&(id, title, mode)| Spec {
            id,
            title,
            category: "Edit",
            shortcut: None,
            icon: IconName::ListChecks,
            action: Action::Line(LineOp::Sort(mode)),
        });
    for sp in specs().into_iter().chain(sort_commands) {
        let action = sp.action;
        registry.register(Command {
            id: sp.id,
            title: sp.title,
            category: sp.category,
            shortcut: sp.shortcut,
            icon: sp.icon,
            handler: Arc::new(move |view, _window, cx| {
                action.run(&mut view.state);
                cx.notify();
            }),
        });
    }
}

/// Does `shortcut` ("Shift+Alt+Up") match this key press? Ctrl and Cmd count
/// as the same modifier, like the rest of the app's key handling.
pub fn shortcut_matches(shortcut: &str, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
    let mut want = (false, false, false);
    let mut want_key = "";
    for part in shortcut.split('+') {
        match part {
            "Ctrl" => want.0 = true,
            "Shift" => want.1 = true,
            "Alt" => want.2 = true,
            k => want_key = k,
        }
    }
    want == (ctrl, shift, alt) && want_key.eq_ignore_ascii_case(key)
}

/// Run the editor navigation command bound to this key press, if any.
pub fn try_key(view: &mut HadesAppView, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<HadesAppView>) -> bool {
    let busy = view.state.layout.focused != FocusedPanel::Editor
        || view.quick_open.is_open
        || view.diff_viewer.is_open
        || view.state.find.open;
    if busy {
        return false;
    }
    let m = event.keystroke.modifiers;
    let key = event.keystroke.key.as_str();
    let hit = view.commands.all().iter().find(|c| {
        c.shortcut.is_some_and(|s| {
            specs_has(c.id) && shortcut_matches(s, key, m.control || m.platform, m.shift, m.alt)
        })
    });
    let Some(handler) = hit.map(|c| c.handler.clone()) else { return false };
    handler(view, window, cx);
    true
}

fn specs_has(id: &str) -> bool {
    static IDS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| specs().iter().map(|s| s.id).collect()).contains(&id)
}

impl HadesAppView {
    /// Push the active tab's text into the shared editor widget (after the
    /// buffer was replaced from disk).
    pub fn sync_editor_widget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(content) = self.state.active_tab().map(|t| t.content()) {
            self.editor.update(cx, |ed, cx| ed.set_value(content, window, cx));
        }
    }

    /// Show the active tab's unsaved text against what is now on disk.
    pub fn compare_with_disk(&mut self) {
        let Some(tab) = self.state.active_tab() else { return };
        let (path, mine) = (tab.path.clone(), tab.content());
        let Ok(disk) = std::fs::read_to_string(&path) else { return };
        self.diff_viewer.open_buffer_diff("On disk", &disk, "Your edits", &mine, &path);
    }
}
