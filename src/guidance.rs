//! Describe a failed public operation without copying arguments or provider output.
use serde_json::{Value, json};

pub mod skill;

pub const INVALID_ENTRY: &str = "Inspect a fresh reference. Read a named item or text control. Edit only an editable entry. Use at most 65,536 UTF-8 bytes without NUL.";
pub const MISSING_PRESS: &str = "Use app inspect on a fresh control. Use invoke with an exact action name or click only if listed. Verify the result.";
pub const NO_GEOMETRY: &str = "Check a fresh screenshot of the focused window. Use a listed accessibility action if available. Do not guess coordinates.";

pub const LOGIN: &str = "Reopen the client from the graphical login and run bdesk health.";

pub fn missing_pairing(private: bool) -> &'static str {
    if private {
        "Check keyring, then run bdesk private browser enroll"
    } else {
        "Check keyring, then run bdesk browser enroll"
    }
}

pub fn explain(mut answer: Value, words: &[&str]) -> Value {
    skill::annotate(&mut answer, words);
    if answer["status"] == "interrupted" {
        return answer;
    }
    let Some(code) = answer["code"].as_str() else {
        return answer;
    };
    let (target, verb) = match words {
        ["guide", ..] => return answer,
        ["personal", "app", rest @ ..] => ("personal", rest.first()),
        ["private", "app", rest @ ..] => ("private", rest.first()),
        ["private", "browser", rest @ ..] => ("private_browser", rest.first()),
        ["browser", rest @ ..] => ("personal_browser", rest.first()),
        ["private", rest @ ..] => ("private", rest.first()),
        ["personal", rest @ ..] => ("personal", rest.first()),
        ["view"] => ("private", Some(&"view")),
        ["tray"] => ("client", Some(&"tray")),
        _ => ("client", None),
    };
    // The verb position can itself contain pasted text. Never echo it verbatim.
    let operation = verb
        .copied()
        .filter(|op| {
            matches!(
                *op,
                "status"
                    | "checkout"
                    | "release"
                    | "chrome"
                    | "focus"
                    | "observe"
                    | "new"
                    | "new-x11"
                    | "launch"
                    | "launch-electron"
                    | "web"
                    | "search"
                    | "options"
                    | "choose"
                    | "expand"
                    | "collapse"
                    | "set-value"
                    | "window"
                    | "inspect"
                    | "find"
                    | "controls"
                    | "focused"
                    | "wait"
                    | "press"
                    | "hover"
                    | "list"
                    | "drag"
                    | "click"
                    | "double-click"
                    | "right-click"
                    | "scroll-up"
                    | "scroll-down"
                    | "key"
                    | "type"
                    | "shortcut"
                    | "select"
                    | "insert"
                    | "append"
                    | "save"
                    | "close"
                    | "reopen"
                    | "point"
                    | "crop"
                    | "stop"
                    | "handback"
                    | "probe"
                    | "open"
                    | "attach"
                    | "navigate"
                    | "new_tab"
                    | "new-tab"
                    | "read"
                    | "fields"
                    | "tools"
                    | "describe"
                    | "call"
                    | "links"
                    | "tabs"
                    | "windows"
                    | "reload-extension"
                    | "reload_extension"
                    | "fill"
                    | "check"
                    | "enroll"
                    | "view"
                    | "tray"
                    | "serve"
            )
        })
        .unwrap_or("command");
    let (actor, next, effect) = if code == "enrollment_unconfirmed" {
        (
            "operator",
            "Check this profile with health before retrying. Storage may have changed.",
            "possible",
        )
    } else if answer["status"] == "unknown" {
        (
            "agent",
            "Do not repeat the action. Inspect the target and confirm its state first.",
            "possible",
        )
    } else if answer["status"] == "refused"
        && code == "missing_press"
        && matches!(words, ["private" | "personal", "app", "press", ..])
    {
        ("agent", MISSING_PRESS, "blocked")
    } else if answer["status"] == "refused" && code == "no_control_geometry" {
        ("agent", NO_GEOMETRY, "blocked")
    } else if code == "invalid_command"
        && matches!(
            words,
            [
                "private" | "personal",
                "app",
                "type" | "append" | "insert" | "select",
                ..
            ]
        )
    {
        (
            "agent",
            "Use the desktop edit operation with a fresh entry ref. Pass an explicit range for select or explicit text for type, append or insert.",
            "blocked",
        )
    } else if code == "pairing_missing" {
        (
            "operator",
            missing_pairing(target == "private_browser"),
            "blocked",
        )
    } else {
        recovery(code, target)
    };
    answer["recovery"] =
        json!({ "target":target,"operation":operation,"actor":actor,"next":next,"effect":effect });
    answer
}

mod recovery;
use recovery::recovery;

#[cfg(test)]
mod tests;
