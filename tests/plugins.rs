mod support;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
};
fn cmd(home: &Path, args: &[&str], input: &str) -> String {
    let mut c = Command::new(support::BIN)
        .env_clear()
        .env("HOME", home)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // A rejected command can exit before reading stdin.
    if let Err(e) = c.stdin.take().unwrap().write_all(input.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe);
    }
    String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap()
}
fn cli(h: &Path, args: &[&str]) -> Value {
    serde_json::from_str(&cmd(
        h,
        &[&["plugin"][..], args].concat(),
        r#"{"number":42}"#,
    ))
    .unwrap()
}
#[test]
fn plugin_contract() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    assert_eq!(cli(h, &["list"])["data"]["plugins"], json!([]));
    let p = h.join(".local/share/bdesk/plugins/sample");
    fs::create_dir_all(&p).unwrap();
    let manifest = json!({"api":1,"id":"sample","version":"1.0","executable":"run","apps":["sample.desktop"],"commands":{"echo":{"description":"Echo payload","arguments":{"number":"integer","desktop":"string?"}}}});
    fs::write(p.join("plugin.json"), manifest.to_string()).unwrap();
    let exe = p.join("run");
    fs::write(&exe,"#!/bin/sh\ntouch ran\necho private >&2\nprintf '{\"status\":\"ok\",\"data\":'\n/bin/cat\nprintf '}'\n").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        cli(h, &["list", "sample.desktop"])["data"]["plugins"][0]["enabled"],
        false
    );
    assert_eq!(cli(h, &["list", "other"])["data"]["plugins"], json!([]));
    assert_eq!(
        cli(h, &["sample", "help"])["data"]["commands"],
        manifest["commands"]
    );
    assert_eq!(cli(h, &["sample", "echo"])["code"], "plugin_disabled");
    assert_eq!(cli(h, &["enable", "sample"])["status"], "verified");
    assert_ne!(cli(h, &["sample", "unknown"])["status"], "verified");
    assert!(!p.join("ran").exists());
    for args in [
        r#"{"desktop":"human"}"#,
        r#"{"number":42,"desktop":null}"#,
        r#"{"number":42,"extra":true}"#,
    ] {
        let reply: Value =
            serde_json::from_str(&cmd(h, &["plugin", "sample", "echo"], args)).unwrap();
        assert_eq!(reply["code"], "invalid_plugin_arguments");
    }
    let reply: Value = serde_json::from_str(&cmd(
        h,
        &["plugin", "sample", "echo"],
        r#"{"number":42,"desktop":"human"}"#,
    ))
    .unwrap();
    assert_eq!(reply["data"]["arguments"]["desktop"], "human");
    assert_eq!(
        cli(h, &["sample", "echo"])["data"]["arguments"]["number"],
        42
    );
    assert!(p.join("ran").is_file());
    for args in [&["mcp"][..], &["mcp", "--compact"]] {
        let input=[json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),json!({"jsonrpc":"2.0","method":"notifications/initialized"}),json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"plugin_call","arguments":{"plugin":"sample","command":"echo","arguments":{"number":42}}}})].map(|v|format!("{v}\n")).concat();
        let result = cmd(h, args, &input);
        assert!(
            result.contains("42") && !result.contains("private"),
            "{result}"
        );
    }
    assert_eq!(cli(h, &["disable", "sample"])["status"], "verified");
    assert_eq!(cli(h, &["sample", "echo"])["code"], "plugin_disabled");
    assert_ne!(cli(h, &["enable", "../sample"])["status"], "verified");
}

#[test]
fn bad_plugins_stay_local() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let root = h.join(".local/share/bdesk/plugins");
    let p = root.join("sample");
    fs::create_dir_all(&p).unwrap();
    fs::create_dir(root.join("broken")).unwrap();
    fs::write(root.join("broken/plugin.json"), "{").unwrap();
    let file = p.join("plugin.json");
    let exe = p.join("run");
    let mut m = json!({"api":2,"id":"sample","version":"1","executable":"run","commands":{"echo":{"description":"test","arguments":{"number":"integer"}}}});
    fs::write(&file, m.to_string()).unwrap();
    assert_eq!(
        cli(h, &["enable", "sample"])["code"],
        "plugin_api_unsupported"
    );
    m["api"] = json!(1);
    m["executable"] = json!("../run");
    fs::write(&file, m.to_string()).unwrap();
    assert_eq!(cli(h, &["enable", "sample"])["code"], "invalid_plugin");
    m["executable"] = json!("run");
    fs::write(&file, m.to_string()).unwrap();
    // Consume the request before replying so early pipe closure cannot mask malformed output.
    fs::write(&exe, "#!/bin/sh\ncat >/dev/null\necho junk\n").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(cli(h, &["enable", "sample"])["status"], "verified");
    assert_eq!(
        cli(h, &["list"])["data"]["plugins"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(
        cmd(h, &["plugin", "sample", "echo"], r#"{"number":"42"}"#)
            .contains("invalid_plugin_arguments")
    );
    assert_eq!(
        cli(h, &["sample", "echo"])["code"],
        "plugin_invalid_response"
    );
    fs::write(
        &exe,
        "#!/bin/sh\ncat >/dev/null\nhead -c 262145 /dev/zero\n",
    )
    .unwrap();
    assert_eq!(cli(h, &["sample", "echo"])["code"], "plugin_output_limit");
    fs::write(&exe, "#!/bin/sh\necho hidden >&2\nexit 7\n").unwrap();
    assert_eq!(cli(h, &["sample", "echo"])["code"], "plugin_failed");
    m["version"] = json!("2");
    fs::write(&file, m.to_string()).unwrap();
    assert_eq!(cli(h, &["sample", "echo"])["code"], "plugin_disabled");
}

#[test]
fn stalled_plugin_stops_and_host_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let p = h.join(".local/share/bdesk/plugins/text_metrics");
    fs::create_dir_all(&p).unwrap();
    fs::write(
        p.join("plugin.json"),
        include_str!("../examples/text_metrics/plugin.json"),
    )
    .unwrap();
    let exe = p.join("text_metrics");
    fs::write(&exe, "#!/bin/sh\nsleep 45\n").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(cli(h, &["enable", "text_metrics"])["status"], "verified");
    let start = std::time::Instant::now();
    let response = cmd(
        h,
        &["plugin", "text_metrics", "count"],
        &json!({"text":"x".repeat(50000)}).to_string(),
    );
    assert!(response.contains("plugin_timeout"), "{response}");
    assert!(start.elapsed().as_secs() < 30);
    assert_eq!(cli(h, &["list"])["status"], "verified");
}

#[test]
fn helpers_do_not_outlive_the_invocation() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let p = h.join(".local/share/bdesk/plugins/text_metrics");
    fs::create_dir_all(&p).unwrap();
    fs::write(
        p.join("plugin.json"),
        include_str!("../examples/text_metrics/plugin.json"),
    )
    .unwrap();
    let exe = p.join("text_metrics");
    for (reply, expected) in [
        (r#"{"status":"ok","data":true}"#, "verified"),
        (r#"{"status":"error","code":"no_target"}"#, "plugin_error"),
        ("bad", "plugin_invalid_response"),
    ] {
        fs::write(&exe,format!("#!/bin/sh\ncat >/dev/null\n(sleep 0.3; touch escaped) </dev/null >/dev/null 2>&1 &\necho '{reply}'\n")).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(cli(h, &["enable", "text_metrics"])["status"], "verified");
        assert!(
            cmd(h, &["plugin", "text_metrics", "count"], r#"{"text":"hi"}"#).contains(expected)
        );
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!p.join("escaped").exists());
    }
}
#[test]
fn schema_and_target_contract() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let p = h.join(".local/share/bdesk/plugins/sample");
    fs::create_dir_all(&p).unwrap();
    let mut s = json!({"api":1,"id":"sample","version":"1","executable":"run","timeout_seconds":1,"commands":{"echo":{"description":"Example","inputSchema":{"type":"object"}}}});
    let write = |s: &Value| fs::write(p.join("plugin.json"), s.to_string()).unwrap();
    write(&s);
    fs::write(p.join("run"),r#"#!/bin/sh
touch ran
echo '{"status":"error","code":"missing","message":"Provide item","next":"inspect","data":{"count":2}}'
"#).unwrap();
    fs::set_permissions(p.join("run"), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(cli(h, &["enable", "sample"])["status"], "verified");
    assert_eq!(
        cli(h, &["sample", "help"])["data"]["commands"],
        s["commands"]
    );
    let r = cli(h, &["sample", "echo"]);
    assert_eq!(r["next"], "inspect");
    assert_eq!(r["data"]["count"], 2);
    fs::remove_file(p.join("ran")).unwrap();
    s["desktop"] = json!(true);
    write(&s);
    for a in [
        &["plugin", "sample", "echo"][..],
        &["private", "plugin", "sample", "echo"],
        &["personal", "plugin", "sample", "echo"],
    ] {
        assert!(!cmd(h, a, "{}").contains("Provide item"));
        assert!(!p.join("ran").exists());
    }
    s["timeout_seconds"] = json!(121);
    write(&s);
    assert_eq!(cli(h, &["sample", "help"])["code"], "invalid_plugin");
}
