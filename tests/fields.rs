mod support;
use serde_json::{Value, json};
use std::process::Command;

#[test]
#[ignore = "paired disposable public web form, no submission"]
fn paired_fields() {
    use std::{io::Write, process::Stdio};
    let session = bdesk::checkout::nonce().unwrap();
    let run = |args: &[&str], body: &str| {
        let mut child = Command::new(support::BIN)
            .args(args)
            .env("HERMES_PROFILE_NAME", "fixture")
            .env("HERMES_SESSION_ID", &session)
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
        let out = child.wait_with_output().unwrap();
        assert!(!String::from_utf8_lossy(&out.stdout).contains("Fixture Ω"));
        let reply = String::from_utf8(out.stdout).unwrap();
        serde_json::from_str::<Value>(reply.lines().last().unwrap()).unwrap()
    };
    let opened = run(
        &["browser", "open"],
        "https://www.selenium.dev/selenium/web/web-form.html",
    );
    let task = opened["data"]["ref"].as_str().unwrap();
    let fields = || run(&["browser", "fields", task], "");
    let find = |v: &Value| {
        v["data"]["fields"]
            .as_array()
            .and_then(|items| items.iter().find(|f| f["label"] == "Text input"))
            .and_then(|f| f["field"].as_str())
            .unwrap_or("")
            .to_owned()
    };
    let first = fields();
    let previous = find(&first);
    let newer = fields();
    let current = find(&newer);
    let fill = |field: &str| run(&["browser", "fill", task, field], "Fixture Ω");
    let stale = fill(&previous);
    let typed = fill(&current);
    let replay = fill(&current);
    let remaining = fields();
    let mcp = |name: &str, args: Value| {
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}});
        let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        let msg = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":args}});
        let reply = run(&["mcp"], &format!("{init}\n{ready}\n{msg}\n"));
        reply["result"]["content"][0]["text"]
            .as_str()
            .and_then(|t| serde_json::from_str::<Value>(t).ok())
            .unwrap_or(Value::Null)
    };
    let listed = mcp("browser_fields", json!({"ref":task}));
    let textarea = listed["data"]["fields"]
        .as_array()
        .and_then(|items| items.iter().find(|f| f["label"] == "Textarea"))
        .map(|v| v["field"].clone());
    let filled = mcp(
        "browser_fill",
        json!({"ref":task,"field":textarea,"text":"Fixture Ω"}),
    );
    let closed = run(&["browser", "close", task], "");
    assert_eq!(closed["status"], "verified", "code={}", closed["code"]);
    assert_eq!(first["status"], "verified", "code={}", first["code"]);
    assert!(!current.is_empty() && !previous.is_empty());
    assert!(
        first["data"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| !matches!(
                f["label"].as_str(),
                Some("Password" | "Disabled input" | "Readonly input")
            ))
    );
    assert_eq!(stale["code"], "stale_field");
    assert_eq!(typed["data"]["filled"], true, "code={}", typed["code"]);
    assert_eq!(replay["code"], "stale_field");
    assert_eq!(remaining["status"], "verified");
    assert!(!find(&remaining).is_empty());
    assert_eq!(listed["status"], "verified");
    assert_eq!(filled["data"]["filled"], true, "code={}", filled["code"]);
}
