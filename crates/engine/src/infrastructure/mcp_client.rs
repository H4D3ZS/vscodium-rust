use anyhow::{anyhow, Context, Result};
use reqwest::Client as HttpClient;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::oneshot;

#[derive(Debug, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub method: String,
    pub params: Value,
    pub id: Value,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub result: Option<Value>,
    pub error: Option<JsonRpcError>,
    pub id: Value,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    pub data: Option<Value>,
}

pub enum McpTransport {
    Stdio {
        _child: Arc<tokio::sync::Mutex<Child>>,
        writer: Arc<tokio::sync::Mutex<tokio::process::ChildStdin>>,
    },
    Http {
        client: HttpClient,
        url: String,
    },
}

type Pending = Arc<tokio::sync::Mutex<HashMap<String, oneshot::Sender<Result<Value>>>>>;

pub struct McpClient {
    transport: McpTransport,
    pending_requests: Pending,
    timeout: Duration,
}

const PROTOCOL_VERSION: &str = "2025-06-18";
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(60);
/// Security tools and builds routinely run for minutes.
const TOOL_CALL_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_TOOL_PAGES: usize = 50;
const STDERR_TAIL_BYTES: usize = 2048;

/// Child pipes and reader tasks live as long as the runtime that created them.
/// Callers use short-lived runtimes (one per agent turn), so MCP I/O gets its own.
fn io_runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("mcp-io")
            .enable_all()
            .build()
            .expect("failed to start the MCP I/O runtime")
    })
}

/// Routes responses to their callers. Holds no `McpClient`, so dropping the
/// client kills the server; on EOF every waiting call fails immediately.
async fn read_responses(
    stdout: tokio::process::ChildStdout,
    pending: Pending,
    stderr_tail: Arc<std::sync::Mutex<String>>,
) {
    let mut reader = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = reader.next_line().await {
        let Ok(response) = serde_json::from_str::<JsonRpcResponse>(&line) else {
            continue;
        };
        let id_str = match &response.id {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => continue,
        };
        if let Some(tx) = pending.lock().await.remove(&id_str) {
            let _ = tx.send(match response.error {
                Some(error) => Err(anyhow!(error.message)),
                None => Ok(response.result.unwrap_or(Value::Null)),
            });
        }
    }
    // Give the stderr task a moment to deliver the reason the server exited.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let reason = stderr_tail
        .lock()
        .map(|t| t.trim().to_string())
        .unwrap_or_default();
    for (_, tx) in pending.lock().await.drain() {
        let _ = tx.send(Err(anyhow!("MCP server closed the connection. {reason}")));
    }
}

/// Drains stderr (a full pipe would block the server) and keeps its tail.
async fn keep_stderr_tail(
    stderr: tokio::process::ChildStderr,
    tail: Arc<std::sync::Mutex<String>>,
) {
    let mut reader = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = reader.next_line().await {
        let Ok(mut tail) = tail.lock() else { break };
        tail.push_str(&line);
        tail.push('\n');
        crate::domain::safe_io::drain_front_to_cap(&mut tail, STDERR_TAIL_BYTES);
    }
}

/// A server that dies at startup can make the handshake fail with a bare
/// "broken pipe" before its stderr has been read; attach that stderr so the
/// user sees why it exited (e.g. "No such container").
async fn with_stderr_reason(
    error: anyhow::Error,
    tail: &Arc<std::sync::Mutex<String>>,
) -> anyhow::Error {
    for _ in 0..20 {
        let reason = tail
            .lock()
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
        if !reason.is_empty() {
            return if format!("{error:#}").contains(&reason) {
                error
            } else {
                error.context(reason)
            };
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    error
}

impl McpClient {
    /// Back-compat shim. New code should call `spawn_with_env` so the MCP
    /// server actually receives the `env` (and `cwd`) declared in mcp.json.
    #[allow(dead_code)]
    pub async fn spawn(command: &str, args: Vec<&str>) -> Result<Arc<Self>> {
        Self::spawn_with_env(command, args, &HashMap::new(), None).await
    }

    /// Spawn an MCP server over stdio, honoring `env` and `cwd` from
    /// `mcp.json` (matching Cursor's behavior). Previously these were
    /// silently dropped, which broke any MCP needing API keys or
    /// project-relative paths.
    pub async fn spawn_with_env(
        command: &str,
        args: Vec<&str>,
        env: &HashMap<String, String>,
        cwd: Option<&std::path::Path>,
    ) -> Result<Arc<Self>> {
        #[allow(unused_mut)]
        let mut final_command = command.to_string();

        #[cfg(target_os = "windows")]
        {
            if command == "npx"
                || command == "npm"
                || command == "yarn"
                || command == "pnpm"
                || command == "uv"
                || command == "uvx"
            {
                final_command = format!("{}.cmd", command);
            }
        }

        let mut cmd = Command::new(&final_command);
        cmd.args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        for (k, v) in std::env::vars() {
            cmd.env(k, v);
        }
        for (k, v) in env {
            if !v.trim().is_empty() {
                cmd.env(k, v);
            }
        }
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }

        let runtime = io_runtime();
        let spawned = {
            // The pipes register with whichever runtime is entered here.
            let _in_io_runtime = runtime.enter();
            cmd.spawn()
        };
        let mut child =
            spawned.with_context(|| format!("Failed to spawn MCP server '{}'", final_command))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("Failed to open stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("Failed to open stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| anyhow!("Failed to open stderr"))?;

        let client = Arc::new(Self {
            transport: McpTransport::Stdio {
                _child: Arc::new(tokio::sync::Mutex::new(child)),
                writer: Arc::new(tokio::sync::Mutex::new(stdin)),
            },
            pending_requests: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            timeout: Duration::from_secs(30),
        });

        let tail = Arc::new(std::sync::Mutex::new(String::new()));
        runtime.spawn(keep_stderr_tail(stderr, tail.clone()));
        runtime.spawn(read_responses(
            stdout,
            client.pending_requests.clone(),
            tail.clone(),
        ));

        if let Err(error) = client.initialize().await {
            return Err(with_stderr_reason(error, &tail).await);
        }
        Ok(client)
    }

    /// The handshake every MCP server expects before any other request.
    async fn initialize(&self) -> Result<()> {
        let params = serde_json::json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "vscodium-rust", "version": env!("CARGO_PKG_VERSION") },
        });
        self.call_with_timeout("initialize", params, HANDSHAKE_TIMEOUT)
            .await
            .context("MCP initialize failed")?;
        self.notify("notifications/initialized", serde_json::json!({}))
            .await
    }

    /// Fire-and-forget message. Stdio only: HTTP servers here are stateless.
    async fn notify(&self, method: &str, params: Value) -> Result<()> {
        if let McpTransport::Stdio { writer, .. } = &self.transport {
            let message =
                serde_json::json!({ "jsonrpc": "2.0", "method": method, "params": params });
            let mut writer = writer.lock().await;
            writer.write_all(format!("{message}\n").as_bytes()).await?;
            writer.flush().await?;
        }
        Ok(())
    }

    /// Every tool the server advertises, following pagination.
    pub async fn list_all_tools(&self) -> Result<Vec<Value>> {
        let mut tools = Vec::new();
        let mut params = serde_json::json!({});
        for _ in 0..MAX_TOOL_PAGES {
            let mut page = self.call("tools/list", params).await?;
            if let Some(Value::Array(batch)) = page.get_mut("tools").map(Value::take) {
                tools.extend(batch);
            }
            match page.get("nextCursor").and_then(Value::as_str) {
                Some(cursor) => params = serde_json::json!({ "cursor": cursor }),
                None => break,
            }
        }
        Ok(tools)
    }

    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value> {
        let params = serde_json::json!({ "name": name, "arguments": arguments });
        self.call_with_timeout("tools/call", params, TOOL_CALL_TIMEOUT)
            .await
    }

    pub fn connect_http(url: String) -> Result<Arc<Self>> {
        let client = Arc::new(Self {
            transport: McpTransport::Http {
                client: HttpClient::new(),
                url,
            },
            pending_requests: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            timeout: Duration::from_secs(30),
        });
        Ok(client)
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.call_with_timeout(method, params, self.timeout).await
    }

    pub async fn call_with_timeout(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        let id = uuid::Uuid::new_v4().to_string();
        let request = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            method: method.to_string(),
            params,
            id: Value::String(id.clone()),
        };

        match &self.transport {
            McpTransport::Stdio { writer, .. } => {
                let json = serde_json::to_string(&request)? + "\n";
                let (tx, rx) = oneshot::channel();
                {
                    let mut pending = self.pending_requests.lock().await;
                    pending.insert(id.clone(), tx);
                }

                {
                    let mut writer = writer.lock().await;
                    writer.write_all(json.as_bytes()).await?;
                    writer.flush().await?;
                }

                match tokio::time::timeout(timeout, rx).await {
                    Ok(received) => received.map_err(|e| anyhow!("Oneshot error: {}", e))?,
                    Err(_) => {
                        self.pending_requests.lock().await.remove(&id);
                        // Lets the server stop the work (OpenCyber kills the process).
                        let cancel = serde_json::json!({ "requestId": id });
                        let _ = self.notify("notifications/cancelled", cancel).await;
                        Err(anyhow!("MCP request timed out"))
                    }
                }
            }
            McpTransport::Http { client, url } => {
                let response =
                    tokio::time::timeout(timeout, client.post(url).json(&request).send())
                        .await
                        .map_err(|_| anyhow!("MCP HTTP request timed out"))??
                        .json::<JsonRpcResponse>()
                        .await?;

                if let Some(error) = response.error {
                    Err(anyhow!(error.message))
                } else {
                    Ok(response.result.unwrap_or(Value::Null))
                }
            }
        }
    }
}
