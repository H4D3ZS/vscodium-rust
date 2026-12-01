//! Resumable, checksum-verified downloads.
//!
//! Bytes land in `<name>.part`; a partial file is resumed with an HTTP `Range`
//! request, and only a file whose sha256 matches is renamed into place, so the
//! final name always means "complete and verified".

use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// Anything downloadable: a catalog model, a llama.cpp release asset, a test URL.
pub trait ModelSource: Send + Sync {
    fn url(&self) -> String;
    fn file_name(&self) -> String;
    fn sha256(&self) -> Option<String>;
    /// Expected size, when known up front.
    fn size(&self) -> Option<u64>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Downloading,
    Verifying,
}

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub phase: Phase,
    pub downloaded: u64,
    /// 0 when the server did not say.
    pub total: u64,
}

#[derive(Debug)]
pub enum DownloadError {
    Cancelled,
    Http(String),
    Checksum { expected: String, actual: String },
    Io(String),
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => write!(f, "download cancelled"),
            Self::Http(e) => write!(f, "download failed: {e}"),
            Self::Checksum { expected, actual } => {
                write!(f, "checksum mismatch (expected {expected}, got {actual})")
            }
            Self::Io(e) => write!(f, "disk error: {e}"),
        }
    }
}

impl std::error::Error for DownloadError {}

impl From<std::io::Error> for DownloadError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

pub type ProgressFn<'a> = &'a (dyn Fn(Progress) + Send + Sync);

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

/// Total size from `Content-Range: bytes 10-99/100` (or `bytes */100`).
fn total_from_content_range(v: &str) -> Option<u64> {
    v.rsplit('/').next()?.trim().parse().ok()
}

enum Start {
    /// Append to the existing `.part` from this offset.
    Resume(u64),
    /// Server restarted us from zero (or there was nothing to resume).
    Fresh,
    /// The `.part` is already the whole file.
    Complete(u64),
}

async fn open_request(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
) -> Result<(reqwest::Response, Start), DownloadError> {
    let have = tokio::fs::metadata(part).await.map(|m| m.len()).unwrap_or(0);
    let mut req = client.get(url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let resp = req.send().await.map_err(|e| DownloadError::Http(e.to_string()))?;
    let status = resp.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        let total = resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(total_from_content_range);
        if total == Some(have) {
            return Ok((resp, Start::Complete(have)));
        }
        let _ = tokio::fs::remove_file(part).await;
        return Box::pin(open_request(client, url, part)).await;
    }
    if !status.is_success() {
        return Err(DownloadError::Http(format!("HTTP {status} for {url}")));
    }
    let start = if status == reqwest::StatusCode::PARTIAL_CONTENT { Start::Resume(have) } else { Start::Fresh };
    Ok((resp, start))
}

/// Download `src` into `dir`, returning the verified file's path.
///
/// Cancelling (setting `cancel`) stops at the next chunk and keeps the `.part`
/// file, so the next call resumes where this one stopped.
pub async fn download(
    src: &dyn ModelSource,
    dir: &Path,
    on_progress: ProgressFn<'_>,
    cancel: &AtomicBool,
) -> Result<PathBuf, DownloadError> {
    tokio::fs::create_dir_all(dir).await?;
    let dest = dir.join(src.file_name());
    if let (Ok(m), Some(size)) = (tokio::fs::metadata(&dest).await, src.size()) {
        if m.len() == size {
            return Ok(dest);
        }
    }
    let part = dir.join(format!("{}.part", src.file_name()));
    let client = reqwest::Client::builder()
        .user_agent("vscodium-rust-local-ai")
        .connect_timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| DownloadError::Http(e.to_string()))?;
    let (resp, start) = open_request(&client, &src.url(), &part).await?;

    let (mut done, total) = match start {
        Start::Complete(n) => (n, n),
        Start::Resume(n) => (n, n + resp.content_length().unwrap_or(0)),
        Start::Fresh => (0, resp.content_length().unwrap_or(0)),
    };
    if !matches!(start, Start::Complete(_)) {
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(matches!(start, Start::Resume(_)))
            .truncate(matches!(start, Start::Fresh))
            .open(&part)
            .await?;
        let mut stream = resp.bytes_stream();
        let mut last = Instant::now();
        let mut last_done = done;
        while let Some(chunk) = stream.next().await {
            if cancel.load(Ordering::Relaxed) {
                file.flush().await?;
                return Err(DownloadError::Cancelled);
            }
            let chunk = chunk.map_err(|e| DownloadError::Http(e.to_string()))?;
            file.write_all(&chunk).await?;
            done += chunk.len() as u64;
            if last.elapsed() >= Duration::from_millis(100) || done - last_done >= 64 * 1024 {
                last = Instant::now();
                last_done = done;
                on_progress(Progress { phase: Phase::Downloading, downloaded: done, total });
            }
        }
        file.flush().await?;
    }
    on_progress(Progress { phase: Phase::Downloading, downloaded: done, total: done.max(total) });
    verify_and_finish(src, &part, &dest, on_progress, done).await
}

async fn verify_and_finish(
    src: &dyn ModelSource,
    part: &Path,
    dest: &Path,
    on_progress: ProgressFn<'_>,
    size: u64,
) -> Result<PathBuf, DownloadError> {
    if let Some(expected) = src.sha256() {
        on_progress(Progress { phase: Phase::Verifying, downloaded: size, total: size });
        let p = part.to_path_buf();
        let actual = tokio::task::spawn_blocking(move || sha256_file(&p))
            .await
            .map_err(|e| DownloadError::Io(e.to_string()))??;
        if !actual.eq_ignore_ascii_case(&expected) {
            let _ = tokio::fs::remove_file(part).await;
            return Err(DownloadError::Checksum { expected, actual });
        }
    }
    tokio::fs::rename(part, dest).await?;
    Ok(dest.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        extract::State,
        http::{header, HeaderMap, StatusCode},
        response::Response,
        routing::get,
        Router,
    };
    use std::sync::{Arc, Mutex};

    struct Server {
        data: Vec<u8>,
        honour_range: bool,
        ranges: Mutex<Vec<Option<String>>>,
    }

    async fn serve_file(State(s): State<Arc<Server>>, h: HeaderMap) -> Response {
        let range = h.get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_string);
        s.ranges.lock().unwrap().push(range.clone());
        let n = s.data.len();
        let from = range
            .as_deref()
            .filter(|_| s.honour_range)
            .and_then(|r| r.strip_prefix("bytes=")?.strip_suffix('-')?.parse::<usize>().ok());
        let (status, body, extra) = match from {
            Some(f) if f >= n => {
                let r = Response::builder().status(StatusCode::RANGE_NOT_SATISFIABLE);
                return r.header(header::CONTENT_RANGE, format!("bytes */{n}")).body(Body::empty()).unwrap();
            }
            Some(f) => (StatusCode::PARTIAL_CONTENT, s.data[f..].to_vec(), Some(format!("bytes {f}-{}/{n}", n - 1))),
            None => (StatusCode::OK, s.data.clone(), None),
        };
        let len = body.len();
        let chunks: Vec<Result<Vec<u8>, std::io::Error>> = body.chunks(8192).map(|c| Ok(c.to_vec())).collect();
        let mut r = Response::builder().status(status).header(header::CONTENT_LENGTH, len);
        if let Some(cr) = extra {
            r = r.header(header::CONTENT_RANGE, cr);
        }
        r.body(Body::from_stream(futures_util::stream::iter(chunks).then(|c| async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            c
        }))).unwrap()
    }

    struct Src {
        url: String,
        sha: Option<String>,
        size: u64,
    }

    impl ModelSource for Src {
        fn url(&self) -> String {
            self.url.clone()
        }
        fn file_name(&self) -> String {
            "model.gguf".into()
        }
        fn sha256(&self) -> Option<String> {
            self.sha.clone()
        }
        fn size(&self) -> Option<u64> {
            Some(self.size)
        }
    }

    async fn start(honour_range: bool) -> (Arc<Server>, Src) {
        let data: Vec<u8> = (0..600_000u32).map(|i| (i % 251) as u8).collect();
        let sha = format!("{:x}", Sha256::digest(&data));
        let state = Arc::new(Server { data: data.clone(), honour_range, ranges: Mutex::new(vec![]) });
        let app = Router::new().route("/m.gguf", get(serve_file)).with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let src = Src { url: format!("http://127.0.0.1:{port}/m.gguf"), sha: Some(sha), size: data.len() as u64 };
        (state, src)
    }

    #[tokio::test]
    async fn resumes_after_cancel_and_verifies() {
        let (server, src) = start(true).await;
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let stop_at = 100_000;
        let first = download(&src, dir.path(), &|p| {
            if p.downloaded >= stop_at {
                cancel.store(true, Ordering::Relaxed);
            }
        }, &cancel)
        .await;
        assert!(matches!(first, Err(DownloadError::Cancelled)), "{first:?}");
        let part = dir.path().join("model.gguf.part");
        let kept = std::fs::metadata(&part).unwrap().len();
        assert!(kept > 0 && kept < 600_000, "kept {kept}");

        cancel.store(false, Ordering::Relaxed);
        let path = download(&src, dir.path(), &|_| {}, &cancel).await.unwrap();
        assert_eq!(sha256_file(&path).unwrap(), src.sha.clone().unwrap());
        assert!(!part.exists());
        let ranges = server.ranges.lock().unwrap().clone();
        assert_eq!(ranges[0], None);
        assert_eq!(ranges[1], Some(format!("bytes={kept}-")));
    }

    #[tokio::test]
    async fn server_without_range_support_restarts_cleanly() {
        let (_server, src) = start(false).await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("model.gguf.part"), vec![9u8; 5000]).unwrap();
        let path = download(&src, dir.path(), &|_| {}, &AtomicBool::new(false)).await.unwrap();
        assert_eq!(sha256_file(&path).unwrap(), src.sha.clone().unwrap());
    }

    #[tokio::test]
    async fn bad_checksum_is_rejected_and_part_removed() {
        let (_s, mut src) = start(true).await;
        src.sha = Some("0".repeat(64));
        let dir = tempfile::tempdir().unwrap();
        let r = download(&src, dir.path(), &|_| {}, &AtomicBool::new(false)).await;
        assert!(matches!(r, Err(DownloadError::Checksum { .. })), "{r:?}");
        assert!(!dir.path().join("model.gguf").exists());
        assert!(!dir.path().join("model.gguf.part").exists());
    }

    #[tokio::test]
    async fn complete_part_file_is_verified_without_refetching_body() {
        let (server, src) = start(true).await;
        let dir = tempfile::tempdir().unwrap();
        let full: Vec<u8> = (0..600_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(dir.path().join("model.gguf.part"), &full).unwrap();
        let path = download(&src, dir.path(), &|_| {}, &AtomicBool::new(false)).await.unwrap();
        assert!(path.exists());
        assert_eq!(server.ranges.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn existing_final_file_is_a_no_op() {
        let (server, src) = start(true).await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("model.gguf"), vec![1u8; 600_000]).unwrap();
        download(&src, dir.path(), &|_| {}, &AtomicBool::new(false)).await.unwrap();
        assert!(server.ranges.lock().unwrap().is_empty());
    }
}
