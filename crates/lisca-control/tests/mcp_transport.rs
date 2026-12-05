use std::sync::Arc;

use lisca_control::{serve_stdio, ControlHost};
use lisca_native::NativeRuntime;
use serde_json::{json, Value};

fn host() -> ControlHost {
    ControlHost::new(Arc::new(NativeRuntime::try_new().expect("runtime host")))
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments }
    })
}

#[test]
fn stdio_survives_bad_frames_and_returns_typed_native_tool_errors() {
    let temp = tempfile::tempdir().expect("temp");
    let requests = [
        r#"{"jsonrpc": "2.0", "id": "start", "method": "initialize"}"#.to_string(),
        r#"{"jsonrpc": "2.0", "method": "notifications/initialized"}"#.to_string(),
        "{".to_string(),
        "[]".to_string(),
        r#"{"jsonrpc": "2.0", "id": 1, "method": "tools/list"}"#.to_string(),
        call(2, "workspace_status", json!({ "workspace": temp.path() })).to_string(),
        call(3, "product", json!({})).to_string(),
        call(4, "inference_health", json!({})).to_string(),
        r#"{"jsonrpc": "2.0", "id": 5, "method": "missing"}"#.to_string(),
    ];
    // Both Windows CRLF and LF are newline frames. The final request is
    // followed by EOF, after which the server must return.
    let input = format!("{}\n", requests.join("\r\n"));
    let mut output = Vec::new();
    serve_stdio(&host(), input.as_bytes(), &mut output).expect("serve stdio");
    let replies: Vec<Value> = String::from_utf8(output)
        .expect("UTF-8 output")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON-RPC response per line"))
        .collect();

    assert_eq!(replies.len(), 8, "the notification has no reply");
    assert_eq!(replies[0]["id"], "start");
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(replies[1]["error"]["code"], -32700);
    assert_eq!(replies[2]["error"]["code"], -32600);

    let tools = replies[3]["result"]["tools"].as_array().expect("tools");
    for name in [
        "workspace_status",
        "analysis_start",
        "align_detect",
        "inference_classify",
    ] {
        assert!(tools.iter().any(|tool| tool["name"] == name), "{name}");
    }
    assert!(!tools.iter().any(|tool| tool["name"] == "product"));
    assert_eq!(replies[4]["result"]["isError"], false);
    let text = replies[4]["result"]["content"][0]["text"]
        .as_str()
        .expect("workspace status");
    assert!(text.contains("path"), "{text}");
    assert_eq!(replies[5]["result"]["isError"], true);
    assert_eq!(
        replies[5]["result"]["structuredContent"]["code"],
        "retired_tool"
    );
    assert_eq!(replies[6]["result"]["isError"], false);
    let health = replies[6]["result"]["content"][0]["text"]
        .as_str()
        .expect("inference health");
    assert!(health.contains("modelId"), "{health}");
    assert!(!health.contains("apiKey"), "{health}");
    assert_eq!(replies[7]["error"]["code"], -32601);
}

#[test]
fn stdio_closes_after_reporting_an_oversized_request() {
    let input = vec![b' '; 1024 * 1024 + 1];
    let mut output = Vec::new();
    serve_stdio(&host(), input.as_slice(), &mut output).expect("serve stdio");
    let reply: Value = serde_json::from_slice(&output).expect("JSON-RPC response");
    assert_eq!(reply["error"]["code"], -32600);
    assert_eq!(reply["error"]["message"], "MCP request exceeds 1 MiB");
}
