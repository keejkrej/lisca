use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::Arc,
    time::Duration,
};

use lisca_control::{ControlHost, McpConfig, McpServer};
use lisca_native::NativeRuntime;
use serde_json::{json, Value};

fn host() -> Arc<ControlHost> {
    Arc::new(ControlHost::new(Arc::new(
        NativeRuntime::try_new().expect("runtime host"),
    )))
}

struct Response {
    status: u16,
    body: String,
}

fn request(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Response {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let body = body.map(|value| value.to_string()).unwrap_or_default();
    let auth = token
        .map(|token| format!("Authorization: Bearer {token}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).expect("write");
    stream
        .shutdown(std::net::Shutdown::Write)
        .expect("shutdown");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let (head, body) = response
        .split_once("\r\n\r\n")
        .expect("HTTP response has a body");
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse().ok())
        .expect("status line");
    Response {
        status,
        body: body.to_string(),
    }
}

fn rpc(port: u16, token: &str, id: u64, method: &str, params: Option<Value>) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
    let response = request(port, "POST", "/mcp", Some(token), Some(&body));
    assert_eq!(response.status, 200, "{}", response.body);
    serde_json::from_str(&response.body).expect("rpc json")
}

#[test]
fn loopback_mcp_lists_and_calls_native_tools_with_the_retained_token() {
    let temp = tempfile::tempdir().expect("temp");
    let workspace = temp.path().to_string_lossy().to_string();
    let host = host();
    let token = "0123456789abcdef0123456789abcdef0123456789abcdef";
    let server = McpServer::new(
        host,
        McpConfig {
            enabled: true,
            port: 0,
            token: token.to_string(),
        },
        None,
    );
    server.start().expect("start");
    let url = server.status().url;
    let port: u16 = url
        .trim_start_matches("http://127.0.0.1:")
        .trim_end_matches("/mcp")
        .parse()
        .expect("port");

    // No token: the listener refuses the request.
    let unauthorized = request(
        port,
        "POST",
        "/mcp",
        None,
        Some(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })),
    );
    assert_eq!(unauthorized.status, 401);

    let initialized = rpc(
        port,
        token,
        1,
        "initialize",
        Some(json!({ "clientInfo": { "name": "test-agent" } })),
    );
    assert_eq!(initialized["result"]["serverInfo"]["name"], "lisca-native");
    assert_eq!(initialized["result"]["protocolVersion"], "2025-06-18");

    let listed = rpc(port, token, 2, "tools/list", None);
    let tools = listed["result"]["tools"].as_array().expect("tools");
    let names = tools
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str))
        .collect::<Vec<_>>();
    assert!(names.contains(&"workspace_status"));
    assert!(names.contains(&"analysis_start"));
    assert!(names.contains(&"align_detect"));
    assert!(names.contains(&"inference_classify"));
    assert!(!names.contains(&"product"));

    let called = rpc(
        port,
        token,
        3,
        "tools/call",
        Some(json!({
            "name": "workspace_status",
            "arguments": { "workspace": workspace }
        })),
    );
    assert_eq!(called["result"]["isError"], false);
    let text = called["result"]["content"][0]["text"]
        .as_str()
        .expect("tool text");
    assert!(text.contains("path"), "{text}");

    let retired = rpc(
        port,
        token,
        4,
        "tools/call",
        Some(json!({ "name": "product", "arguments": {} })),
    );
    assert_eq!(retired["result"]["isError"], true);
    let text = retired["result"]["content"][0]["text"]
        .as_str()
        .expect("retired text");
    assert!(text.contains("retired_tool"), "{text}");
    assert!(text.contains("product"), "{text}");

    let inference = rpc(
        port,
        token,
        5,
        "tools/call",
        Some(json!({ "name": "inference_health", "arguments": {} })),
    );
    assert_eq!(inference["result"]["isError"], false);
    let text = inference["result"]["content"][0]["text"]
        .as_str()
        .expect("inference text");
    assert!(text.contains("modelId"), "{text}");
    assert!(!text.contains("apiKey"), "{text}");

    let health = request(port, "GET", "/health", Some(token), None);
    assert_eq!(health.status, 200);
    let health: Value = serde_json::from_str(&health.body).expect("health json");
    assert_eq!(health["status"], "ok");

    // A second server with the same config path must not bind the default port
    // in a headless process until start() is called.
    server.stop();
    assert!(!server.status().running);
}

#[test]
fn default_listener_is_off_and_uses_a_native_token() {
    let server = McpServer::new(host(), McpConfig::default(), None);
    let status = server.status();
    assert!(!status.enabled);
    assert!(!status.running);
    assert!(status.token.len() >= 64);
    assert!(status.tool_count > 30);
}
