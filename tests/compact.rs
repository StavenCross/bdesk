//! Compare the two public catalogs without using a desktop or paired browser.
mod support;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::Write,
    process::{Command, Stdio},
};

fn catalog(compact: bool, calls: &[(&str, Value)]) -> Vec<Value> {
    let home = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(support::BIN);
    cmd.arg("mcp");
    if compact {
        cmd.arg("--compact");
    }
    let mut child = cmd
        .env_clear()
        .env("HOME", home.path())
        .env("XDG_RUNTIME_DIR", home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for request in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    ] {
        writeln!(input, "{request}").unwrap();
    }
    for (i, (name, args)) in calls.iter().enumerate() {
        let request = json!({"jsonrpc":"2.0","id":i+3,"method":"tools/call","params":{"name":name,"arguments":args}});
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "MCP launch failed");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn compact_catalog_preserves_targets_and_validates_each_action() {
    let legacy = catalog(
        false,
        &[
            ("private_checkout", json!({})),
            ("private_browser_observe", json!({"ref":"test"})),
            ("personal_status", json!({})),
        ],
    );
    let compact = catalog(
        true,
        &[
            ("private_desktop", json!({"action":"checkout"})),
            ("private_browser", json!({"action":"observe","ref":"test"})),
            ("personal_desktop", json!({"action":"status"})),
            (
                "private_browser",
                json!({"action":"attach","url":"https://example.com/"}),
            ),
            ("personal_desktop", json!({"action":"chrome"})),
            (
                "private_desktop",
                json!({"action":"checkout","ref":"unexpected"}),
            ),
            (
                "personal_browser",
                json!({"action":"fill","field":"missing-ref","text":"test"}),
            ),
            ("private_desktop", json!({"action":"app","target":"editor"})),
            ("private_desktop", json!({})),
        ],
    );
    assert_eq!(compact.len(), 11);
    assert_eq!(legacy[2..], compact[2..5]);
    for reply in &compact[5..] {
        assert_eq!(reply["error"]["code"], -32602);
    }
    let tools = &compact[1]["result"]["tools"];
    let old = &legacy[1]["result"]["tools"];
    assert!(tools.to_string().len() * 2 < old.to_string().len());
    let mut names = BTreeSet::new();
    for tool in tools.as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        let schema = &tool["inputSchema"];
        if name == "map" {
            assert!(old.as_array().unwrap().contains(tool));
            assert!(names.insert(name.to_owned()));
        } else if let Some(actions) = schema["properties"]["action"]["enum"].as_array() {
            assert_eq!(schema["required"], json!(["action"]));
            let prefix = match name {
                "private_desktop" => "private",
                "personal_desktop" => "personal",
                "private_browser" => "private_browser",
                "personal_browser" => "browser",
                _ => panic!("unknown action group"),
            };
            for action in actions {
                let op = action.as_str().unwrap();
                let id = format!("{prefix}_{op}");
                let original = old
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|t| t["name"] == id)
                    .unwrap();
                for arg in original["inputSchema"]["properties"]
                    .as_object()
                    .unwrap()
                    .keys()
                {
                    assert_eq!(
                        schema["properties"][arg]["type"],
                        original["inputSchema"]["properties"][arg]["type"]
                    );
                }
                assert!(names.insert(id));
            }
        } else {
            assert!(names.insert(name.to_owned()));
        }
    }
    assert_eq!(
        names,
        old.as_array()
            .unwrap()
            .iter()
            .map(|v| v["name"].as_str().unwrap().to_owned())
            .collect()
    );
}

#[test]
fn chooser_can_use_the_owners_selection_without_an_address() {
    let old = catalog(false, &[("browser_attach", json!({}))]);
    let grouped = catalog(
        true,
        &[
            ("personal_browser", json!({"action":"attach"})),
            ("private_browser", json!({"action":"attach"})),
            ("personal_browser", json!({"action":"attach","url":""})),
        ],
    );
    let tools = old[1]["result"]["tools"].as_array().unwrap();
    let attach = tools
        .iter()
        .find(|t| t["name"] == "browser_attach")
        .unwrap();
    assert_eq!(attach["inputSchema"]["required"], json!([]));
    assert_eq!(old[2], grouped[2]);
    let answer: Value =
        serde_json::from_str(old[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(answer["code"], "session_required");
    for refused in &grouped[3..] {
        assert_eq!(refused["error"]["code"], -32602);
    }
    let out = Command::new(support::BIN)
        .args(["browser", "attach", "--pick"])
        .env_clear()
        .output()
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["code"],
        "session_required"
    );
}

#[test]
fn profile_discovery_and_selection_are_available_in_both_catalogs() {
    for compact in [true, false] {
        let responses = catalog(compact, &[]);
        let tools = responses[1]["result"]["tools"].as_array().unwrap();
        for scope in ["private", "personal"] {
            for op in ["windows", "select", "reload_extension"] {
                let name = if compact {
                    format!("{scope}_browser")
                } else if scope == "private" {
                    format!("private_browser_{op}")
                } else {
                    format!("browser_{op}")
                };
                let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
                if compact {
                    assert!(
                        tool["inputSchema"]["properties"]["action"]["enum"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|action| action == op)
                    );
                }
                if op == "select" {
                    assert_eq!(
                        tool["inputSchema"]["properties"]["target"]["type"],
                        "string"
                    );
                }
            }
        }
    }
}

#[test]
fn app_actions_cannot_supply_implicit_empty_edits() {
    let replies = catalog(
        true,
        &[
            ("private_app", json!({"action":"type","target":"populated"})),
            (
                "personal_app",
                json!({"action":"type","target":"populated"}),
            ),
        ],
    );
    for response in &replies[2..] {
        let value: Value =
            serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(value["code"], "invalid_command");
    }
}

#[test]
fn extension_reload_uses_the_session_and_takes_no_payload() {
    for prefix in [vec!["browser"], vec!["private", "browser"]] {
        let run = |extra: &[&str]| {
            let out = Command::new(support::BIN)
                .args(&prefix)
                .arg("reload-extension")
                .args(extra)
                .env_clear()
                .output()
                .unwrap();
            serde_json::from_slice::<Value>(&out.stdout).unwrap()["code"].clone()
        };
        assert_eq!(
            run(&[]),
            if prefix.len() == 1 {
                "session_required"
            } else {
                "login_runtime_required"
            }
        );
        assert_eq!(run(&["anything"]), "invalid_command");
    }
}

#[test]
fn native_page_tools_use_the_two_existing_browser_groups() {
    let replies = catalog(true, &[]);
    let tools = replies[1]["result"]["tools"].as_array().unwrap();
    for name in ["private_browser", "personal_browser"] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        let props = &tool["inputSchema"]["properties"];
        assert_eq!(props["arguments"]["type"], "object");
        for action in ["tools", "describe", "call"] {
            assert!(
                props["action"]["enum"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(action))
            );
        }
    }
}

#[test]
fn numeric_value_only_belongs_to_explicit_set_value() {
    for name in ["private_app", "personal_app"] {
        let replies = catalog(
            true,
            &[
                (
                    name,
                    json!({"action":"set-value","target":"synthetic","value":"0.25"}),
                ),
                (name, json!({"action":"set-value","target":"synthetic"})),
                (
                    name,
                    json!({"action":"choose","target":"synthetic","value":"1"}),
                ),
            ],
        );
        assert!(replies[2].get("result").is_some());
        for row in &replies[3..] {
            assert_eq!(row["error"]["code"], -32602);
        }
    }
}

#[path = "compact/edits.rs"]
mod edits;
#[path = "compact/recipe.rs"]
mod recipe;
