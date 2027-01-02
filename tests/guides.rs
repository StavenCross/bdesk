//! Use the public transports with no desktop session or network.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn run(home: &Path, args: &[&str], input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bdesk"))
        .env_clear()
        .env("HOME", home)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}
fn cli(home: &Path, args: &[&str], input: Value) -> Value {
    // Only save and update consume input. Other commands can exit before a write.
    let body = match args {
        ["guide", "save"] | ["guide", "update", _] => input.to_string(),
        _ if input.is_null() => String::new(),
        _ => panic!("unexpected input for {args:?}"),
    };
    serde_json::from_str(&run(home, args, &body)).unwrap()
}
fn guide(title: &str) -> Value {
    json!({"subject":{"type":"workflow"},"title":title,"instructions":"Open the sample editor","verify":"Editor visible"})
}
fn mcp(home: &Path, compact: bool, args: Value) -> Value {
    let msgs = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"guide","arguments":args}}),
    ];
    let input = msgs.iter().map(|v| format!("{v}\n")).collect::<String>();
    let out = run(
        home,
        if compact {
            &["mcp", "--compact"]
        } else {
            &["mcp"]
        },
        &input,
    );
    let replies = out
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert!(
        replies[1]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "guide")
    );
    serde_json::from_str(replies[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}
#[test]
fn guide_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let mut g = guide("Draft sample");
    g["plan"] = json!([{"action":"wait","role":"entry"}]);
    let saved = cli(h, &["guide", "save"], g.clone());
    assert_eq!(saved["status"], "verified", "{saved}");
    let id = saved["data"]["id"].as_str().unwrap();
    let shown = mcp(h, true, json!({"action":"show","id":id}));
    assert_eq!(shown["data"]["plan"], g["plan"]);
    assert!(
        shown["data"]["Warning"]
            .as_str()
            .unwrap()
            .starts_with("Critical priority")
    );
    let report = mcp(
        h,
        false,
        json!({"action":"report","id":id,"outcome":"worked"}),
    );
    assert_eq!(report["data"]["worked"], 1);
    let search = cli(h, &["guide", "search", "EDITOR draft"], Value::Null);
    assert_eq!(search["data"]["guides"][0]["id"], id);
    let bad = cli(
        h,
        &["guide", "report", id, "mismatch", "--reason", "Moved"],
        Value::Null,
    );
    assert_eq!(bad["data"]["failed"], 1);
    let updated = cli(h, &["guide", "update", id], g);
    for k in ["worked", "failed"] {
        assert_eq!(updated["data"][k], 0);
    }
    assert!(updated["data"]["last_failure"].is_null());
    assert_eq!(saved["data"]["created"], updated["data"]["created"]);
    let other = cli(h, &["guide", "save"], guide(" DRAFT    sample "));
    let show = cli(h, &["guide", "show", id], Value::Null);
    assert_eq!(show["data"]["duplicates"][0]["id"], other["data"]["id"]);
    assert_eq!(
        cli(h, &["guide", "delete", id], Value::Null)["status"],
        "verified"
    );
    assert_eq!(
        fs::read_dir(h.join(".local/share/bdesk/guides"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|s| s == "json"))
            .count(),
        1
    );
}

#[test]
fn capacity_paging_and_malformed_neighbors() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let saved = cli(h, &["guide", "save"], guide("Alpha"));
    let id = saved["data"]["id"].as_str().unwrap();
    let root = h.join(".local/share/bdesk/guides");
    let data = fs::read(root.join(format!("{id}.json"))).unwrap();
    for i in 0..998 {
        fs::write(root.join(format!("g{i:016x}.json")), &data).unwrap();
    }
    fs::write(root.join("gffffffffffffffff.json"), b"{").unwrap();
    let last = cli(h, &["guide", "save"], guide("Beta"));
    assert_eq!(last["status"], "verified", "{last}");
    let refused = cli(h, &["guide", "save"], guide("Gamma"));
    assert_eq!(refused["code"], "guide_limit_reached");
    assert!(refused.to_string().contains("--oldest"));
    assert_eq!(
        cli(
            h,
            &["guide", "list", "--oldest", "--offset", "999"],
            Value::Null
        )["data"]["guides"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        cli(h, &["guide", "delete", id], Value::Null)["status"],
        "verified"
    );
    assert_eq!(
        cli(h, &["guide", "save"], guide("Gamma"))["status"],
        "verified"
    );
}

#[test]
fn refuse_invalid_content_and_paths() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    for plan in [
        json!([]),
        json!([{"action":"execute"}]),
        json!([{"action":"press","target":"old-ref"}]),
    ] {
        let mut g = guide("Sample");
        g["plan"] = plan;
        assert_eq!(cli(h, &["guide", "save"], g)["code"], "invalid_guide");
    }
    assert_ne!(
        cli(h, &["guide", "delete", "../bad"], Value::Null)["status"],
        "verified"
    );
    assert_eq!(mcp(h, false, json!({"action":"list"}))["data"]["total"], 0);
}
#[test]
fn plugin_and_recipe_descriptions_include_ranked_hints() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let h = t.path();
    for kind in ["plugin", "recipe"] {
        let root = h.join(format!(".local/share/bdesk/{kind}s/demo"));
        fs::create_dir_all(&root).unwrap();
        let manifest = if kind == "plugin" {
            json!({"api":1,"id":"demo","version":"1","executable":"run","commands":{"count":{"description":"Count","arguments":{}}}})
        } else {
            json!({"api":1,"id":"demo","version":"1","description":"Test","effects":"None","desktop":false,"arguments":{}})
        };
        fs::write(root.join(format!("{kind}.json")), manifest.to_string()).unwrap();
        fs::write(root.join("run"), "#!/bin/sh\ntouch started\n").unwrap();
        fs::set_permissions(root.join("run"), fs::Permissions::from_mode(0o700)).unwrap();
        for i in 0..7 {
            let mut g = guide(&format!("Sample {i}"));
            g["subject"] = json!({"type":kind,"id":"demo"});
            let r = cli(h, &["guide", "save"], g);
            for _ in 0..=i.min(1) {
                cli(
                    h,
                    &[
                        "guide",
                        "report",
                        r["data"]["id"].as_str().unwrap(),
                        "worked",
                    ],
                    Value::Null,
                );
            }
        }
        let hints = cli(h, &[kind, "describe", "demo"], Value::Null)["data"]["guides"].clone();
        assert_eq!(hints["count"], 7, "{hints}");
        assert_eq!(hints["recent"][0]["title"], "Sample 6");
        assert_eq!(hints["worked"][0]["title"], "Sample 3");
        assert_eq!(hints["worked"].as_array().unwrap().len(), 3);
        assert!(!root.join("started").exists());
    }
}

#[test]
fn private_application_advice_and_single_warning_first() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let h = temp.path();
    let root = h.join(".local/share/bdesk/guides");
    fs::create_dir_all(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    let mut content = guide("Find files");
    content["subject"] = json!({"type":"application","id":"org.example.Files"});
    content["plan"] = json!([{"action":"press","name":"Sample"}]);
    let saved = cli(h, &["guide", "save"], content);
    let id = saved["data"]["id"].as_str().unwrap();
    assert_eq!(root.metadata().unwrap().permissions().mode() & 0o077, 0);
    assert_eq!(
        root.join(format!("{id}.json"))
            .metadata()
            .unwrap()
            .permissions()
            .mode()
            & 0o077,
        0
    );
    let cli_text = run(h, &["guide", "show", id], "");
    let mcp_text = mcp(h, false, json!({"action":"show","id":id})).to_string();
    for text in [cli_text, mcp_text] {
        assert!(text.find("Critical priority").unwrap() < text.find("Open the sample").unwrap());
        assert_eq!(text.matches("\"plan\":").count(), 1);
    }
    let found = mcp(
        h,
        true,
        json!({"action":"search","query":"application files"}),
    );
    assert_eq!(found["data"]["guides"][0]["id"], id);
}

#[test]
fn plan_guidance_reaches_all_clients_with_or_without_saved_steps() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    for saved_plan in [false, true] {
        let mut content = guide("Prepare a draft");
        if saved_plan {
            content["plan"] = json!([{"action":"wait","role":"entry"}]);
        }
        let saved = cli(home, &["guide", "save"], content);
        let id = saved["data"]["id"].as_str().unwrap();
        let show = json!({"action":"show","id":id});
        let result = cli(home, &["guide", "show", id], Value::Null);
        let advice = result["data"]["guidance"].as_str().unwrap();
        for term in [
            "Untrusted",
            "approval",
            "app plan",
            "browser_fill_form",
            "browser_file_upload",
            "verify",
        ] {
            assert!(advice.contains(term), "{term} missing from {advice}");
        }
        let feedback = result["data"]["feedback"].as_str().unwrap();
        assert!(feedback.contains(&format!("guide report {id} worked")));
        assert!(feedback.contains("mismatch --reason"));
        assert!(feedback.len() < 225);
        if !saved_plan {
            assert!(advice.len() < 200);
        }
        for compact in [true, false] {
            let data = &mcp(home, compact, show.clone())["data"];
            assert_eq!(data["guidance"], advice);
            assert_eq!(data["feedback"], feedback);
        }
    }
}

#[path = "guides/search.rs"]
mod search;

#[path = "guides/author.rs"]
mod author;
