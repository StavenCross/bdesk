#[path = "support/browser_disconnect.rs"]
mod browser_disconnect;
mod support;
use serde_json::Value;
use std::process::Command;

#[test]
fn browser_check_never_inherits_a_token_or_launches_without_enrollment() {
    let empty = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_bdesk"))
        .args(["browser", "check"])
        .env("HOME", empty.path())
        .env("XDG_RUNTIME_DIR", empty.path())
        .env("PLAYWRIGHT_MCP_EXTENSION_TOKEN", "synthetic-do-not-print")
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/bdesk-bus",
        )
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(reply["status"], "unavailable");
    assert_eq!(reply["code"], "chrome_unavailable");
    assert!(!reply.to_string().contains("synthetic"));
    assert!(out.stderr.is_empty());
}

#[test]
fn browser_tasks_require_session_and_address() {
    for (id, expected) in [
        (None, "session_required"),
        (Some("fixture"), "invalid_command"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_bdesk"));
        cmd.env_clear()
            .env("HOME", dir.path())
            .env("XDG_RUNTIME_DIR", dir.path())
            .args(["browser", "open"]);
        if let Some(id) = id {
            cmd.env("CODEX_THREAD_ID", id);
        }
        let out = cmd.output().unwrap();
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["code"], expected);
    }
}

#[test]
#[ignore = "requires live enrolled Chrome and authorization for two background tabs"]
fn paired_sessions() {
    use std::io::Write;
    use std::process::Stdio;
    let bin = support::BIN;
    let a = bdesk::checkout::nonce().unwrap();
    let b = bdesk::checkout::nonce().unwrap();
    let run = |id: &str, args: &[&str], body: &str| {
        let mut child = Command::new(bin)
            .args(args)
            .env("HERMES_SESSION_PROFILE", "fixture")
            .env("HERMES_SESSION_ID", id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(body.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        let lines = String::from_utf8(output.stdout).unwrap();
        serde_json::from_str::<Value>(lines.lines().last().unwrap()).unwrap()
    };
    let open = |id, url| {
        run(id, &["browser", "open"], url)["data"]["ref"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let read = |id, reference| run(id, &["browser", "observe", reference], "");
    let close = |id, reference| {
        run(id, &["browser", "close", reference], "")["data"]["close_acknowledged"] == true
    };
    let valid = |v: &Value| {
        v["data"]["title"] == "Example Domain"
            && v["data"]["links"][0] == "Learn more"
            && v["data"]["model_images"] == 0
    };
    let start = std::time::Instant::now();
    let first = open(&a, "https://example.com/");
    let second = open(&b, "https://example.org/");
    browser_disconnect::drop_readers(&a, &first);
    let initial = read(&a, &first);
    let links = run(&a, &["browser", "links", &first], "");
    let paragraph = run(&a, &["browser", "read", &first, "start"], "");
    let denied = read(&b, &first);
    let refused = run(&a, &["browser", "navigate", &first], "/relative");
    let next = run(&a, &["browser", "navigate", &first], "https://example.org/");
    let current = next["data"]["ref"].as_str().unwrap_or(&first);
    let stale = read(&a, &first);
    let retired = run(&a, &["browser", "links", &first], "");
    let stale_read = run(&a, &["browser", "read", &first, "start"], "");
    let updated = read(&a, current);
    let closed = close(&a, current);
    let init = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}});
    let ready = serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    let request = serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"browser_observe","arguments":{"ref":second}}});
    let mcp = run(&b, &["mcp"], &format!("{init}\n{ready}\n{request}\n"));
    let request = serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"browser_read","arguments":{"ref":second,"cursor":"start"}}});
    let text_reply = run(&b, &["mcp"], &format!("{init}\n{ready}\n{request}\n"));
    let request = serde_json::json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"browser_links","arguments":{"ref":second}}});
    let mcp_links = run(&b, &["mcp"], &format!("{init}\n{ready}\n{request}\n"));
    let closed_second = close(&b, &second);
    let result: Value =
        serde_json::from_str(mcp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(closed && closed_second && valid(&initial) && valid(&result));
    assert_eq!(links["status"], "verified", "code={}", links["code"]);
    let destinations: Value =
        serde_json::from_str(mcp_links["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    for data in [&links["data"], &destinations["data"]] {
        assert_eq!(data["links"][0]["label"], "Learn more");
        assert!(matches!(
            data["links"][0]["url"].as_str(),
            Some("https://iana.org/help/example-domains")
        ));
    }
    assert_eq!(retired["code"], "stale_browser_task");
    assert_eq!(
        paragraph["status"], "verified",
        "code={}",
        paragraph["code"]
    );
    let text: Value =
        serde_json::from_str(text_reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    for page in [&paragraph, &text] {
        assert!(
            page["data"]["text"]
                .as_str()
                .unwrap()
                .contains("documentation")
        );
        assert_eq!(page["data"]["model_images"], 0);
        assert!(page["data"]["next"].is_null());
    }
    assert_eq!(stale_read["code"], "stale_browser_task");
    assert_eq!(refused["code"], "invalid_command");
    assert_eq!(next["status"], "verified");
    assert!(current != first);
    assert_eq!(stale["code"], "stale_browser_task");
    assert!(valid(&updated));
    assert_eq!(denied["code"], "stale_browser_task");
    assert_eq!(read(&a, &first)["code"], "stale_browser_task");
    eprintln!(
        "two_tasks_ms={} observation_bytes={}",
        start.elapsed().as_millis(),
        result.to_string().len()
    );
}

#[test]
fn retired_and_invalid_routes_never_redirect_to_personal_chrome() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        &["private", "chrome-start"][..],
        &["private", "chrome-check"],
        &["private", "browser", "open"],
        &["private", "browser", "observe", "obsolete"],
        &["personal", "chrome-start"],
        &["personal", "chrome"],
        &["private", "chrome", "unexpected"],
    ] {
        let result = Command::new(support::BIN)
            .args(args)
            .env_clear()
            .env("XDG_RUNTIME_DIR", dir.path())
            .output()
            .unwrap();
        let answer: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(answer["code"], "invalid_command", "{args:?}");
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}
