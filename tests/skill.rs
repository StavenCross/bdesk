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
