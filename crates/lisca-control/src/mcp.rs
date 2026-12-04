//! Loopback MCP listener with a native bearer token.
//!
//! This is a small, dependency-free HTTP/1.1 server on `127.0.0.1`. It does not
//! install an Axum router, does not include the generated OpenAPI document, and
//! has no raw filesystem endpoint: every tool is a typed catalog operation.
//!
//! The listener is off by default. A headless build that never calls
//! [`McpServer::start`] or sets `enabled` binds no port. The token is retained by
//! the native host and is never logged.

use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::Duration,
};

use lisca_runtime::control::Actor;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    catalog::{CATALOG_VERSION, MCP_PROTOCOL_VERSION},
    host::ControlHost,
};

const MCP_PATH: &str = "/mcp";
const HEADER_CAP: usize = 64 * 1024;
const BODY_CAP: usize = 1024 * 1024;
const RESPONSE_CAP: usize = 8 * 1024 * 1024;
const TOOL_TEXT_CAP: usize = 4 * 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const ACCEPT_POLL: Duration = Duration::from_millis(50);

/// Persisted MCP preferences. The token is part of the native host state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub token: String,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 19_770,
            token: String::new(),
        }
    }
}

/// Status shown to the trusted native host, including its own token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    pub product: String,
    pub enabled: bool,
    pub running: bool,
    pub url: String,
    pub token: String,
    pub tool_count: usize,
    pub catalog_version: u32,
    pub error: Option<String>,
}

struct Shared {
    host: Arc<ControlHost>,
    token: String,
    agent_name: Mutex<String>,
}

impl Shared {
    fn agent_name(&self) -> String {
        self.agent_name
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn set_agent_name(&self, name: &str) {
        let name = name.trim();
        if !name.is_empty() {
            *self
                .agent_name
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = name.to_string();
        }
    }
}

#[derive(Default)]
struct Inner {
    config: McpConfig,
    running: bool,
    bound_port: Option<u16>,
    shutdown: Option<Arc<AtomicBool>>,
    thread: Option<JoinHandle<()>>,
    error: Option<String>,
}

/// One loopback MCP server for the native host.
pub struct McpServer {
    shared: Arc<Shared>,
    inner: Arc<Mutex<Inner>>,
    config_path: Option<PathBuf>,
}

impl McpServer {
    pub fn new(host: Arc<ControlHost>, config: McpConfig, config_path: Option<PathBuf>) -> Self {
        let mut config = config_path
            .as_ref()
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<McpConfig>(&bytes).ok())
            .unwrap_or(config);
        if config.token.trim().is_empty() {
            config.token = new_token();
        }
        Self {
            shared: Arc::new(Shared {
                host,
                token: config.token.clone(),
                agent_name: Mutex::new("MCP agent".to_string()),
            }),
            inner: Arc::new(Mutex::new(Inner {
                config,
                ..Inner::default()
            })),
            config_path,
        }
    }

    /// Restore the persisted opt-in without starting a headless build by default.
    pub fn restore(&self) {
        let enabled = self.lock().config.enabled;
        if enabled {
            if let Err(error) = self.start() {
                self.lock().error = Some(error);
            }
        }
    }

    pub fn status(&self) -> McpStatus {
        let inner = self.lock();
        let port = inner.bound_port.unwrap_or(inner.config.port);
        McpStatus {
            product: "lisca".to_string(),
            enabled: inner.config.enabled,
            running: inner.running,
            url: format!("http://127.0.0.1:{port}{MCP_PATH}"),
            token: inner.config.token.clone(),
            tool_count: self.shared.host.tool_count(),
            catalog_version: CATALOG_VERSION,
            error: inner.error.clone(),
        }
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<McpStatus, String> {
        if enabled {
            self.start()?;
        } else {
            self.stop();
        }
        {
            let mut inner = self.lock();
            inner.config.enabled = enabled;
            inner.error = None;
        }
        self.save_preferences()?;
        Ok(self.status())
    }

    /// Bind the loopback listener. Calling this is the only way a port opens.
    pub fn start(&self) -> Result<(), String> {
        {
            let inner = self.lock();
            if inner.running {
                return Ok(());
            }
        }
        let requested = self.lock().config.port;
        let listener = TcpListener::bind(("127.0.0.1", requested)).map_err(|error| {
            format!("could not bind the MCP listener on 127.0.0.1:{requested}: {error}")
        })?;
        listener
            .set_nonblocking(true)
            .map_err(|error| format!("could not configure the MCP listener: {error}"))?;
        let bound_port = listener
            .local_addr()
            .map_err(|error| format!("could not read the MCP listener address: {error}"))?
            .port();
        let shutdown = Arc::new(AtomicBool::new(false));
        let shared = self.shared.clone();
        let stop = shutdown.clone();
        let thread = std::thread::Builder::new()
            .name("lisca-mcp".to_string())
            .spawn(move || serve(listener, shared, stop))
            .map_err(|error| format!("could not start the MCP listener: {error}"))?;
        let mut inner = self.lock();
        inner.config.enabled = true;
        inner.running = true;
        inner.bound_port = Some(bound_port);
        inner.shutdown = Some(shutdown);
        inner.thread = Some(thread);
        inner.error = None;
        Ok(())
    }

    pub fn stop(&self) {
        let (shutdown, thread) = {
            let mut inner = self.lock();
            inner.running = false;
            inner.bound_port = None;
            (inner.shutdown.take(), inner.thread.take())
        };
        if let Some(shutdown) = shutdown {
            shutdown.store(true, Ordering::SeqCst);
        }
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    fn save_preferences(&self) -> Result<(), String> {
        let Some(path) = &self.config_path else {
            return Ok(());
        };
        let config = self.lock().config.clone();
        let body = serde_json::to_vec_pretty(&config).map_err(|error| error.to_string())?;
        write_private_file(path, &body)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Write a secret-bearing config file so only the owner can read it. On Unix
/// every write tightens the file to 0600 and its directory to 0700, including
/// a pre-existing file that the process umask left group/world-readable.
#[cfg(unix)]
fn write_private_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("could not secure {}: {error}", parent.display()))?;
    }
    if path.exists() {
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("could not secure {}: {error}", path.display()))?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|error| format!("could not save MCP settings to {}: {error}", path.display()))?;
    file.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("could not secure {}: {error}", path.display()))?;
    file.write_all(bytes)
        .map_err(|error| format!("could not save MCP settings to {}: {error}", path.display()))?;
    file.flush()
        .map_err(|error| format!("could not save MCP settings to {}: {error}", path.display()))
}

#[cfg(not(unix))]
fn write_private_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    fs::write(path, bytes)
        .map_err(|error| format!("could not save MCP settings to {}: {error}", path.display()))
}

fn new_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4(), uuid::Uuid::new_v4())
}

fn serve(listener: TcpListener, shared: Arc<Shared>, shutdown: Arc<AtomicBool>) {
    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let shared = shared.clone();
                std::thread::spawn(move || handle_connection(stream, shared));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            Err(_) => break,
        }
    }
}

#[derive(Debug)]
struct HttpRequest {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

struct HttpError {
    status: u16,
    message: String,
}

fn handle_connection(mut stream: TcpStream, shared: Arc<Shared>) {
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err(error) => {
            let body = json!({ "error": error.message }).to_string();
            let _ = write_response(
                &mut stream,
                error.status,
                "application/json",
                body.as_bytes(),
            );
            return;
        }
    };

    let authorized = request
        .headers
        .get("authorization")
        .map(|value| value == &format!("Bearer {}", shared.token))
        .unwrap_or(false);

    if !authorized {
        let body = "Send Authorization: Bearer <token> from the native host.";
        let _ = write_response(
            &mut stream,
            401,
            "text/plain; charset=utf-8",
            body.as_bytes(),
        );
        return;
    }

    let (status, content_type, body) = match (request.method.as_str(), request.path.as_str()) {
        ("POST", MCP_PATH) => match serde_json::from_slice::<RpcRequest>(&request.body) {
            Ok(rpc) => {
                let (status, value) = dispatch_rpc(&shared, rpc);
                let bytes = serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec());
                (status, "application/json", bytes)
            }
            Err(error) => (
                400,
                "application/json",
                json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {error}") }
                })
                .to_string()
                .into_bytes(),
            ),
        },
        ("GET", "/health") => (
            200,
            "application/json",
            shared.host.health().to_string().into_bytes(),
        ),
        ("GET", "/status") => (
            200,
            "application/json",
            shared.host.status().to_string().into_bytes(),
        ),
        _ => (
            404,
            "application/json",
            json!({ "error": "not_found" }).to_string().into_bytes(),
        ),
    };
    let _ = write_response(&mut stream, status, content_type, &body);
}

fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, HttpError> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end = loop {
        if let Some(index) = find_headers_end(&buffer) {
            break index;
        }
        if buffer.len() > HEADER_CAP {
            return Err(HttpError {
                status: 413,
                message: "request headers are too large".to_string(),
            });
        }
        let read = stream.read(&mut chunk).map_err(|error| HttpError {
            status: 400,
            message: format!("could not read request: {error}"),
        })?;
        if read == 0 {
            return Err(HttpError {
                status: 400,
                message: "request ended before headers completed".to_string(),
            });
        }
        buffer.extend_from_slice(&chunk[..read]);
    };

    let header_text = std::str::from_utf8(&buffer[..header_end]).map_err(|_| HttpError {
        status: 400,
        message: "request headers are not UTF-8".to_string(),
    })?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    if method.is_empty() || path.is_empty() {
        return Err(HttpError {
            status: 400,
            message: "malformed request line".to_string(),
        });
    }
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let content_length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > BODY_CAP {
        return Err(HttpError {
            status: 413,
            message: format!("request body exceeds {BODY_CAP} bytes"),
        });
    }
    let body_start = header_end + 4;
    let mut body = buffer[body_start..].to_vec();
    while body.len() < content_length {
        let read = stream.read(&mut chunk).map_err(|error| HttpError {
            status: 400,
            message: format!("could not read request body: {error}"),
        })?;
        if read == 0 {
            return Err(HttpError {
                status: 400,
                message: "request ended before its body completed".to_string(),
            });
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(content_length);
    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

fn find_headers_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let body = if body.len() > RESPONSE_CAP {
        json!({ "error": "response_too_large" })
            .to_string()
            .into_bytes()
    } else {
        body.to_vec()
    };
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        _ => "Status",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()
}

#[derive(Debug, Deserialize)]
struct RpcRequest {
    #[allow(dead_code)]
    #[serde(default)]
    jsonrpc: String,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Option<Value>,
}

fn dispatch_rpc(shared: &Shared, request: RpcRequest) -> (u16, Value) {
    let id = request.id.clone().unwrap_or(Value::Null);
    match request.method.as_str() {
        "initialize" => {
            if let Some(name) = request
                .params
                .as_ref()
                .and_then(|params| params.get("clientInfo"))
                .and_then(|client| client.get("name"))
                .and_then(Value::as_str)
            {
                shared.set_agent_name(name);
            }
            (
                200,
                rpc_result(
                    id,
                    json!({
                        "protocolVersion": MCP_PROTOCOL_VERSION,
                        "capabilities": { "tools": {} },
                        "serverInfo": {
                            "name": "lisca-native",
                            "version": env!("CARGO_PKG_VERSION")
                        },
                        "instructions": "Drive the running LiSCA native host. Tools use the same workspace, task, and inference state as the app. align_detect with apply=true is the cli_align behavior; crop_start and analysis_start hold workspace control until their task is terminal."
                    }),
                ),
            )
        }
        "ping" => (200, rpc_result(id, json!({}))),
        "notifications/initialized" | "notifications/cancelled" => (202, Value::Null),
        "tools/list" => {
            let tools = shared
                .host
                .tools()
                .iter()
                .map(|tool| tool.wire())
                .collect::<Vec<_>>();
            (200, rpc_result(id, json!({ "tools": tools })))
        }
        "tools/call" => {
            let params = request.params.unwrap_or_else(|| json!({}));
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let agent_name = shared.agent_name();
            match shared
                .host
                .call_tool(Actor::Agent, Some(&agent_name), name, arguments)
            {
                Ok(value) => (200, rpc_result(id, tool_result(value))),
                Err(failure) => (200, rpc_result(id, tool_failure(failure))),
            }
        }
        other => (
            200,
            rpc_error(id, -32601, &format!("method {other} not found")),
        ),
    }
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn tool_result(value: Value) -> Value {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    if text.len() > TOOL_TEXT_CAP {
        return json!({
            "content": [{
                "type": "text",
                "text": format!("result is {} bytes, above the {TOOL_TEXT_CAP}-byte MCP cap", text.len())
            }],
            "isError": true
        });
    }
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    })
}

fn tool_failure(failure: crate::error::ControlFailure) -> Value {
    json!({
        "content": [{
            "type": "text",
            "text": format!("{}: {}", failure.code, failure.message)
        }],
        "isError": true,
        "structuredContent": failure
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_does_not_open_a_port() {
        let config = McpConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.port, 19_770);
        // A server built from the default is stopped until start() is called.
        let host = Arc::new(ControlHost::new(Arc::new(
            lisca_native::NativeRuntime::try_new().expect("runtime"),
        )));
        let server = McpServer::new(host, config, None);
        assert!(!server.status().enabled);
        assert!(!server.status().running);
        assert!(server.status().token.len() >= 64);
    }

    #[test]
    fn headers_end_is_found_only_for_complete_requests() {
        assert_eq!(find_headers_end(b"GET / HTTP/1.1\r\n\r\n"), Some(14));
        assert_eq!(find_headers_end(b"GET / HTTP/1.1\r\n"), None);
    }

    #[cfg(unix)]
    #[test]
    fn saved_preferences_are_owner_only_even_over_a_preexisting_file() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("temp");
        let path = temp.path().join("app-config").join("mcp.json");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("config dir");
        std::fs::write(&path, b"{}").expect("seed config");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
            .expect("loosen seed");

        let host = Arc::new(ControlHost::new(Arc::new(
            lisca_native::NativeRuntime::try_new().expect("runtime"),
        )));
        let server = McpServer::new(host, McpConfig::default(), Some(path.clone()));
        server.set_enabled(false).expect("save preferences");

        let file = fs::metadata(&path).expect("file metadata");
        let file_mode = file.permissions().mode();
        assert!(file.file_type().is_file());
        assert_eq!(file_mode & 0o170000, 0o100000, "regular file type bits");
        assert_eq!(file_mode & 0o777, 0o600, "owner-only file mode");

        let dir = fs::metadata(path.parent().expect("parent")).expect("dir metadata");
        let dir_mode = dir.permissions().mode();
        assert!(dir.file_type().is_dir());
        assert_eq!(dir_mode & 0o170000, 0o040000, "directory type bits");
        assert_eq!(dir_mode & 0o777, 0o700, "owner-only directory mode");
    }
}
