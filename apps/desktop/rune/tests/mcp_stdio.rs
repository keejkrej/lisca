use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

use serde_json::{json, Value};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
#[test]
fn desktop_binary_launches_with_the_windows_gui_subsystem() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_lisca-rune")).expect("read desktop executable");
    // The PE header offset is stored in the DOS header. The subsystem is 68
    // bytes into the optional header for both PE32 and PE32+.
    let pe = u32::from_le_bytes(exe[0x3c..0x40].try_into().unwrap()) as usize;
    assert_eq!(&exe[pe..pe + 4], b"PE\0\0");
    let subsystem = pe + 24 + 68;
    assert_eq!(
        u16::from_le_bytes(exe[subsystem..subsystem + 2].try_into().unwrap()),
        2,
        "LiSCA must use the Windows GUI subsystem so Explorer does not open a terminal"
    );
}

#[test]
fn desktop_binary_reports_invalid_mcp_arguments_on_stderr() {
    let output = Command::new(env!("CARGO_BIN_EXE_lisca-rune"))
        .args(["--mcp", "--unknown"])
        .output()
        .expect("run desktop with invalid MCP arguments");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Usage: lisca-rune --mcp [--window]"));
}

#[test]
fn desktop_binary_serves_native_mcp_on_stdio_and_exits_at_eof() {
    let workspace = tempfile::tempdir().expect("workspace");
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_lisca-rune"))
            .arg("--mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start desktop MCP"),
    );
    let mut input = server.0.stdin.take().expect("stdin");
    let output = BufReader::new(server.0.stdout.take().expect("stdout"));
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        for line in output.lines() {
            if send.send(line).is_err() {
                break;
            }
        }
    });
    let timeout = Duration::from_secs(10);
    let read = || -> Value {
        let line = receive
            .recv_timeout(timeout)
            .expect("a JSON-RPC response on stdout")
            .expect("read response");
        serde_json::from_str(&line).expect("stdout contains only JSON-RPC")
    };

    writeln!(
        input,
        "{}",
        json!({
            "jsonrpc": "2.0", "id": "init", "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": { "name": "desktop-test", "version": "1" }
            }
        })
    )
    .expect("write initialize");
    let initialized = read();
    assert_eq!(initialized["id"], "init");
    assert_eq!(initialized["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(initialized["result"]["serverInfo"]["name"], "lisca-native");

    writeln!(
        input,
        r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
    )
    .expect("write initialized notification");
    writeln!(input, r#"{{"jsonrpc":"2.0","id":1,"method":"tools/list"}}"#)
        .expect("write tools/list");
    let listed = read();
    assert_eq!(listed["id"], 1, "notifications write no output");
    let tools = listed["result"]["tools"].as_array().expect("tools");
    assert!(tools.iter().any(|tool| tool["name"] == "workspace_status"));

    writeln!(
        input,
        "{}",
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {
                "name": "workspace_status",
                "arguments": { "workspace": workspace.path() }
            }
        })
    )
    .expect("write tools/call");
    let called = read();
    assert_eq!(called["id"], 2);
    assert_eq!(called["result"]["isError"], false, "{called}");

    drop(input);
    assert!(matches!(
        receive.recv_timeout(timeout),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    assert!(server.0.wait().expect("wait for desktop MCP").success());
}
