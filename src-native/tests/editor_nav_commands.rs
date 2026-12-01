//! The editor navigation operations are all reachable from the command palette.

use vscodium_rust::commands::editor_nav::shortcut_matches;
use vscodium_rust::commands::CommandRegistry;

#[test]
fn every_operation_is_a_palette_command_bound_to_its_chord() {
    let registry = CommandRegistry::new();
    let bound = [
        ("workbench.action.navigateBack", "Alt+Left"),
        ("workbench.action.navigateForward", "Alt+Right"),
        ("editor.action.moveLinesUpAction", "Alt+Up"),
        ("editor.action.moveLinesDownAction", "Alt+Down"),
        ("editor.action.copyLinesUpAction", "Shift+Alt+Up"),
        ("editor.action.copyLinesDownAction", "Shift+Alt+Down"),
        ("editor.action.deleteLines", "Ctrl+Shift+K"),
        ("editor.action.indentLines", "Ctrl+]"),
        ("editor.action.outdentLines", "Ctrl+["),
        ("editor.action.commentLine", "Ctrl+/"),
        ("editor.action.smartSelect.expand", "Shift+Alt+Right"),
        ("editor.action.smartSelect.shrink", "Shift+Alt+Left"),
        ("workbench.action.reopenClosedEditor", "Ctrl+Shift+T"),
    ];
    for (id, chord) in bound {
        let cmd = registry
            .find(id)
            .unwrap_or_else(|| panic!("{id} not registered"));
        assert_eq!(cmd.shortcut, Some(chord), "{id}");
    }
    assert!(registry
        .find("editor.action.joinLines")
        .is_some_and(|c| c.shortcut.is_none()));
    assert!(
        !registry.search("Reopen Closed").is_empty(),
        "findable in the palette"
    );
}

#[test]
fn none_of_the_new_chords_shadows_an_existing_command() {
    let registry = CommandRegistry::new();
    let mine = [
        "Alt+Left",
        "Alt+Right",
        "Alt+Up",
        "Alt+Down",
        "Shift+Alt+Up",
        "Shift+Alt+Down",
        "Ctrl+Shift+K",
        "Ctrl+]",
        "Ctrl+[",
        "Ctrl+/",
        "Shift+Alt+Right",
        "Shift+Alt+Left",
        "Ctrl+Shift+T",
    ];
    for chord in mine {
        let owners: Vec<&str> = registry
            .all()
            .iter()
            .filter(|c| c.shortcut == Some(chord))
            .map(|c| c.id)
            .collect();
        assert_eq!(owners.len(), 1, "{chord} is bound to {owners:?}");
    }
}

#[test]
fn a_chord_matches_only_its_exact_modifiers() {
    assert!(shortcut_matches("Alt+Up", "up", false, false, true));
    assert!(
        !shortcut_matches("Alt+Up", "up", false, true, true),
        "Shift+Alt+Up is copy, not move"
    );
    assert!(shortcut_matches("Shift+Alt+Up", "up", false, true, true));
    assert!(shortcut_matches("Ctrl+/", "/", true, false, false));
    assert!(!shortcut_matches("Ctrl+/", "/", false, false, false));
}
