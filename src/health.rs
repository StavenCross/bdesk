//! Probe only status sockets and local prerequisites. Launching a service,
//! unlocking a wallet or opening a tab would change what we're diagnosing.
use super::*;
use bdesk::package;

pub fn enrollment() -> Value {
    json!({"personal":browser::enrollment(false),"private":browser::enrollment(true)})
}

pub fn report() -> Value {
    // A fresh MCP process may lack the launcher stamp even when the CLI has it.
    let session = bdesk::checkout::Session::current()
        .err()
        .unwrap_or("available");
    let desktop = |target| match workspace::service::call(target, &["status"]) {
        Ok(reply) if reply["status"] == "verified" => {
            describe(&reply["data"], package::service_revision())
        }
        Err((_, code @ "login_runtime_required")) => {
            json!({"state":code,"next":guidance::LOGIN})
        }
        _ => {
            json!({"state":"unreachable","next":"Check the graphical login and selected release. Use checkout only for an authorized task."})
        }
    };
    let node = package::node();
    let missing: Vec<_> = [
        node.to_str().unwrap_or("node"),
        "/usr/bin/google-chrome-stable",
        "/usr/bin/timeout",
        "/usr/bin/secret-tool",
    ]
    .into_iter()
    .filter(|p| require_executable(p, "missing").is_err())
    .collect();
    let provider = package::provider().err();
    let next = if provider.is_some() {
        "Verify the browser provider in this release."
    } else if !missing.is_empty() {
        "Restore missing host programs or reinstall a damaged package."
    } else {
        "Follow the selected profile’s next step. A check opens a test tab."
    };
    let report = json!({"edition":package::EDITION,"title":package::LABEL,"skill":"~/.local/share/bdesk/current/skills/bdesk/SKILL.md","guide_search":crate::guide::SEARCH,"session":session,"version":env!("CARGO_PKG_VERSION"),"packaged":package::PACKAGED,"revision":package::REVISION,
        "private":desktop(Target::Private),"personal":desktop(Target::Personal),
        "browser":{"pairing":"unchecked","enrollment":enrollment(),"missing":missing,"provider_error":provider,"next":next}});
    #[cfg(feature = "diagnostics")]
    {
        let mut report = report;
        report["collection"] = json!(crate::diagnostics::state());
        report
    }
    #[cfg(not(feature = "diagnostics"))]
    report
}

pub(crate) fn revision_mismatch(rev: &Value, expected: Option<&str>) -> bool {
    rev.as_str() != expected || (!rev.is_string() && (package::PACKAGED || !rev.is_null()))
}

fn describe(data: &Value, expected: Option<&str>) -> Value {
    let rev = &data["service_revision"];
    let (state, next) = if revision_mismatch(rev, expected) {
        (
            "revision_mismatch",
            "Use the running release. Switch only when idle.",
        )
    } else if data["loss"].is_string() {
        (
            "needs_attention",
            message(data["loss"].as_str().unwrap_or_default()),
        )
    } else if !data["in_flight"].is_null() {
        (
            "busy",
            "Wait for the operation to settle. Inspect before retrying.",
        )
    } else {
        match data["control"]["owner"].as_str() {
            Some("stopped") => ("stopped", "Wait for the operator to release Stop."),
            Some("agent") => ("agent", "Check session ownership before acting."),
            Some("human") => ("human", "Wait for handback and obtain a fresh observation."),
            Some("paused") => (
                "available",
                "Request checkout and verify the intended target.",
            ),
            _ => ("unknown", "Inspect target status before proceeding."),
        }
    };
    json!({"state":state,"service_revision":rev,"running":data["running"],"next":next})
}

#[test]
fn mismatch_and_loss_override_an_idle_owner_without_exposing_labels() {
    let mut data =
        json!({"service_revision":"older","control":{"owner":"paused","label":"Fixture"}});
    assert_eq!(
        describe(&data, Some("current"))["state"],
        "revision_mismatch"
    );
    data["loss"] = "private_manager_lost".into();
    assert_eq!(describe(&data, Some("older"))["state"], "needs_attention");
    data["loss"] = Value::Null;
    let report = describe(&data, Some("older"));
    assert_eq!(report["state"], "available");
    assert!(!report.to_string().contains("Fixture"));
}

#[test]
fn viewer_messages_offer_local_recovery() {
    assert_eq!(
        message("service_revision_mismatch"),
        "Open the running version"
    );
    assert_eq!(message("private_registry_lost"), "Restore accessibility");
    assert_eq!(message("private_manager_lost"), "Restore window manager");
    assert_eq!(message("unknown_condition"), "Check desktop status");
}

pub fn message(code: &str) -> &'static str {
    match code {
        "service_revision_mismatch" => "Open the running version",
        "workspace_unavailable" => "Check the private service and reopen",
        "login_runtime_required" => "Reopen from your desktop login",
        "staged_binary_required" => "Open the installed release",
        "service_start_failed" => "Check service status before reopening",
        "private_registry_lost" => "Restore accessibility",
        "private_manager_lost" => "Restore window manager",
        "private_display_lost" => "Check private display",
        "viewer_disconnected" | "viewer_timeout" => "Reopen viewer to inspect",
        "in_flight" => "Wait for action to finish",
        "viewer_frame_required" => "Wait for a fresh frame",
        "not_controlling_viewer" => "Check who has control",
        "" => "",
        _ => "Check desktop status",
    }
}
