//! Start a fresh MCP client for each operation against the same disposable service.
use super::*;
pub(super) fn request(
    outer: &Workspace,
    bin: &str,
    action: &str,
    target: &str,
) -> serde_json::Value {
    use serde_json::{Value, json};
    let mut child = outer
        .command(bin)
        .env("HERMES_PROFILE_NAME", "Lab")
        .env("HERMES_SESSION_ID", "fixture")
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (tool, arguments) = if action == "named" {
        (
            "private_app",
            json!({"action":"wait","target":target,"role":"button","name":"New"}),
        )
    } else if action == "tail" {
        (
            "private_app",
            json!({"action":"read","target":target,"range":"1024:1030"}),
        )
    } else if action == "crop" {
        ("private_crop", json!({"ref":target,"region":"0,0,48,32"}))
    } else if action == "shortcut" {
        ("private_shortcut", json!({"target":target,"keys":"Ctrl+A"}))
    } else if action == "select" {
        ("private_select", json!({"ref":target,"range":"0:4"}))
    } else if action == "insert" {
        ("private_insert", json!({"ref":target,"text":"!"}))
    } else if matches!(action, "type" | "clear") {
        let value = if action == "clear" {
            ""
        } else {
            "Fixture Ω 🐧"
        };
        ("private_type", json!({"ref":target,"text":value}))
    } else {
        ("private_app", json!({"action":action,"target":target}))
    };
    for request in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":arguments}}),
    ] {
        writeln!(child.stdin.as_mut().unwrap(), "{request}").unwrap();
    }
    let output = child.wait_with_output().unwrap();
    let reply: Value =
        serde_json::from_slice(output.stdout.split(|b| *b == b'\n').nth(1).unwrap()).unwrap();
    if action == "crop" {
        let image = &reply["result"]["content"][0];
        assert_eq!(image["type"], "image");
        assert_eq!(image["mimeType"], "image/png");
        assert!(image["data"].as_str().unwrap().starts_with("iVBOR"));
        return Value::Null;
    }
    serde_json::from_str::<Value>(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}
