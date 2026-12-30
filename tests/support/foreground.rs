//! Directed-only qualification for a disposable personal editor.
use super::{Client, Command, Value, support};
pub fn directed(file: &std::path::Path, fact: &str, cli: &Client) {
    let ok = |args: &[&str], input: &str| cli.ok(args, input);
    let run = |args: &[&str], input: &str| cli.run(args, input);
    let ready = ok(&["personal", "observe"], "");
    let typed = ok(&["personal", "type", ready["ref"].as_str().unwrap()], fact);
    let typed = {
        let previous = typed["ref"].as_str().unwrap();
        assert_eq!(
            run(&["personal", "drag", previous, "10,8:99999,8"], "")["code"],
            "outside_editor"
        );
        let refreshed = ok(&["personal", "observe"], "");
        let select = ok(
            &[
                "personal",
                "drag",
                refreshed["ref"].as_str().unwrap(),
                "10,8:75,8",
            ],
            "",
        );
        assert!(select["selection"].is_array());
        let click = ok(
            &[
                "personal",
                "click",
                select["ref"].as_str().unwrap(),
                "220,8",
            ],
            "",
        );
        assert!(click["selection"].is_null());
        ok(&["personal", "key", click["ref"].as_str().unwrap()], "x")
    };

    ok(&["personal", "save", typed["ref"].as_str().unwrap()], "");
    let ready = ok(&["personal", "observe"], "");
    ok(&["personal", "close", ready["ref"].as_str().unwrap()], "");
    let fresh = ok(&["personal", "reopen"], "");
    assert_eq!(
        std::fs::read(file).unwrap(),
        format!("{fact}x\n").as_bytes()
    );
    ok(&["personal", "close", fresh["ref"].as_str().unwrap()], "");
    ok(&["personal", "release"], "");
}
#[test]
fn pointer_actions_require_a_session_on_each_supported_desktop() {
    for args in [
        vec!["new-x11", "/nonexistent/fixture.txt"],
        vec!["key", "reference"],
        vec!["drag", "reference", "15,8:75,8"],
        vec!["click", "reference", "140,8"],
    ] {
        for target in ["personal", "private"] {
            let root = tempfile::tempdir().unwrap();
            let output = Command::new(env!("CARGO_BIN_EXE_bdesk"))
                .arg(target)
                .args(&args)
                .env_clear()
                .env("XDG_RUNTIME_DIR", root.path())
                .output()
                .unwrap();
            let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(
                reply["code"],
                if target == "personal" || matches!(args[0], "click" | "drag") {
                    "session_required"
                } else {
                    "invalid_command"
                }
            );
        }
    }
}

#[test]
fn malformed_session_stamp_never_routes_to_another_client() {
    use std::os::unix::ffi::OsStrExt;
    let root = tempfile::tempdir().unwrap();
    for bad in ["HERMES_SESSION_ID", "CODEX_THREAD_ID"] {
        let output = Command::new(support::BIN)
            .args(["private", "observe"])
            .env_clear()
            .env("XDG_RUNTIME_DIR", root.path())
            .env("CODEX_SESSION_ID", "other")
            .env(bad, std::ffi::OsStr::from_bytes(&[0xff]))
            .output()
            .unwrap();
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(reply["code"], "invalid_session");
    }
}
