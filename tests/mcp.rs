mod support;
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn mcp_respects_initialization_and_session_binding() {
    let home = tempfile::tempdir().unwrap();
    let mut child = Command::new(support::BIN)
        .arg("mcp")
        .env_clear()
        .env("XDG_RUNTIME_DIR", home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for message in [
        json!({"id":0,"method":"tools/list"}),
        json!({"id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"fixture","version":"1"}}}),
        json!({"method":"notifications/initialized"}),
        json!({"id":2,"method":"tools/list"}),
        json!({"id":3,"method":"tools/call","params":{"name":"private_checkout","arguments":{"session":"someone-else"}}}),
        json!({"id":4,"method":"tools/call","params":{"name":"private_checkout","arguments":{}}}),
        json!({"id":5,"method":"tools/call","params":{"name":"private_status","arguments":{}}}),
        json!({"id":6,"method":"tools/call","params":{"name":"private_serve","arguments":{}}}),
        json!({"method":"tools/call","params":{"name":"private_checkout","arguments":{}}}),
        json!({"id":7,"method":"tools/call","params":{"name":"personal_status","arguments":{}}}),
        json!({"id":8,"method":"tools/call","params":{"name":"personal_handback","arguments":{}}}),
        json!({"id":"ping","method":"ping"}),
        json!({"id":10,"method":"tools/call","params":{"name":"private_browser_check","arguments":{}}}),
        json!({"id":11,"method":"tools/call","params":{"name":"private_browser_open","arguments":{"url":"https://example.com/","profile":"personal"}}}),
    ] {
        let mut msg = message;
        msg["jsonrpc"] = json!("2.0");
        writeln!(stdin, "{msg}").unwrap();
    }
    drop(stdin);
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    let replies: Vec<Value> = String::from_utf8(result.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(replies.len(), 12);
    assert!(replies[0]["error"].is_object());
    assert_eq!(replies[1]["result"]["protocolVersion"], "2025-06-18");
    assert!(
        replies[2]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "private_type")
            && replies[2]["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "browser_observe")
    );
    let tools = replies[2]["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|v| v["name"] == "private_chrome"));
    assert!(tools.iter().any(|t| t["name"] == "browser_attach"));
    assert!(!tools.iter().any(|t| matches!(
        t["name"].as_str(),
        Some("private_browser_attach" | "browser_close_shared" | "private_browser_close_shared")
    )));
    for op in [
        "open", "observe", "navigate", "new_tab", "links", "tabs", "fields", "fill", "read",
        "close", "check",
    ] {
        let schema = &tools
            .iter()
            .find(|v| v["name"] == format!("browser_{op}"))
            .unwrap()["inputSchema"];
        assert!(schema.is_object());
        let private = tools
            .iter()
            .find(|v| v["name"] == format!("private_browser_{op}"))
            .expect("private browser operation");
        assert_eq!(&private["inputSchema"], schema);
        if matches!(op, "links" | "tabs") {
            assert_eq!(schema["required"], json!(["ref"]));
            assert_eq!(schema["properties"]["cursor"]["type"], "string");
        }
    }
    for (name, required) in [
        ("new_x11", json!(["path"])),
        ("key", json!(["ref", "letter"])),
        ("click", json!(["ref", "offset"])),
        ("drag", json!(["ref", "range"])),
    ] {
        let tool = tools
            .iter()
            .find(|t| t["name"] == format!("personal_{name}"))
            .expect(name);
        assert_eq!(tool["inputSchema"]["required"], required);
        let private = tools
            .iter()
            .find(|t| t["name"] == format!("private_{name}"));
        if matches!(name, "click" | "drag") {
            assert_eq!(private.expect(name)["inputSchema"]["required"], required);
        } else {
            assert!(private.is_none());
        }
    }
    for target in ["private_append", "personal_append"] {
        assert!(
            replies[2]["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == target
                    && tool["inputSchema"]["required"] == json!(["ref", "text"]))
        );
    }
    assert_eq!(replies[3]["error"]["code"], -32602);
    assert!(
        replies[4]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("session_required")
    );
    assert_eq!(replies[5]["result"]["isError"], true);
    assert_eq!(replies[6]["error"]["code"], -32602);
    assert!(
        replies[7]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("personal_service_unavailable")
    );
    assert_eq!(replies[8]["error"]["code"], -32602);
    assert_eq!(replies[9]["id"], "ping");
    let mcp: Value = serde_json::from_str(
        replies[10]["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let cli = Command::new(support::BIN)
        .env_clear()
        .env("XDG_RUNTIME_DIR", home.path())
        .args(["private", "browser", "check"])
        .output()
        .unwrap();
    assert_eq!(mcp, serde_json::from_slice::<Value>(&cli.stdout).unwrap());
    assert_eq!(mcp["code"], "session_required");
    assert_eq!(mcp["recovery"]["target"], "private_browser");
    assert_eq!(mcp["recovery"]["operation"], "check");
    assert_eq!(replies[11]["error"]["code"], -32602);
}

#[test]
fn persistent_mcp_collects_finished_browser_workers() {
    use std::{
        io::{BufRead, BufReader},
        time::{Duration, Instant},
    };
    let home = tempfile::tempdir().unwrap();
    let mut child = Command::new(support::BIN)
        .arg("mcp")
        .env_clear()
        .env("HOME", home.path())
        .env("XDG_RUNTIME_DIR", home.path())
        .env("CODEX_THREAD_ID", "fixture")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let mut stdin = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    writeln!(stdin, "{}",json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).unwrap();
    output.next().unwrap().unwrap();
    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    for id in 2..5 {
        writeln!(stdin, "{}",json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"browser_open","arguments":{"url":"https://example.com/"}}})).unwrap();
        let reply: Value = serde_json::from_str(&output.next().unwrap().unwrap()).unwrap();
        assert!(
            reply["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("chrome_unavailable")
        );
        // Keep the MCP parent alive so process exit cannot mask a leaked child.
        let until = Instant::now() + Duration::from_secs(2);
        while !std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
            .unwrap()
            .trim()
            .is_empty()
        {
            assert!(
                Instant::now() < until,
                "browser worker still present after failed open"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn private_browser_requires_session_before_provider_access() {
    let dir = tempfile::tempdir().unwrap();
    for (args, code) in [
        (vec!["check"], "session_required"),
        (
            vec!["observe", "0123456789abcdef0123456789abcdef"],
            "session_required",
        ),
        (vec!["serve"], "invalid_command"),
    ] {
        let out = Command::new(support::BIN)
            .env_clear()
            .env("XDG_RUNTIME_DIR", dir.path())
            .args(["private", "browser"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap()["code"],
            code
        );
    }
}
