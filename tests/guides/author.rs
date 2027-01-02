use super::*;

#[test]
fn help_example_is_a_working_save_request() {
    let dir = tempfile::tempdir().unwrap();
    for args in [&["guide", "--help"][..], &["--help"]] {
        let help = run(dir.path(), args, "");
        let example = help
            .lines()
            .find(|s| s.starts_with("{\"subject\":"))
            .expect("JSON example");
        let saved: Value =
            serde_json::from_str(&run(dir.path(), &["guide", "save"], example)).unwrap();
        assert_eq!(saved["status"], "verified");
    }
}

#[test]
fn lists_are_readable_by_existing_clients() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let mut g = guide("Find sample");
    g["instructions"] = json!(["Open the menu", "Choose Find"]);
    let saved = cli(h, &["guide", "save"], g.clone());
    assert_eq!(saved["status"], "verified", "{saved}");
    let id = saved["data"]["id"].as_str().unwrap();
    assert_eq!(
        mcp(h, true, json!({"action":"show","id":id}))["data"]["instructions"],
        "Open the menu\nChoose Find"
    );
    g["instructions"] = json!(["Open Find", "Enter <query>"]);
    for compact in [false, true] {
        let update = mcp(h, compact, json!({"action":"update","id":id,"content":g}));
        assert_eq!(update["status"], "verified", "{update}");
        assert_eq!(
            cli(h, &["guide", "show", id], Value::Null)["data"]["instructions"],
            "Open Find\nEnter <query>"
        );
    }
}

#[test]
fn refusals_identify_the_field_without_echoing_input() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let mut g = guide("private-marker");
    g["goal"] = g.as_object_mut().unwrap().remove("title").unwrap();
    g["instructions"] = json!(["First", "Next"]);
    let r = cli(h, &["guide", "save"], g);
    assert_eq!(r["code"], "invalid_guide");
    assert!(!r.to_string().contains("private-marker"));
    assert!(r["next"].as_str().unwrap().contains("title"), "{r}");
    for (field, value) in [
        ("instructions", json!([])),
        ("instructions", json!(["first", " "])),
        ("instructions", json!([false])),
        ("instructions", json!(false)),
        ("verify", json!(" ")),
        ("title", json!(23)),
        ("subject", json!({"type":"application"})),
        ("plan", json!([])),
        ("after", json!(7)),
    ] {
        let mut g = guide("private-marker");
        g[field] = value;
        let r = mcp(h, true, json!({"action":"save","content":g}));
        assert_eq!(r["code"], "invalid_guide", "{r}");
        assert!(r["next"].as_str().unwrap().contains(field), "{field} {r}");
        assert!(!r.to_string().contains("private-marker"));
    }
    assert_eq!(cli(h, &["guide", "list"], Value::Null)["data"]["total"], 0);
}

#[test]
fn valid_list_does_not_hide_an_invalid_verification_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut g = guide("Sample");
    g["instructions"] = json!(["Step one"]);
    g["verify"] = json!(false);
    let r = cli(dir.path(), &["guide", "save"], g);
    assert!(r["next"].as_str().unwrap().contains("verify"), "{r}");
}

#[test]
fn explain_control_characters_in_app_ids() {
    let dir = tempfile::tempdir().unwrap();
    let mut g = guide("Example");
    g["subject"] = json!({"type":"application","id":"org.example.\nFiles"});
    let r = cli(dir.path(), &["guide", "save"], g);
    assert!(
        r["next"].as_str().unwrap().contains("control characters"),
        "{r}"
    );
}

#[test]
fn catalog_requires_nonblank_instruction_steps() {
    let dir = tempfile::tempdir().unwrap();
    let request = [
        json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","method":"tools/list","id":2}),
    ]
    .iter()
    .map(|v| format!("{v}\n"))
    .collect::<String>();
    for args in [&["mcp"][..], &["mcp", "--compact"]] {
        let output = run(dir.path(), args, &request);
        let result: Value = serde_json::from_str(output.lines().last().unwrap()).unwrap();
        let guide = result["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "guide")
            .unwrap();
        let schema = &guide["inputSchema"]["properties"]["content"]["properties"]["instructions"];
        let array = schema["anyOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["type"] == "array")
            .unwrap();
        assert_eq!(array["items"]["pattern"], r"\S");
    }
}

#[test]
fn usability_guide_routes_match_desktop_support() {
    let dir = tempfile::tempdir().unwrap();
    for (action, both) in [
        (json!({"action":"shortcut","keys":"Ctrl+F"}), false),
        (json!({"action":"press","name":"Find"}), true),
    ] {
        let mut g = guide(if both { "Portable" } else { "Private" });
        g["plan"] = json!([action]);
        let saved = cli(dir.path(), &["guide", "save"], g);
        let id = saved["data"]["id"].as_str().unwrap();
        let shown = cli(dir.path(), &["guide", "show", id], Value::Null);
        let help = shown["data"]["guidance"].as_str().unwrap();
        assert!(help.contains("private_app"));
        assert_eq!(help.contains("personal_app"), both);
        assert_eq!(help.contains("personal app plan"), both);
    }
}
