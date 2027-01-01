use serde_json::{Value, json};
use std::process::Command;
#[test]
fn maps_are_optional_shared_and_never_an_input_target() {
    let tmp = tempfile::tempdir().unwrap();
    let map = |args: &[&str]| -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_bdesk"))
            .env("XDG_DATA_HOME", tmp.path())
            .arg("map")
            .args(args)
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).unwrap()
    };
    assert_eq!(map(&["list"])["data"]["enabled"], true);
    assert_eq!(map(&["enable"])["data"]["enabled"], true);
    assert_eq!(
        map(&["info", "org.example.Test"])["data"]["items"],
        json!([])
    );
    assert_ne!(map(&["clear", "../other"])["status"], "verified");
    assert_eq!(map(&["disable"])["data"]["enabled"], false);
    assert_eq!(map(&["list"])["data"]["enabled"], false);
    assert_eq!(map(&["clear-all"])["data"]["cleared"], 0);
}

#[test]
fn both_mcp_catalogs_use_same_store_as_cli() {
    use std::io::Write;
    use std::process::Stdio;
    let dir = tempfile::tempdir().unwrap();
    let bin = env!("CARGO_BIN_EXE_bdesk");
    assert!(
        Command::new(bin)
            .env("XDG_DATA_HOME", dir.path())
            .args(["map", "enable"])
            .output()
            .unwrap()
            .status
            .success()
    );
    for compact in [false, true] {
        let mut cmd = Command::new(bin);
        cmd.env("XDG_DATA_HOME", dir.path()).arg("mcp");
        if compact {
            cmd.arg("--compact");
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        for msg in [
            json!({"id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
            json!({"method":"notifications/initialized"}),
            json!({"id":2,"method":"tools/list"}),
            json!({"id":3,"method":"tools/call","params":{"name":"map","arguments":{"action":"list"}}}),
        ] {
            let mut request = msg;
            request["jsonrpc"] = json!("2.0");
            writeln!(input, "{request}").unwrap();
        }
        drop(input);
        let out = child.wait_with_output().unwrap();
        let replies = String::from_utf8(out.stdout).unwrap();
        let rows: Vec<Value> = replies
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert!(
            rows[1]["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["name"] == "map")
        );
        let data: Value =
            serde_json::from_str(rows[2]["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(data["data"]["enabled"], true);
    }
}
