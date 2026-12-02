//! Opt-in integration with the public registry and a disposable extension cache.

use openvsx::api::Client;
use openvsx::http::Reqwest;
use openvsx::install::{install, InstallOpts};
use openvsx::store::Store;
use openvsx::themes::installed_themes;

#[test]
#[ignore = "downloads a public color theme from Open VSX"]
fn search_install_load_and_remove_theme() {
    let cache = tempfile::tempdir().unwrap();
    let client = Client::new(Reqwest::new().unwrap());
    let results = client.search("catppuccin", 15).unwrap();
    let entry = results
        .extensions
        .iter()
        .find(|entry| entry.id().eq_ignore_ascii_case("catppuccin.catppuccin-vsc"))
        .expect("Catppuccin in Open VSX search results");
    assert!(entry.download_count > 0);

    let id = entry.id();
    let opts = InstallOpts {
        version: Some(entry.version.clone()),
        max_bytes: 2 * 1024 * 1024,
        ..Default::default()
    };
    let installed = install(&client, cache.path(), &id, &opts).unwrap();
    assert_eq!(installed.sha256.len(), 64);
    assert!(installed.approved.is_none());
    let themes = installed_themes(cache.path());
    let mocha = themes
        .iter()
        .find(|theme| theme.label.contains("Mocha"))
        .expect("Mocha theme contribution");
    let colors = mocha.load().unwrap();
    assert!(colors.workbench.contains_key("editor.background"));
    assert!(!colors.syntax.is_empty());
    println!(
        "Installed and loaded {} from {} {}",
        mocha.label, id, installed.version
    );

    Store::load(cache.path())
        .uninstall(cache.path(), &id)
        .unwrap();
    assert!(installed_themes(cache.path()).is_empty());
    assert!(!Store::ext_dir(cache.path(), &installed).exists());
}
