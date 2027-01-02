use super::*;

#[test]
fn button_fallback_only_after_a_known_refusal() {
    let request = ["private", "app", "press", "unused"];
    let hint = |status: &str| explain(json!({"status":status,"code":"missing_press"}), &request);
    assert!(
        hint("refused")["recovery"]["next"]
            .as_str()
            .unwrap()
            .contains("click")
    );
    assert!(
        !hint("unknown")["recovery"]["next"]
            .as_str()
            .unwrap()
            .contains("click")
    );
}

#[test]
fn focus_and_readiness_have_different_recovery() {
    let focus = recovery("application_not_focused", "private");
    assert_eq!(focus.2, "blocked");
    assert!(focus.1.contains("focus"));
    assert_ne!(focus.1, recovery("controls_not_ready", "private").1);
}

#[test]
fn explain_without_leaking_arguments_or_guessing_success() {
    for (code, actor) in [
        ("chrome_unavailable", "operator"),
        ("pairing_unavailable", "operator"),
        ("pairing_missing", "operator"),
        ("pairing_ambiguous", "operator"),
        ("keyring_locked", "operator"),
        ("stale_browser_task", "agent"),
        ("busy", "agent"),
        ("service_revision_mismatch", "agent"),
    ] {
        let error = json!({"status":"refused","code":code});
        let reply = explain(
            error.clone(),
            &["private", "browser", "fill", "fixture-content"],
        );
        let hint = &reply["recovery"];
        assert_eq!(hint["target"], "private_browser");
        assert_eq!(hint["operation"], "fill");
        assert_eq!(hint["actor"], actor);
        assert_eq!(reply["code"], code);
        assert!(!reply.to_string().contains("fixture-content"));
        assert!(
            !explain(error, &["browser", "fixture-content"])
                .to_string()
                .contains("fixture-content")
        );
    }
    let lost = explain(
        json!({"status":"unknown","code":"busy"}),
        &["browser", "open"],
    );
    assert_eq!(lost["recovery"]["target"], "personal_browser");
    assert_eq!(lost["recovery"]["effect"], "possible");
    assert!(
        lost["recovery"]["next"]
            .as_str()
            .unwrap()
            .contains("Do not repeat")
    );
    for op in ["new-x11", "click", "drag", "key"] {
        let response = explain(
            json!({"status":"refused","code":"session_required"}),
            &["personal", op],
        );
        assert_eq!(response["recovery"]["operation"], op);
    }
    let ok = json!({"status":"verified","data":{}});
    assert_eq!(explain(ok.clone(), &["private", "observe"]), ok);
}

#[test]
fn enrollment_recovery_is_profile_specific_and_operator_led() {
    for (words, command) in [
        (
            &["private", "browser", "check"][..],
            "bdesk private browser enroll",
        ),
        (&["browser", "check"][..], "bdesk browser enroll"),
    ] {
        let failure = json!({"status":"unavailable","code":"pairing_missing"});
        let reply = explain(failure, words);
        assert!(
            reply["recovery"]["next"]
                .as_str()
                .unwrap()
                .contains(command)
        );
    }
    let failure = json!({"status":"unknown","code":"enrollment_unconfirmed"});
    let reply = explain(failure, &["private", "browser", "enroll"]);
    assert_eq!(reply["recovery"]["effect"], "possible");
    assert_eq!(reply["recovery"]["actor"], "operator");
}

#[test]
fn missing_app_points_to_discovery_on_the_selected_desktop() {
    let lost = json!({"status":"unavailable","code":"application_unavailable"});
    for (target, command) in [
        ("private", "private app list owned"),
        ("personal", "personal app find"),
    ] {
        let result = explain(lost.clone(), &[target, "app", "controls", "unused"]);
        let hint = &result["recovery"];
        assert_eq!(hint["target"], target);
        assert_eq!(hint["effect"], "unconfirmed");
        assert!(hint["next"].as_str().unwrap().contains(command));
    }
}

#[test]
fn lost_personal_tab_suggests_reselection_only_for_known_refusals() {
    let hint = |status: &str, words: &[&str]| {
        let reply = explain(
            json!({"status":status,"code":"browser_target_changed"}),
            words,
        );
        reply["recovery"]["next"]
            .as_str()
            .unwrap()
            .contains("attach --pick")
    };
    assert!(hint("refused", &["browser", "observe"]));
    assert!(!hint("unknown", &["browser", "fill"]));
    assert!(!hint("refused", &["private", "browser", "observe"]));
}

#[test]
fn private_startup_failure_names_the_component_and_an_isolated_retest() {
    for (code, component) in [
        ("private_xauth_unavailable", "xauth"),
        ("private_xvfb_unavailable", "Xvfb"),
        ("private_dbus_unavailable", "dbus-daemon"),
        ("private_atspi_launcher_unavailable", "at-spi-bus-launcher"),
        ("private_atspi_registry_unavailable", "at-spi2-registryd"),
    ] {
        for op in ["checkout", "check"] {
            let reply = explain(
                json!({"status":"unavailable","code":code}),
                &["private", op],
            );
            let hint = &reply["recovery"];
            assert_eq!(hint["actor"], "operator");
            assert_eq!(hint["target"], "private");
            assert_eq!(hint["operation"], op);
            let next = hint["next"].as_str().unwrap();
            assert!(next.contains(component) && next.contains("private check"));
        }
    }
}

#[test]
fn private_chrome_wallet_failure_is_before_browser_launch() {
    let reply = explain(
        json!({"status":"unavailable","code":"login_secret_service_required"}),
        &["private", "chrome"],
    );
    let hint = &reply["recovery"];
    assert_eq!(hint["actor"], "operator");
    assert_eq!(hint["effect"], "blocked");
    let next = hint["next"].as_str().unwrap();
    for part in ["login wallet", "xdg-dbus-proxy", "busctl", "private chrome"] {
        assert!(next.contains(part));
    }
}

#[test]
fn discovery_recovery_distinguishes_installation_from_enrollment() {
    for args in [
        vec!["browser", "windows"],
        vec!["private", "browser", "windows"],
    ] {
        let response = explain(
            json!({"code":"browser_discovery_unavailable","status":"unavailable"}),
            &args,
        );
        let hint = &response["recovery"];
        assert_eq!(hint["operation"], "windows");
        assert!(
            hint["next"]
                .as_str()
                .unwrap()
                .contains("Bdesk for Playwright")
        );
    }
}

#[test]
fn older_extension_needs_manual_reload() {
    for op in ["reload-extension", "reload_extension"] {
        let response = explain(
            json!({"code":"extension_reload_unsupported","status":"unavailable"}),
            &["private", "browser", op],
        );
        let hint = &response["recovery"];
        assert_eq!(hint["operation"], op);
        assert!(hint["next"].as_str().unwrap().contains("Reload"));
        assert!(hint["next"].as_str().unwrap().contains("same profile"));
    }
}

#[test]
fn native_failure_names_the_operation_without_payload() {
    for op in ["tools", "describe", "call"] {
        let reply = explain(
            json!({"status":"refused","code":"invalid_command"}),
            &["browser", op, "fixture-content"],
        );
        assert_eq!(reply["recovery"]["operation"], op);
        assert!(!reply.to_string().contains("fixture-content"));
    }
}

#[test]
fn discovery_only_decorates_the_outer_result() {
    let base = json!({"status":"verified","data":{"items":[],"name":"sample"}});
    for (args, expected) in [
        (
            &["private", "browser", "select", "a"][..],
            bdesk::skill::BROWSER,
        ),
        (&["browser", "attach"], bdesk::skill::BROWSER),
        (&["personal", "app", "launch", "x"], bdesk::skill::DESKTOP),
        (&["private", "app", "list", "owned"], bdesk::skill::DESKTOP),
        (&["private", "checkout"], bdesk::skill::DESKTOP),
        (&["guide", "show", "g"], bdesk::skill::GUIDES),
        (&["recipe", "describe", "x"], bdesk::skill::RECIPES),
        (&["plugin", "describe", "x"], bdesk::skill::PLUGINS),
    ] {
        let mut result = explain(base.clone(), args);
        assert_eq!(
            result["data"].as_object_mut().unwrap().remove("skill"),
            Some(json!(expected))
        );
        assert_eq!(result, base);
    }
    for args in [
        &["private", "app", "controls", "app"][..],
        &["personal", "app", "press", "x"],
        &["private", "app", "plan", "a"],
        &["browser", "observe", "b"],
        &["browser", "call", "b", "tool"],
        &["guide", "save"],
        &["plugin", "example", "list"],
        &["recipe", "run", "test"],
    ] {
        assert_eq!(explain(base.clone(), args), base);
    }
}

#[test]
fn human_pointer_recovery_is_specific_and_never_retries_unknown_input() {
    for (op, code, expected) in [
        ("press", "missing_press", "inspect"),
        ("click", "no_control_geometry", "screenshot"),
    ] {
        let words = ["personal", "app", op, "fixture"];
        let next = |status: &str| {
            let r = explain(json!({"status":status,"code":code}), &words);
            r["recovery"]["next"].as_str().unwrap().to_lowercase()
        };
        assert!(next("refused").contains(expected));
        assert!(next("unknown").contains("do not repeat"));
    }
}

#[test]
fn usability_combo_recovery_does_not_loop() {
    let next = recovery("options_unavailable", "personal").1;
    assert!(next.contains("combo") && next.contains("32"));
    assert!(!next.contains("Inspect this control"));
}
