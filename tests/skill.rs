//! Test the public help surfaces without a session or a running desktop.
mod support;
use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn routes_are_readable_from_cli_and_both_catalogs() {
    let help = Command::new(support::BIN)
        .arg("--help")
        .output()
        .unwrap()
        .stdout;
    let help = String::from_utf8(help).unwrap();
    for compact in [false, true] {
        let mut cmd = Command::new(support::BIN);
        cmd.arg("mcp");
        if compact {
            cmd.arg("--compact");
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(
                br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
"#,
            )
            .unwrap();
        let output = child.wait_with_output().unwrap();
        let catalog: Value = serde_json::from_slice(
            output
                .stdout
                .trim_ascii()
                .rsplit(|b| *b == b'\n')
                .next()
                .unwrap(),
        )
        .unwrap();
        let tools = catalog["result"]["tools"].as_array().unwrap();
        for (tool, topic) in [
            ("health", "SKILL.md"),
            ("private_app", "references/plans.md"),
            ("personal_app", "references/desktop.md"),
            ("guide", "references/guides-and-maps.md"),
            ("map", "references/guides-and-maps.md"),
            ("recipe", "references/recipes.md"),
            ("plugin_list", "references/plugins.md"),
            (
                if compact {
                    "private_browser"
                } else {
                    "browser_call"
                },
                "references/browser.md",
            ),
        ] {
            assert!(help.contains(topic), "{topic} missing from CLI");
            let desc = tools.iter().find(|t| t["name"] == tool).unwrap()["description"]
                .as_str()
                .unwrap();
            assert!(desc.contains(topic), "{tool} missing {topic}");
        }
    }
}

#[test]
fn point_failed_operations_to_help_without_echoing_input() {
    let home = tempfile::tempdir().unwrap();
    for (args, topic) in [
        (&["recipe", "describe", "missing"][..], "recipes"),
        (&["guide", "show", "missing"], "guides-and-maps"),
        (&["private", "app", "plan", "missing"], "plans"),
        (&["browser", "observe", "missing"], "browser"),
        (&["plugin", "describe", "missing"], "plugins"),
    ] {
        let r = Command::new(support::BIN)
            .env_clear()
            .env("HOME", home.path())
            .args(args)
            .output()
            .unwrap();
        let value: Value = serde_json::from_slice(&r.stdout).unwrap();
        assert_eq!(value["skill"], format!("references/{topic}.md"));
    }
}

#[test]
fn empty_recipe_search_points_to_authoring_without_changing_successful_actions() {
    let home = tempfile::tempdir().unwrap();
    let invoke = |args: &[&str]| -> Value {
        let result = Command::new(support::BIN)
            .env_clear()
            .env("HOME", home.path())
            .args(args)
            .output()
            .unwrap();
        serde_json::from_slice(&result.stdout).unwrap()
    };
    assert_eq!(
        invoke(&["recipe", "list", "example"])["data"]["skill"],
        "references/recipes.md"
    );
    assert!(invoke(&["version"]).get("skill").is_none());
}

#[test]
fn successful_discovery_points_to_the_topic_on_cli_and_mcp() {
    use serde_json::json;
    let home = tempfile::tempdir().unwrap();
    let command = || {
        let mut c = Command::new(support::BIN);
        c.env_clear().env("HOME", home.path());
        c
    };
    for (cli, name, args, topic) in [
        (
            &["map", "info", "org.example.Test"][..],
            "map",
            json!({"action":"info","id":"org.example.Test"}),
            "guides-and-maps",
        ),
        (
            &["guide", "search", "sample"],
            "guide",
            json!({"action":"search","query":"sample"}),
            "guides-and-maps",
        ),
        (
            &["recipe", "list"],
            "recipe",
            json!({"action":"list"}),
            "recipes",
        ),
        (&["plugin", "list"], "plugin_list", json!({}), "plugins"),
    ] {
        let expected = format!("references/{topic}.md");
        let result: Value =
            serde_json::from_slice(&command().args(cli).output().unwrap().stdout).unwrap();
        assert_eq!(result["status"], "verified");
        assert_eq!(result["data"]["skill"], expected);
        for compact in [false, true] {
            let mut cmd = command();
            cmd.arg("mcp");
            if compact {
                cmd.arg("--compact");
            }
            let mut proc = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut input = proc.stdin.take().unwrap();
            for request in [
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":args}}),
            ] {
                writeln!(input, "{request}").unwrap();
            }
            drop(input);
            let out = proc.wait_with_output().unwrap();
            let reply: Value = serde_json::from_slice(
                out.stdout
                    .trim_ascii()
                    .rsplit(|b| *b == b'\n')
                    .next()
                    .unwrap(),
            )
            .unwrap();
            let body: Value =
                serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap())
                    .unwrap();
            assert_eq!(body["data"]["skill"], expected, "{name}");
        }
    }
}

#[test]
fn document_read_example_selects_the_matching_live_entry() {
    let skill = include_str!("../packaging/skills/bdesk/SKILL.md");
    let pair = skill
        .split("```json\n")
        .filter_map(|s| serde_json::from_str::<Vec<Value>>(s.split("```").next()?).ok())
        .find(|v| v.len() == 2 && v[0]["role"] == "tab")
        .expect("document example");
    assert_eq!(pair[0]["action"], "press");
    assert_eq!(pair[1]["action"], "read");
    assert_eq!(pair[1]["role"], "entry");
    assert!(pair[0]["name"].is_string());
    assert_eq!(pair[0]["name"], pair[1]["name"]);
}

#[test]
fn document_discovery_covers_both_editor_roles() {
    let docs = include_str!("../docs/native-controls.md");
    for role in ["entry", "text"] {
        assert!(docs.contains(&format!("app controls APP_REF {role}")));
    }
}
