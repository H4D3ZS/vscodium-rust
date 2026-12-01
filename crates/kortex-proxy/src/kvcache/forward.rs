//! Raw forwarding to the upstream, with an optional completion callback, and the catch-all passthrough.

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures::StreamExt;

use super::proxy::*;
use super::save::*;

pub(super) async fn forward_raw(
    state: &SharedProxy,
    headers: HeaderMap,
    body: Bytes,
    upstream_path: &str,
) -> Response {
    forward_raw_with_callback(state, headers, body, upstream_path, None).await
}

pub(super) async fn forward_raw_with_callback(
    state: &SharedProxy,
    mut headers: HeaderMap,
    body: Bytes,
    upstream_path: &str,
    save_after: Option<SaveAfterStream>,
) -> Response {
    let url = format!("{}{}", state.opts.upstream_url.trim_end_matches('/'), upstream_path);

    // Strip headers that confuse upstream (Host, Content-Length, hop-by-hop).
    headers.remove("host");
    headers.remove("content-length");
    headers.remove("connection");
    headers.remove("keep-alive");

    let mut req = state.http.post(&url).body(body.clone());
    for (k, v) in headers.iter() {
        if let Ok(name) = reqwest::header::HeaderName::from_bytes(k.as_str().as_bytes()) {
            if let Ok(val) = reqwest::header::HeaderValue::from_bytes(v.as_bytes()) {
                req = req.header(name, val);
            }
        }
    }

    let upstream = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                format!("upstream error: {}", e),
            )
                .into_response();
        }
    };

    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut out_headers = HeaderMap::new();
    for (k, v) in upstream.headers().iter() {
        if let Ok(name) = axum::http::HeaderName::from_bytes(k.as_str().as_bytes()) {
            if let Ok(val) = HeaderValue::from_bytes(v.as_bytes()) {
                out_headers.insert(name, val);
            }
        }
    }

    let bytes_stream = upstream.bytes_stream();

    // If we have a save callback, wire it up to fire after the stream ends.
    let body = if let Some(save) = save_after {
        let state_inner = state.clone();
        let chained = bytes_stream
            .map(|r| r.map_err(std::io::Error::other))
            .chain(futures::stream::once(async move {
                spawn_save_after(state_inner, save).await;
                Ok::<Bytes, std::io::Error>(Bytes::new())
            }));
        Body::from_stream(chained)
    } else {
        Body::from_stream(bytes_stream.map(|r| r.map_err(std::io::Error::other)))
    };

    let mut resp = Response::builder().status(status);
    for (k, v) in out_headers.iter() {
        resp = resp.header(k, v);
    }
    resp.body(body)
        .unwrap_or_else(|_| (StatusCode::BAD_GATEWAY, "build failed").into_response())
}

pub(super) async fn handle_passthrough(
    State(state): State<SharedProxy>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path_and_query = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");
    let url = format!(
        "{}{}",
        state.opts.upstream_url.trim_end_matches('/'),
        path_and_query
    );

    let reqwest_method = reqwest::Method::from_bytes(method.as_str().as_bytes())
        .unwrap_or(reqwest::Method::GET);
    let mut req = state.http.request(reqwest_method, &url).body(body);
    for (k, v) in headers.iter() {
        if k == "host" || k == "content-length" || k == "connection" {
            continue;
        }
        if let Ok(name) = reqwest::header::HeaderName::from_bytes(k.as_str().as_bytes()) {
            if let Ok(val) = reqwest::header::HeaderValue::from_bytes(v.as_bytes()) {
                req = req.header(name, val);
            }
        }
    }
    let upstream = match req.send().await {
        Ok(r) => r,
        Err(e) => return (StatusCode::BAD_GATEWAY, format!("upstream: {}", e)).into_response(),
    };

    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut out_headers = HeaderMap::new();
    for (k, v) in upstream.headers().iter() {
        if let Ok(name) = axum::http::HeaderName::from_bytes(k.as_str().as_bytes()) {
            if let Ok(val) = HeaderValue::from_bytes(v.as_bytes()) {
                out_headers.insert(name, val);
            }
        }
    }
    let stream = upstream
        .bytes_stream()
        .map(|r| r.map_err(std::io::Error::other));
    let body = Body::from_stream(stream);
    let mut resp = Response::builder().status(status);
    for (k, v) in out_headers.iter() {
        resp = resp.header(k, v);
    }
    resp.body(body).unwrap_or_else(|_| {
        (StatusCode::BAD_GATEWAY, "build failed").into_response()
    })
}
