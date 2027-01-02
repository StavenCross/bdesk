use super::LOGIN;
// Only claim no effect for known preflight failures. A compound action can
// change the desktop before a later step is refused.
pub(super) fn recovery(code: &str, target: &str) -> (&'static str, &'static str, &'static str) {
    match code {
        "window_required" => (
            "agent",
            "Use app find and pass the focused main-display window reference for the shortcut.",
            "blocked",
        ),
        "invalid_image_scope" => (
            "agent",
            "Use desktop, window:REF or region:x,y,width,height within the visible area. Use a current image reference for relative input.",
            "blocked",
        ),
        "image_unavailable" | "wrong_monitor" | "missing_position" => (
            "agent",
            "Check the selected display and sharing grant. Request a new image only when the intended display is available.",
            "blocked",
        ),
        "input_unverified" => (
            "agent",
            "Foreground input may have occurred. Inspect the active application and reconcile before continuing.",
            "unconfirmed",
        ),
        "already_checked_out" => (
            "agent",
            "This session holds the desktop. Use the existing checkout and observe the current target.",
            "blocked",
        ),
        "busy" | "human_control" | "browser_busy" | "in_flight" => (
            "agent",
            "Wait for the current operator or action to finish. Check status before continuing.",
            "blocked",
        ),
        "login_secret_service_required" => (
            "operator",
            "Check the login wallet is unlocked and xdg-dbus-proxy, busctl and timeout are available. Then run bdesk private chrome.",
            "blocked",
        ),
        "login_runtime_required" => ("operator", LOGIN, "blocked"),
        "tray_unavailable" => (
            "operator",
            "Check the graphical login and whether another Bdesk tray is already running.",
            "unconfirmed",
        ),
        "session_required" | "invalid_session" => (
            "agent",
            "Use a session-scoped launcher. Check health in the current agent terminal before trying the CLI.",
            "blocked",
        ),
        "stale_checkout" | "not_owner" => (
            "agent",
            "Check ownership and request a fresh checkout when available.",
            "blocked",
        ),
        "stopped" => (
            "operator",
            "Check the target and hand back control when ready.",
            "blocked",
        ),
        "extension_reload_unsupported" => (
            "operator",
            "Check the installed directory. Use Reload on Bdesk for Playwright in Chrome’s extension manager, then verify extension_build with windows on the same profile.",
            "blocked",
        ),
        "browser_discovery_unavailable" => (
            "operator",
            "Confirm Bdesk for Playwright is enabled in this profile. After a fresh install, restart Chrome when idle and check pairing before trying windows again.",
            "unconfirmed",
        ),
        "browser_observation_required" => (
            "agent",
            "Observe the original private browser task with its previous reference. Use the new reference only after verification.",
            "blocked",
        ),
        "browser_tab_crashed" => (
            "agent",
            "Inspect the crashed tab in Chrome. Restore the page and select it again before continuing.",
            "blocked",
        ),
        "browser_target_changed" if target == "personal_browser" => (
            "agent",
            "Refresh browser windows and select the intended tab again, or use browser attach --pick with the owner.",
            "unconfirmed",
        ),
        "stale_browser_task"
        | "browser_task_unavailable"
        | "browser_target_changed"
        | "private_browser_interrupted" => (
            "agent",
            "Inspect the original tab and verify task identity before continuing. Do not substitute another tab.",
            "unconfirmed",
        ),
        "window_changed" => (
            "agent",
            "Identify the current window and query it again.",
            "blocked",
        ),
        "invalid_path" | "traversal_limit" => (
            "agent",
            "Browse app tree from the window and follow a current path. Use web-tree for embedded content.",
            "blocked",
        ),
        "actions"
        | "actions_unavailable"
        | "missing_action"
        | "ambiguous_action"
        | "actions_changed"
        | "inspect_required" => (
            "agent",
            "Inspect a fresh control and select one unique advertised action.",
            "blocked",
        ),
        "stale_control" | "control_changed" => (
            "agent",
            "Inspect the same application again and use a fresh control reference.",
            "blocked",
        ),
        "application_unavailable" => (
            "agent",
            if target == "personal" {
                "Run personal app find TITLE for a fresh window reference. Use focus to restore a minimized match."
            } else {
                "Check private app list owned before relaunching. The app may have exited or opened an existing window."
            },
            "unconfirmed",
        ),
        "invalid_entry" => ("agent", super::INVALID_ENTRY, "blocked"),
        "invalid_range" => (
            "agent",
            "Read the field length and use start:end within that length. Request at most 1024 offsets per read.",
            "blocked",
        ),
        "accessibility_unavailable" => (
            "operator",
            "The window is visible but has no accessibility connection. Check desktop accessibility, then inspect the same window again.",
            "blocked",
        ),
        "application_not_focused" => (
            "agent",
            "Request focus for the original window, then inspect its controls again.",
            "blocked",
        ),
        "combo_selection_unavailable" => (
            "agent",
            "This list can highlight items without changing the combo value. Check focus, use an ordinary keyboard selection where available and read the displayed value.",
            "blocked",
        ),
        "options_unavailable" => (
            "agent",
            "Open the combo normally and query visible items. Options needs a single list within 16 children and checks its first 32 positions. Verify the displayed value.",
            "blocked",
        ),
        "selection_unavailable"
        | "expansion_unavailable"
        | "unsupported_control"
        | "value_unavailable" => (
            "agent",
            "Inspect this control for supported actions. Selection cannot be replaced by activation.",
            "blocked",
        ),
        "invalid_value" => (
            "agent",
            "Inspect the current numeric bounds and supply an in-range finite value.",
            "blocked",
        ),
        "ambiguous_window" | "modal_window" | "surface_changed" => (
            "agent",
            "Inspect the foreground application and resolve the active window before requesting controls.",
            "blocked",
        ),
        "no_visible_controls" | "controls_not_ready" => (
            "agent",
            "Check the running application and focus before requesting controls. Do not launch another instance.",
            "unconfirmed",
        ),
        "stale_field" | "stale_read_cursor" | "stale_observation" | "observe_again"
        | "focus_changed" => (
            "agent",
            "Verify the intended target and get a fresh observation before acting.",
            "unconfirmed",
        ),
        // The operator socket can be healthy while a workspace cannot start.
        // An executable can also be present but fail during initialization.
        "private_xauth_unavailable" => (
            "operator",
            "Check xauth and temporary file access. After repair run bdesk private check.",
            "blocked",
        ),
        "private_xvfb_unavailable" => (
            "operator",
            "Check that Xvfb can start. After repair run bdesk private check.",
            "blocked",
        ),
        "private_dbus_unavailable" => (
            "operator",
            "Check dbus-daemon startup for the private session. After repair run bdesk private check.",
            "blocked",
        ),
        "private_atspi_launcher_unavailable" => (
            "operator",
            "Check the accessibility launcher at-spi-bus-launcher. After repair run bdesk private check.",
            "blocked",
        ),
        "private_atspi_registry_unavailable" => (
            "operator",
            "Check that at-spi2-registryd starts and stays running. After repair run bdesk private check.",
            "blocked",
        ),
        "service_revision_mismatch" => (
            "agent",
            "Use the running version. Switch versions only when idle.",
            "blocked",
        ),
        "keyring_locked" => (
            "operator",
            "Unlock the existing login keyring. Check this profile again before reconnecting.",
            "blocked",
        ),
        "enrollment_terminal_required" => (
            "operator",
            "Run enrollment in a local terminal. Never send pairing material to an agent.",
            "blocked",
        ),
        "pairing_ambiguous" => (
            "operator",
            "Resolve duplicate pairing entries for this profile in the login keyring. Leave the other profile unchanged.",
            "blocked",
        ),
        "pairing_unavailable" => (
            "operator",
            "Check the login keyring and enrollment for this profile. Verify with an authorized disposable browser check.",
            "unconfirmed",
        ),
        "chrome_unavailable" | "provider_unavailable" => (
            "operator",
            "Run health and check Chrome and the bundled provider before changing enrollment.",
            "unconfirmed",
        ),
        "file_chooser_open" => (
            "agent",
            "Use browser_file_upload on the same task with absolute paths or omit paths to cancel.",
            "blocked",
        ),
        "dialog_open" => (
            "agent",
            "Use browser_handle_dialog on the same task.",
            "blocked",
        ),
        "browser_input_file_unavailable" => (
            "agent",
            "Check absolute file paths and available space before uploading.",
            "blocked",
        ),
        "browser_no_modal" => (
            "agent",
            "Inspect the page. No matching dialog or chooser is open.",
            "blocked",
        ),
        "browser_summary_only" => (
            "agent",
            "Omit part. Browser diagnostics expose summary metadata only.",
            "blocked",
        ),
        "browser_artifact_unavailable" => (
            "agent",
            "Check runtime storage and request a smaller page or element capture.",
            "unconfirmed",
        ),
        "browser_tool_unavailable" => (
            "agent",
            "List tools for the current task. Use Bdesk for tab selection, navigation and close.",
            "blocked",
        ),
        "browser_stale_target" => (
            "agent",
            "Get fresh references with browser_find or browser_snapshot.",
            "blocked",
        ),
        "browser_read_failed" => (
            "agent",
            "Check the tool schema with describe and request a fresh snapshot on the same task.",
            "blocked",
        ),
        "invalid_command" => (
            "agent",
            "Check the command and required arguments.",
            "blocked",
        ),
        _ => (
            "agent",
            "Inspect the target and run health before deciding whether to continue.",
            "unconfirmed",
        ),
    }
}
