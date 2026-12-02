//! Panel actions. Network work runs on the background executor; the rest is quick file I/O.

use super::{panel, refresh_rows};
use crate::HadesAppView;
use ::engine::domain::shell::editor_engine::lsp::ext_servers;
use gpui_kit::gpui::*;
use openvsx::api::Client;
use openvsx::http::Reqwest;
use openvsx::install::{install, InstallOpts};
use openvsx::store::Store;

fn client() -> Result<Client<Reqwest>, String> {
    Reqwest::new().map(Client::new).map_err(|e| e.to_string())
}

pub fn search(window: &mut Window, cx: &mut Context<HadesAppView>, query: String) {
    let generation = {
        let mut state = panel();
        state.search_generation = state.search_generation.wrapping_add(1);
        state.searched_query = Some(query.clone());
        state.searching = true;
        state.search_message.clear();
        state.results.clear();
        state.search_generation
    };
    cx.notify();
    cx.spawn_in(window, async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move { client()?.search(&query, 12).map_err(|e| e.to_string()) })
            .await;
        let _ = this.update_in(cx, |_this, _w, cx| {
            let mut p = panel();
            if p.search_generation != generation {
                return;
            }
            p.searching = false;
            match res {
                Ok(r) => {
                    if r.extensions.is_empty() {
                        p.search_message = "No matching extensions".into();
                    }
                    p.results = r.extensions;
                }
                Err(e) => p.search_message = format!("Search failed: {e}"),
            }
            drop(p);
            cx.notify();
        });
    })
    .detach();
}

/// Download + verify + extract. Runs nothing: the server stays unapproved until the user says so.
pub fn install_ext(window: &mut Window, cx: &mut Context<HadesAppView>, id: String) {
    panel().busy = format!("Installing {id}...");
    cx.notify();
    cx.spawn_in(window, async move |this, cx| {
        let target = id.clone();
        let res = cx
            .background_executor()
            .spawn(async move {
                install(
                    &client()?,
                    &ext_servers::cache_dir(),
                    &target,
                    &InstallOpts::default(),
                )
                .map_err(|e| e.to_string())
            })
            .await;
        let _ = this.update_in(cx, |this, _w, cx| {
            panel().busy.clear();
            match res {
                Ok(e) => {
                    panel().message = format!("Installed {} {} ({}).", e.id, e.version, e.platform);
                    this.state.refresh_extension_contributions();
                    restart_servers(this);
                    this.state
                        .toast_manager
                        .push_success(&format!("Installed {id} from Open VSX"));
                }
                Err(e) => panel().message = format!("Install of {id} failed: {e}"),
            }
            refresh_rows();
            cx.notify();
        });
    })
    .detach();
}

fn with_store(
    cx: &mut Context<HadesAppView>,
    this: &mut HadesAppView,
    f: impl FnOnce(&mut Store, &std::path::Path) -> openvsx::Result<()>,
) {
    let cache = ext_servers::cache_dir();
    let mut store = Store::load(&cache);
    match f(&mut store, &cache).and_then(|_| store.save(&cache)) {
        Ok(()) => {
            panel().message.clear();
            this.state.refresh_extension_contributions();
            restart_servers(this);
        }
        Err(e) => panel().message = e.to_string(),
    }
    refresh_rows();
    cx.notify();
}

/// The user's confirmation of `command` (shown with publisher + version in the row).
pub fn approve(this: &mut HadesAppView, cx: &mut Context<HadesAppView>, id: &str, command: &str) {
    with_store(cx, this, |s, _| s.approve(id, command));
}

pub fn set_enabled(this: &mut HadesAppView, cx: &mut Context<HadesAppView>, id: &str, on: bool) {
    with_store(cx, this, |s, _| s.set_enabled(id, on));
}

pub fn uninstall(this: &mut HadesAppView, cx: &mut Context<HadesAppView>, id: &str) {
    with_store(cx, this, |s, root| s.uninstall(root, id));
}

/// Rebuild the LSP manager so the new approved/enabled set applies (old servers are dropped).
fn restart_servers(this: &mut HadesAppView) {
    if let Ok(mut m) = this.state.lang.lsp.lock() {
        let root = m.workspace_root.clone();
        *m = crate::editor::engine::lsp::LspManager::new(root);
    }
    this.state.sync_lsp_for_active_tab();
}
