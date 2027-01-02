use super::*;
pub(super) fn hint(code: &str) -> &'static str {
    match code {
        "invalid_plan" => "Send a JSON array of 1 to 12 steps.",
        "invalid_step" => "Check field names and types. Each step needs a string action.",
        "invalid_action_value" => {
            "Only invoke takes value. Supply the exact advertised action name."
        }
        "unsupported_action" => {
            "Use controls, web, wait, type, insert, append, keys, paste, press, invoke, hover, click, double-click, right-click, scroll-up, scroll-down, focus, inspect, read, choose, expand, collapse or private shortcut."
        }
        "web_first" => "Use web once as the first query. Later steps inherit that surface.",
        "invalid_search" => {
            "Use nonempty search on controls, web or wait instead of an exact name."
        }
        "active_window_required" => {
            "Check focus. For embedded documents start the plan with a web query."
        }
        "invalid_check" => "Use check with an exact role or name after input only.",
        "invalid_previous" => {
            "Use target previous only immediately after a unique controls, web or wait result, without other filters."
        }
        "invalid_selector" => {
            "Supply a specific role or exact name. Use controls to discover them."
        }
        "invalid_foreground_text" => {
            "Use text alone without a selector. keys accepts 1–1024 printable US ASCII characters. paste replaces clipboard with nonempty UTF-8."
        }
        "invalid_text" => {
            "Provide text without NUL for type, insert or append only. Only type can clear with empty text."
        }
        "unexpected_keys" | "invalid_shortcut" => {
            "Use keys only on a shortcut, e.g. Ctrl+F, without selectors."
        }
        "unexpected_compact" => "Only controls, web and wait accept compact.",
        "private_only" => "Shortcuts require the Agent Desktop. Use a native control here.",
        "ambiguous_control" => {
            "Several controls matched. Narrow role and name or inspect controls and use a single reference outside the plan."
        }
        "incomplete_scan" => "The scan was partial.",
        "control_not_found" | "controls_not_ready" => {
            "Check controls for exact role and name. Wait requires enabled controls. Use check for a visible result."
        }
        "control_disabled" => "Wait for the control to become enabled.",
        "window_changed" | "application_not_focused" | "stale_control" => {
            "Observe the focused window and resolve fresh controls before continuing."
        }
        "handoff" => "Review changes made during human control before sending another plan.",
        "selection_active" => {
            "Inspect the selection. Clear it or use type to replace the entire entry."
        }
        "caller_gone" | "stale_checkout" => {
            "Check desktop ownership and inspect changes before continuing."
        }
        "plan_timeout" => "Inspect the current state and send a shorter sequence.",
        "invalid_entry" => crate::guidance::INVALID_ENTRY,
        "actions" | "actions_unavailable" | "ambiguous_action" => {
            "Inspect a fresh control and use a unique listed action."
        }
        "missing_press" => crate::guidance::MISSING_PRESS,
        "no_control_geometry" => crate::guidance::NO_GEOMETRY,
        _ => "Inspect current controls and available actions before continuing.",
    }
}
pub(super) fn recovery(
    i: usize,
    step: &Step,
    stage: &str,
    (status, code): (&str, &str),
    web: bool,
    offset: Option<&str>,
) -> Value {
    // These refusals happen before DoAction or the first pointer event.
    // A later refusal in a compound operation need not mean zero input.
    let preflight = status == "refused"
        && matches!(
            (step.action.as_str(), code),
            (
                "press",
                "missing_press" | "actions" | "actions_unavailable" | "ambiguous_action"
            ) | (
                "invoke",
                "actions"
                    | "actions_unavailable"
                    | "actions_changed"
                    | "missing_action"
                    | "ambiguous_action"
                    | "inspect_required"
            ) | (
                "click" | "double-click" | "right-click" | "hover" | "scroll-up" | "scroll-down",
                "no_control_geometry"
            )
        );

    let effect = match stage {
        "check" => "dispatched",
        "action" if step.input() && !preflight => "possible",
        _ => "none",
    };
    let mut next = hint(code).to_string();
    if effect != "none" {
        next.insert_str(0, "Do not repeat this input until you verify its effect. ");
    }
    let previous = step.target.is_some();
    if previous && effect == "none" {
        next.push_str(" Replace previous with an exact selector or include a fresh query.")
    }
    if web {
        next.push_str(
            " Start the resumed Plan with a fresh web query. Do not replay completed steps.",
        );
    }
    let offset = offset.filter(|_| code == "incomplete_scan");
    if code == "incomplete_scan" {
        let query = if web { "web" } else { "controls" };
        let advice = if let Some(offset) = offset {
            format!(
                "Check the first page of app {query} outside the Plan with the same filters, then use --offset {offset} (MCP offset) if still current. Compare pages before choosing a fresh reference."
            )
        } else {
            format!(
                "Start at the first page of app {query} with the same filters. Unlike wait, this includes disabled controls. Follow the new offsets or narrow the list in the application. Do not assume a single visible match is unique."
            )
        };
        next.push(' ');
        next.push_str(&advice);
    }
    let mut result = json!({"status":"interrupted","completed":i,"failed_step":i+1,"action":step.action,
        "stage":stage,"reason":code,"effect":effect,"next":next,
        "retry_from":(effect=="none").then_some(i+1)});
    if let Some(offset) = offset {
        result["next_offset"] = json!(offset);
    }
    result
}

pub(super) fn may_attach(code: &str) -> bool {
    matches!(
        code,
        "control_not_found"
            | "controls_not_ready"
            | "ambiguous_control"
            | "control_disabled"
            | "missing_action"
            | "missing_press"
            | "incomplete_scan"
            | "traversal_limit"
    )
}

#[test]
fn usability_invoke_only_retries_before_dispatch() {
    let steps = super::parse(
        r#"[{"action":"invoke","name":"Apply","value":"press"}]"#,
        false,
    )
    .ok()
    .unwrap();
    for code in ["actions", "actions_unavailable", "actions_changed"] {
        let report = |stage, status| recovery(0, &steps[0], stage, (status, code), false, None);
        let refused = report("action", "refused");
        assert_eq!(refused["effect"], "none");
        assert_eq!(refused["retry_from"], 1);
        assert_eq!(report("action", "unknown")["effect"], "possible");
        assert_eq!(report("check", "refused")["effect"], "dispatched");
    }
}

#[test]
fn usability_invalid_entry_explains_payload_limits() {
    let hint = hint("invalid_entry");
    assert!(hint.contains("65,536") && hint.contains("NUL"));
}
