//! Keep only fixed vocabulary and counters. Even invalid Plans can contain private input.
use super::*;
pub(super) fn category(name: &str) -> &'static str {
    let name = name
        .strip_prefix("private_")
        .or_else(|| name.strip_prefix("personal_"))
        .unwrap_or(name);
    let name = name.strip_prefix("app_").unwrap_or(name);
    match name {
        "tools/list" => "catalog",
        "tree" | "web-tree" | "web" | "controls" => "query",
        s if s.starts_with("browser_") => "browser",
        _ => ACTIONS
            .iter()
            .copied()
            .find(|&s| s == name)
            .unwrap_or("other"),
    }
}
const ACTIONS: &[&str] = &[
    "checkout",
    "release",
    "status",
    "health",
    "handback",
    "play",
    "stop",
    "plan",
    "inspect",
    "wait",
    "press",
    "invoke",
    "click",
    "type",
    "paste",
    "keys",
    "browser",
    "screenshot",
    "crop",
    "app",
    "initialize",
    "map",
    "guide",
    "plugin",
    "recipe",
    "read",
    "shortcut",
    "select",
    "choose",
    "insert",
    "append",
    "focus",
    "focused",
    "hover",
    "double-click",
    "right-click",
    "scroll-up",
    "scroll-down",
    "drag",
    "pointer",
    "point",
    "set-value",
    "expand",
    "collapse",
    "options",
    "search",
    "list",
    "launch",
    "launch-electron",
    "window",
    "save",
    "close",
    "observe",
    "reopen",
    "new",
    "chrome",
    "find",
    "key",
];
const ERRORS: &[&str] = &[
    "no_draft",
    "editor_changed",
    "incomplete_scan",
    "input_unverified",
    "stale_reference",
    "checkout_busy",
    "human_takeover",
    "browser_unavailable",
    "application_not_focused",
    "control_disabled",
    "control_unverified",
    "application_missing",
    "focus_unverified",
    "press_unverified",
    "window_not_observed",
    "window_unverified",
    "no_visible_controls",
    "no_control_geometry",
    "private_focus_unverified",
    "private_focus_unavailable",
    "selection_empty",
    "invalid_query",
    "invalid_offset",
    "invalid_gesture",
    "active_window_required",
    "window_required",
    "unsupported_application",
    "launcher_missing",
    "button_missing",
    "stale_control",
    "stale_checkout",
    "busy",
    "in_flight",
    "stopped",
    "handback",
    "human_control",
    "connection_lost",
    "control_not_found",
    "controls_not_ready",
    "ambiguous_control",
    "missing_press",
    "missing_action",
    "window_changed",
    "traversal_limit",
    "plan_timeout",
    "selection_active",
    "handoff",
    "private_only",
    "invalid_plan",
    "invalid_step",
    "invalid_selector",
    "invalid_action_value",
    "invalid_check",
    "invalid_foreground_text",
    "invalid_previous",
    "invalid_search",
    "invalid_shortcut",
    "invalid_text",
    "unexpected_compact",
    "unexpected_keys",
    "unsupported_action",
    "web_first",
    "invalid_command",
    "application_unavailable",
    "focus_changed",
    "ambiguous_window",
    "control_changed",
    "caller_gone",
    "invalid_entry",
    "unsupported_control",
    "not_showing",
    "accessibility_unavailable",
    "no_window",
    "target_changed",
    "unconfirmed",
];

pub(super) fn operation(
    source: &'static str,
    desktop: &'static str,
    op: &str,
    start: Instant,
    reply: &Value,
) -> Value {
    let duration = start.elapsed().as_micros();
    let op = category(op);
    // MCP wraps the same envelope as JSON text. Avoid decoding arbitrary successful tool data.
    let decoded: Option<Value> = if source == "mcp" && (op == "plan" || reply["isError"] == true) {
        reply["content"][0]["text"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
    } else {
        None
    };
    let envelope = decoded.as_ref().unwrap_or(reply);
    let failed = reply["isError"] == true
        || envelope.get("error").is_some()
        || envelope["status"].as_str().is_some_and(|s| s != "verified");
    let outcome = if failed {
        ERRORS
            .iter()
            .copied()
            .find(|&s| envelope["code"] == s)
            .unwrap_or("other")
    } else {
        "ok"
    };
    let data = &envelope["data"];
    let count = ["controls", "items", "windows", "tabs"]
        .iter()
        .find_map(|k| data[*k].as_array().map(Vec::len));
    let image = matches!(op, "screenshot" | "crop")
        || reply["content"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v["type"] == "image"));
    let mut event = json!({"kind":if failed{"error"}else{"operation"},"source":source,"desktop":desktop,
        "operation":op,"outcome":outcome,"duration_us":duration,"bytes":(!image).then(||reply.to_string().len()),"count":count});
    if op == "plan" {
        for key in ["completed", "failed_step", "remaining"] {
            if let Some(n) = data[key].as_u64().filter(|n| *n <= 12) {
                event[key] = json!(n);
            }
        }
        if let Some(action) = data["action"].as_str() {
            event["action"] = json!(category(action));
        }
        for (k, choices) in [
            (
                "stage",
                &[
                    "validation",
                    "before_plan",
                    "resolve",
                    "query",
                    "action",
                    "check",
                ][..],
            ),
            ("effect", &["none", "possible", "dispatched"][..]),
        ] {
            if let Some(s) = choices.iter().find(|&&s| data[k] == s) {
                event[k] = json!(s);
            }
        }
    }
    event
}

pub(super) fn plan_actions(event: &mut Value, body: &str) {
    if let Ok(Value::Array(rows)) = serde_json::from_str(body) {
        event["requested"] = json!(rows.len());
        if rows.len() <= 12 {
            event["actions"] = json!(
                rows.iter()
                    .map(|r| category(r["action"].as_str().unwrap_or("")))
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn ignores_untrusted_values_even_when_validation_fails() {
    let mut e = operation(
        "controller",
        "private",
        "plan",
        Instant::now(),
        &json!({
        "status":"interrupted","code":"sensitive","data":{"completed":"sensitive",
        "stage":"sensitive","effect":"sensitive","action":"sensitive"}}),
    );
    plan_actions(
        &mut e,
        r#"[{"action":"shortcut","keys":"sensitive"},{"action":"sensitive"}]"#,
    );
    assert_eq!(e["requested"], 2);
    assert_eq!(e["actions"], json!(["shortcut", "other"]));
    assert_eq!(e["outcome"], "other");
    assert!(!e.to_string().contains("sensitive"));
    assert!(
        operation("cli", "private", "screenshot", Instant::now(), &json!({}))["bytes"].is_null()
    );
}

#[test]
fn distinguish_editor_failures_from_unknown_errors() {
    for code in [
        "no_draft",
        "editor_changed",
        "incomplete_scan",
        "input_unverified",
    ] {
        let reply = json!({"status":"refused","code":code});
        assert_eq!(
            operation("controller", "private", "observe", Instant::now(), &reply)["outcome"],
            code
        );
    }
}
