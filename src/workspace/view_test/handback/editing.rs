//! Same CLI calls before and after a real viewer handback on Qt and GTK.
use serde_json::Value;
use std::time::Instant;

pub(super) fn handoff(
    outer: &super::Workspace,
    bin: &str,
    run: impl Fn(&[&str], &str) -> Value,
    human: impl Fn(),
) {
    let ok = |args: &[&str], text: &str| {
        let start = Instant::now();
        let reply = run(args, text);
        let verb = if args[0] == "app" { args[1] } else { args[0] };
        assert_eq!(reply["status"], "verified", "{verb} {}", reply["code"]);
        if matches!(verb, "focused" | "controls" | "read") {
            eprintln!(
                "{verb} ms={} bytes={}",
                start.elapsed().as_millis(),
                reply.to_string().len()
            );
        }
        reply["data"].clone()
    };
    // Reuse the visible Qt editor, then launch a GTK application.
    let mut gtk;
    for index in 0..2 {
        let id = if index == 0 {
            "editor"
        } else {
            gtk = ok(&["app", "launch", "gtk3-widget-factory"], "");
            gtk["app"].as_str().unwrap()
        };
        let compact = (index == 0).then(|| ok(&["app", "controls", id, "--compact", "entry"], ""));
        let controls = ok(&["app", "controls", id, "entry"], "");
        // The GTK response also includes Map context. Bound the rows separately.
        assert!(controls["controls"].to_string().len() < 2048);
        assert!(controls.to_string().len() < 3072);
        assert!(
            controls["controls"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["role"] == "entry")
        );
        let entry = controls["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["role"] == "entry")
            .unwrap();
        if let Some(compact) = compact {
            assert!(
                entry["interfaces"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|i| i == "Text")
            );
            let attrs = &compact["controls"][0][3];
            assert_eq!(attrs["interfaces"], entry["interfaces"]);
            assert!(attrs.get("text").is_none());
        }
        ok(&["app", "focus", entry["ref"].as_str().unwrap()], "");
        let field = || {
            let focused = ok(&["app", "focused", id, "entry"], "");
            assert_eq!(focused["controls"].as_array().unwrap().len(), 1);
            let rows = focused["controls"].as_array().unwrap();
            // Qt may also mark toolbar controls focused. Require a unique field.
            assert!(rows.iter().all(|row| row["focused"] == true));
            let mut fields = rows.iter().filter(|row| row["role"] == "entry");
            let field = fields.next().expect("focused entry");
            assert!(fields.next().is_none());
            field["ref"].as_str().unwrap().to_owned()
        };
        ok(&["type", &field()], "First line");
        let populated = field();
        reject_missing_text(outer, bin, &populated);
        assert_eq!(
            run(&["app", "type", &populated], "ignored")["code"],
            "invalid_command"
        );
        assert_eq!(ok(&["app", "read", &populated], "")["text"], "First line");
        ok(&["type", &field()], "");
        assert_eq!(ok(&["app", "read", &field()], "")["text"], "");
        ok(&["type", &field()], "First line");
        assert_eq!(
            run(&["shortcut", id, "Ctrl+Bogus"], "")["status"],
            "refused"
        );
        ok(&["shortcut", id, "Ctrl+A"], "");
        assert_eq!(
            ok(&["app", "read", &field()], "")["selected_text"],
            "First line"
        );
        ok(&["select", &field(), "0:5"], "");
        let marked = ok(&["app", "read", &field()], "");
        assert_eq!(marked["selected_text"], "First");
        let slice = ok(&["app", "read", &field(), "6:10"], "");
        assert_eq!(slice["text"], "line");
        assert!(slice.get("selected_text").is_none());
        assert!(
            matches!(marked["caret"].as_i64(), Some(0 | 5)),
            "caret outside selection: {}",
            marked["caret"]
        );
        ok(&["app", "click", &field()], "");
        assert_ne!(ok(&["app", "read", &field()], "")["selected_text"], "First");
        ok(&["select", &field(), "0:5"], "");
        let old = field();
        human();
        assert_eq!(run(&["insert", &old], "stale")["status"], "refused");
        let current = ok(&["app", "read", &field()], "");
        assert_eq!(current["text"], "a line");
        ok(&["append", &field()], " reviewed");
        assert_eq!(
            ok(&["app", "read", &field()], "")["text"],
            "a line reviewed"
        );
    }
}

// Share the existing checkout and field with the CLI, then read it back unchanged.
fn reject_missing_text(outer: &super::Workspace, bin: &str, reference: &str) {
    use serde_json::json;
    use std::{io::Write, process::Stdio};
    let mut child = outer
        .command(bin)
        .env("HERMES_PROFILE_NAME", "Lab")
        .env("HERMES_SESSION_ID", "fixture")
        .args(["mcp", "--compact"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for msg in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"private_app","arguments":{"action":"type","target":reference}}}),
    ] {
        writeln!(input, "{msg}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let reply: Value = serde_json::from_str(
        std::str::from_utf8(&out.stdout)
            .unwrap()
            .lines()
            .last()
            .unwrap(),
    )
    .unwrap();
    let result: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["code"], "invalid_command");
}
