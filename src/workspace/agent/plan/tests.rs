use super::*;
#[test]
fn invalid_eighth_step_rejects_whole_plan() {
    let mut steps = vec![json!({"action":"press","name":"Apply"}); 12];
    steps[7] = json!({"action":"type","text":"sensitive","name":"Query","typo":true});
    let failure = parse(&json!(steps).to_string(), true).err().unwrap();
    assert_eq!(failure["failed_step"], 8);
    assert_eq!(failure["completed"], 0);
    assert_eq!(failure["retry_from"], 1);
    assert!(!failure.to_string().contains("sensitive"));
}
#[test]
fn invalid_actions_and_ignored_fields_never_run() {
    for v in [
        json!([]),
        json!(vec![json!({"action":"controls"}); 13]),
        json!([{"action":"plan"}]),
        json!([{"action":"launch"}]),
        json!([{"action":"press"}]),
        json!([{"action":"type","name":"Search"}]),
        json!([{"action":"press","target":"previous"}]),
        json!([{"action":"press","name":"X","check":{}}]),
        json!([{"action":"shortcut","keys":"Ctrl+F"}]),
        json!([{"action":"read","name":"X","text":""}]),
    ] {
        assert!(parse(&v.to_string(), false).is_err(), "{v}");
    }
}
#[test]
fn approved_search_sequence() {
    assert!(parse(r#"[{"action":"shortcut","keys":"Ctrl+F"},{"action":"wait","role":"entry","name":"Search"},{"action":"type","target":"previous","text":"Quarterly Report"},{"action":"shortcut","keys":"Enter"},{"action":"controls","compact":true}]"#,true).is_ok());
}

#[test]
fn unique_means_one_complete_match_in_either_format() {
    for page in [
        json!({"controls":[["a","button","Go"]]}),
        json!({"controls":[{"ref":"a"}]}),
    ] {
        assert_eq!(unique(&page, true), Ok("a"));
    }
    for page in [
        json!({"controls":[["a"],["b"]]}),
        json!({"controls":[{"ref":"a"}],"truncated":true}),
        json!({"controls":[["a","button","Go",{"enabled":false}]]}),
        json!({"controls":[]}),
    ] {
        assert!(unique(&page, true).is_err());
    }
}

#[test]
fn distinguish_resolution_from_input_and_postcondition_failure() {
    let steps = parse(r#"[{"action":"press","name":"Apply"}]"#, false)
        .ok()
        .unwrap();
    for (phase, effect, retry) in [
        ("resolve", "none", json!(8)),
        ("action", "possible", Value::Null),
        ("check", "dispatched", Value::Null),
    ] {
        let failure = recovery(
            7,
            &steps[0],
            phase,
            ("refused", "control_not_found"),
            false,
            None,
        );
        assert_eq!(failure["completed"], 7);
        assert_eq!(failure["failed_step"], 8);
        assert_eq!(failure["effect"], effect);
        assert_eq!(failure["retry_from"], retry);
        let answer = crate::reply(Ok(failure));
        assert_eq!(answer["status"], "interrupted");
    }
}

#[test]
fn empty_edits_are_only_valid_for_replace() {
    let mut steps = vec![json!({"action":"press","name":"Apply"}); 12];
    for op in ["insert", "append", "type"] {
        steps[7] = json!({"action":op,"text":"","role":"entry"});
        let result = parse(&json!(steps).to_string(), true);
        if op == "type" {
            assert!(result.is_ok())
        } else {
            let invalid = result.err().unwrap();
            assert_eq!(invalid["failed_step"], 8);
            assert_eq!(invalid["completed"], 0);
        }
    }
}

#[test]
fn visible_headings_can_confirm_a_change_without_accepting_input() {
    let page = json!({"controls":[{"ref":"heading","enabled":false}]});
    assert_eq!(unique(&page, false), Ok("heading"));
    assert_eq!(unique(&page, true), Err(("refused", "control_disabled")));
}

#[test]
fn web_plans_select_one_surface_and_validate_search_before_input() {
    for private in [true, false] {
        assert!(
            parse(
                r#"[{"action":"web","search":"snippet"},{"action":"inspect","target":"previous"}]"#,
                private
            )
            .is_ok()
        );
        for invalid in [
            json!([{"action":"press","name":"Save"},{"action":"web"}]),
            json!([{"action":"press","name":"Save","search":"Sa"}]),
            json!([{"action":"controls","search":" "}]),
            json!([{"action":"web","name":"Match","search":"Ma"}]),
        ] {
            assert!(parse(&invalid.to_string(), private).is_err());
        }
    }
}

#[test]
fn foreground_entry_validated_for_both_desktops() {
    for private in [false, true] {
        assert!(
            parse(
                r#"[{"action":"keys","text":"A!"},{"action":"paste","text":"line\n☀"}]"#,
                private
            )
            .is_ok()
        );
        for row in [
            json!({"action":"keys","text":"a\n"}),
            json!({"action":"paste","text":"ok","name":"ignored"}),
            json!({"action":"paste","text":"","keys":"enter"}),
        ] {
            assert!(parse(&json!([row]).to_string(), private).is_err());
        }
    }
}

#[test]
fn response_plan_actions_are_explicit_and_validate_before_input() {
    for private in [false, true] {
        for op in [
            "click",
            "hover",
            "double-click",
            "right-click",
            "scroll-up",
            "scroll-down",
            "invoke",
        ] {
            let mut action = json!({"action":op,"name":"Apply"});
            if op == "invoke" {
                action["value"] = json!("Show Menu");
            }
            assert!(parse(&json!([action]).to_string(), private).is_ok(), "{op}");
            action.as_object_mut().unwrap().remove("name");
            action["target"] = json!("previous");
            assert!(
                parse(
                    &json!([{"action":"web","search":"Apply"},action]).to_string(),
                    private
                )
                .is_ok()
            );
        }
        for invalid in [
            json!({"action":"invoke","name":"File"}),
            json!({"action":"invoke","value":"","name":"File"}),
            json!({"action":"click","name":"File","value":"press"}),
            json!({"action":"invoke","name":"File","value":"bad\nname"}),
        ] {
            let f = parse(
                &json!([{"action":"press","name":"Go"},invalid]).to_string(),
                private,
            )
            .err()
            .unwrap();
            assert_eq!(f["completed"], 0);
            assert_eq!(f["failed_step"], 2);
        }
    }
}

#[test]
fn batch_validates_all_plans_before_input() {
    let query = json!([{"action":"controls"}]);
    let previous = json!([{"action":"press","target":"previous"}]);
    let failure = batch::parse_batch(&json!({"plans":[query,previous]}).to_string(), true)
        .err()
        .unwrap();
    assert_eq!(failure["failed_plan"], 2);
    assert_eq!(failure["failed_step"], 1);
    assert_eq!(failure["completed_plans"], 0);
    assert_eq!(failure["reason"], "invalid_previous");
    for invalid in [
        json!({"plans":[]}),
        json!({"plans":[query],"steps":[{}]}),
        json!({"plans":vec![query.clone();21]}),
        json!({"plans":[[]]}),
        json!({"plans":[query,[{"action":"shortcut","keys":"Ctrl+S"}]]}),
    ] {
        assert!(batch::parse_batch(&invalid.to_string(), false).is_err());
    }
    let full = json!({"plans":vec![query;20]});
    assert_eq!(
        batch::parse_batch(&full.to_string(), true).unwrap().len(),
        20
    );
    assert!(!valid_guide_plan(&full.to_string(), true));
}

#[test]
fn malformed_plan_keeps_its_index() {
    let result = batch::parse_batch(r#"{"plans":[[{"action":"controls"}],null]}"#, true)
        .err()
        .unwrap();
    assert_eq!(result["failed_plan"], 2);
    assert!(result["failed_step"].is_null());
}

#[test]
fn positional_arrays_cannot_supply_an_input_step() {
    let positional = json!([
        "type", "entry", null, null, null, null, "changed", null, null, null
    ]);
    let body = json!({"plans":[[positional]]});
    assert!(batch::parse_batch(&body.to_string(), true).is_err());
}

#[test]
fn human_pointer_plan_recovery_requires_available_geometry() {
    assert!(super::failure::hint("missing_press").contains("listed"));
    assert!(super::failure::hint("no_control_geometry").contains("screenshot"));
}

#[test]
fn usability_press_refusal_is_not_dispatched() {
    let steps = parse(r#"[{"action":"press","name":"Apply"}]"#, false)
        .ok()
        .unwrap();
    let failure = recovery(
        1,
        &steps[0],
        "action",
        ("refused", "missing_press"),
        false,
        None,
    );
    assert_eq!(failure["effect"], "none");
    assert_eq!(failure["retry_from"], 2);
    assert_eq!(failure["completed"], 1);
}

#[test]
fn usability_recovery_keeps_surface_and_partial_page() {
    let plans = batch::parse_batch(
        r#"{"plans":[[{"action":"web","search":"Apply"},{"action":"click","target":"previous"}]]}"#,
        false,
    )
    .ok()
    .unwrap();
    let step = &plans[0][1];
    for offset in [None, Some("64:0")] {
        let failure = failure::recovery(
            1,
            step,
            "resolve",
            ("refused", "incomplete_scan"),
            true,
            offset,
        );
        let next = failure["next"].as_str().unwrap();
        assert!(next.contains("web") && next.contains("previous"));
        assert_eq!(failure["next_offset"].as_str(), offset);
        assert_eq!(next.contains("64:0"), offset.is_some());
        assert_eq!(failure["retry_from"], 2);
    }
    for (phase, status, code, effect) in [
        ("action", "refused", "no_control_geometry", "none"),
        ("action", "unknown", "no_control_geometry", "possible"),
        ("action", "unknown", "input_unverified", "possible"),
        ("check", "refused", "incomplete_scan", "dispatched"),
    ] {
        let f = failure::recovery(1, step, phase, (status, code), true, None);
        assert_eq!(f["effect"], effect);
        assert_eq!(f["retry_from"].is_null(), effect != "none");
        assert!(f["next"].as_str().unwrap().contains("web"));
    }
}
