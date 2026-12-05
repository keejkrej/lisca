//! Native MCP over newline-delimited JSON-RPC on standard input and output.

use std::io::{self, BufRead, Read, Write};

use lisca_runtime::control::Actor;
use serde_json::{json, Value};

use crate::{catalog::MCP_PROTOCOL_VERSION, host::ControlHost};

const REQUEST_CAP: usize = 1024 * 1024;
const TOOL_TEXT_CAP: usize = 4 * 1024 * 1024;

/// Serve one client session until stdin closes. Tools execute directly on the
/// provided native host, which can also be the runtime of the desktop window.
pub fn serve_stdio(
    host: &ControlHost,
    mut input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    let mut agent_name = "MCP agent".to_string();
    let mut frame = Vec::new();
    loop {
        frame.clear();
        if input
            .by_ref()
            .take(REQUEST_CAP as u64 + 1)
            .read_until(b'\n', &mut frame)?
            == 0
        {
            return Ok(());
        }
        if frame.len() > REQUEST_CAP {
            let response = rpc_error(Value::Null, -32600, "MCP request exceeds 1 MiB");
            return write_response(&mut output, &response);
        }
        let response = match serde_json::from_slice(&frame) {
            Ok(request) => dispatch_rpc(host, &mut agent_name, request),
            Err(error) => Some(rpc_error(
                Value::Null,
                -32700,
                &format!("parse error: {error}"),
            )),
        };
        if let Some(response) = response {
            write_response(&mut output, &response)?;
        }
    }
}

fn write_response(output: &mut impl Write, response: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *output, response)?;
    output.write_all(b"\n")?;
    output.flush()
}

fn dispatch_rpc(host: &ControlHost, agent_name: &mut String, request: Value) -> Option<Value> {
    let Some(method) = request["method"]
        .as_str()
        .filter(|_| request["jsonrpc"] == "2.0")
    else {
        return Some(rpc_error(Value::Null, -32600, "invalid JSON-RPC request"));
    };
    // Messages without an id are notifications and carry no response.
    let id = request.get("id")?;
    if !(id.is_string() || id.is_i64() || id.is_u64()) {
        return Some(rpc_error(Value::Null, -32600, "invalid JSON-RPC id"));
    }
    let params = &request["params"];
    let result = match method {
        "initialize" => {
            if let Some(name) = params["clientInfo"]["name"]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
            {
                *agent_name = name.to_string();
            }
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "lisca-native",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": "Operate on LiSCA workspaces and tasks. A window opened in this MCP session shares its runtime. align_detect with apply=true saves the alignment. Wait for crop and analysis tasks to finish before starting another workspace mutation."
            })
        }
        "ping" => json!({}),
        "tools/list" => {
            let tools = host
                .tools()
                .iter()
                .map(|tool| tool.wire())
                .collect::<Vec<_>>();
            json!({ "tools": tools })
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match host.call_tool(Actor::Agent, Some(agent_name), name, arguments) {
                Ok(value) => tool_result(value),
                Err(failure) => tool_failure(failure),
            }
        }
        other => {
            return Some(rpc_error(
                id.clone(),
                -32601,
                &format!("method {other} not found"),
            ));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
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
