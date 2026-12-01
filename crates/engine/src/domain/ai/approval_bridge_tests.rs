use super::*;
use crate::domain::exfil::approval::{ApprovalHook, ApprovalKind};
use crate::domain::exfil::safe_fetch::{fetch, FetchPolicy, Resolver, SystemResolver};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::AtomicUsize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Default)]
struct Rec {
    events: Mutex<Vec<(String, Value)>>,
    detached: bool,
}
impl UiChannel for Rec {
    fn attached(&self) -> bool {
        !self.detached
    }
    fn emit(&self, event: &str, payload: Value) {
        self.events
            .lock()
            .unwrap()
            .push((event.to_string(), payload));
    }
}

/// A hook plus a "user" task that answers every prompt with `answer`.
fn hook(ui: Arc<Rec>, auto: bool, answer: bool) -> UiApprovalHook {
    let senders: Senders = Default::default();
    let s = senders.clone();
    tokio::spawn(async move {
        loop {
            let pending: Vec<_> = s.lock().unwrap().drain().collect();
            for (_, tx) in pending {
                let _ = tx.send(answer);
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    });
    UiApprovalHook::new(ui, senders, Arc::new(AtomicBool::new(auto)))
}

fn prompts(ui: &Rec) -> Vec<Value> {
    ui.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(e, _)| e == "tool_permission_request")
        .map(|(_, p)| p.clone())
        .collect()
}

/// Every name looks public; the connect itself is redirected to the test server.
struct PublicResolver;
#[async_trait::async_trait]
impl Resolver for PublicResolver {
    async fn resolve(&self, _: &str, _: u16) -> std::io::Result<Vec<IpAddr>> {
        Ok(vec!["93.184.216.34".parse().unwrap()])
    }
}

async fn server() -> (SocketAddr, Arc<AtomicUsize>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            h.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut b = [0u8; 2048];
                let _ = s.read(&mut b).await;
                let _ = s
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
                    )
                    .await;
            });
        }
    });
    (addr, hits)
}

fn policy(a: SocketAddr) -> FetchPolicy {
    FetchPolicy {
        connect_override: Some(a),
        timeout: std::time::Duration::from_secs(5),
        ..Default::default()
    }
}

#[tokio::test]
async fn web_fetch_asks_through_the_prompt_and_follows_the_answer() {
    let (addr, hits) = server().await;
    let ui = Arc::new(Rec::default());
    let yes = hook(ui.clone(), false, true);
    let page = fetch(
        "http://approve-me.test/",
        &policy(addr),
        &PublicResolver,
        Some(&yes),
    )
    .await
    .unwrap();
    assert_eq!(page.body, "hello");
    let p = prompts(&ui);
    assert_eq!(p.len(), 1);
    assert_eq!(
        (p[0]["tool"].as_str(), p[0]["force_prompt"].as_bool()),
        (Some("web_fetch"), Some(false))
    );

    let ui = Arc::new(Rec::default());
    let no = hook(ui.clone(), false, false);
    let before = hits.load(Ordering::SeqCst);
    let err = fetch(
        "http://deny-me.test/",
        &policy(addr),
        &PublicResolver,
        Some(&no),
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("approval required"), "{err}");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        before,
        "a denied host must not be contacted"
    );
}

#[tokio::test]
async fn auto_mode_allows_ordinary_hosts_silently_but_ssrf_block_stays() {
    let (addr, hits) = server().await;
    let ui = Arc::new(Rec::default());
    let auto = hook(ui.clone(), true, false);
    let page = fetch(
        "http://ordinary-host.test/",
        &policy(addr),
        &PublicResolver,
        Some(&auto),
    )
    .await
    .unwrap();
    assert_eq!(page.body, "hello");
    assert!(
        prompts(&ui).is_empty(),
        "auto mode must not prompt for an ordinary host"
    );

    let before = hits.load(Ordering::SeqCst);
    let url = format!("http://127.0.0.1:{}/", addr.port());
    let err = fetch(&url, &FetchPolicy::default(), &SystemResolver, Some(&auto))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("blocked"), "{err}");
    assert_eq!(hits.load(Ordering::SeqCst), before);
    assert!(prompts(&ui).is_empty());
}

#[tokio::test]
async fn secret_and_skill_approvals_always_ask_even_in_auto_mode() {
    let ui = Arc::new(Rec::default());
    let auto = hook(ui.clone(), true, true);
    assert!(
        auto.approve(ApprovalKind::SecretPath, "/p/.env", "read")
            .await
    );
    assert!(
        auto.approve(ApprovalKind::WorkspaceSkill, "abc", "skill")
            .await
    );
    let p = prompts(&ui);
    assert_eq!(p.len(), 2);
    assert!(p.iter().all(|x| x["force_prompt"] == true), "{p:?}");
    let ui = Arc::new(Rec::default());
    let deny = hook(ui, true, false);
    assert!(
        !deny
            .approve(ApprovalKind::SecretPath, "/p/.env", "read")
            .await
    );
}

#[tokio::test]
async fn without_a_ui_everything_fails_closed_and_nothing_is_emitted() {
    let ui = Arc::new(Rec {
        detached: true,
        ..Default::default()
    });
    let h = hook(ui.clone(), false, true);
    assert!(!h.available());
    for k in [
        ApprovalKind::WebHost,
        ApprovalKind::SecretPath,
        ApprovalKind::WorkspaceSkill,
    ] {
        assert!(!h.approve(k, "x", "d").await);
    }
    assert!(ui.events.lock().unwrap().is_empty());
}
