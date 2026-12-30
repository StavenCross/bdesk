mod support;
use std::process::Command;
#[test]
fn health_without_services_reports_no_readiness_or_pairing() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(support::BIN)
        .arg("health")
        .env_clear()
        .env("XDG_RUNTIME_DIR", dir.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let data = &result["data"];
    assert_eq!(data["browser"]["pairing"], "unchecked");
    for target in ["personal", "private"] {
        assert_eq!(data[target]["state"], "unreachable");
        assert_eq!(
            data["browser"]["enrollment"][target]["state"],
            "unavailable"
        );
        assert!(data[target]["next"].is_string());
    }
}

// A disposable bus exposes only SearchItems. The check must work without any
// unlock, session opening, secret read or extension interaction.
struct Store;

#[zbus::interface(name = "org.freedesktop.Secret.Service")]
impl Store {
    fn search_items(
        &self,
        attributes: std::collections::HashMap<String, String>,
    ) -> (
        Vec<zbus::zvariant::OwnedObjectPath>,
        Vec<zbus::zvariant::OwnedObjectPath>,
    ) {
        let path = zbus::zvariant::OwnedObjectPath::try_from("/synthetic_item").unwrap();
        match attributes.get("profile").map(String::as_str) {
            Some("chrome-native-private") => (vec![], vec![path]),
            Some("chrome-default") => (vec![path], vec![]),
            _ => (vec![], vec![]),
        }
    }
}

#[test]
fn profile_metadata_stays_separate_and_never_reports_a_live_pairing() {
    if std::env::var_os("BDESK_METADATA_GUEST").is_none() {
        let status = Command::new("/usr/bin/dbus-run-session")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("BDESK_METADATA_GUEST", "1")
            .arg("--")
            .arg(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "profile_metadata_stays_separate_and_never_reports_a_live_pairing",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let _service = zbus::blocking::connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.secrets")
        .unwrap()
        .serve_at("/org/freedesktop/secrets", Store)
        .unwrap()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(support::BIN)
        .arg("health")
        .env("XDG_RUNTIME_DIR", dir.path())
        .output()
        .unwrap();
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let browser = &result["data"]["browser"];
    assert_eq!(browser["pairing"], "unchecked");
    assert_eq!(browser["enrollment"]["private"]["state"], "locked");
    assert_eq!(browser["enrollment"]["personal"]["state"], "stored");
    assert!(browser["enrollment"]["private"].get("check").is_none());
    let check = &browser["enrollment"]["personal"]["check"];
    assert_eq!(check["cli"], "bdesk browser check");
    assert_eq!(check["mcp"], "browser_check");
    assert_eq!(check["compact"]["name"], "personal_browser");
    assert_eq!(check["compact"]["arguments"]["action"], "check");
    assert!(!result.to_string().contains("synthetic_item"));
}

#[test]
fn enrollment_requires_an_operator_terminal_on_either_profile() {
    for (prefix, target) in [
        (vec!["private", "browser"], "private_browser"),
        (vec!["browser"], "personal_browser"),
    ] {
        let output = Command::new(support::BIN)
            .args(prefix)
            .arg("enroll")
            .env_clear()
            .output()
            .unwrap();
        assert!(!output.status.success());
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["code"], "enrollment_terminal_required");
        assert_eq!(result["recovery"]["target"], target);
        assert_eq!(result["recovery"]["operation"], "enroll");
        assert_eq!(result["recovery"]["actor"], "operator");
    }
}

#[test]
fn agent_session_readiness_never_reports_launcher_values() {
    let dir = tempfile::tempdir().unwrap();
    for (key, value, expected) in [
        ("UNRELATED", "fixture-marker", "session_required"),
        ("CODEX_THREAD_ID", "", "invalid_session"),
        ("CODEX_THREAD_ID", "fixture-marker", "available"),
        ("HERMES_SESSION_ID", "fixture-marker", "available"),
    ] {
        let out = Command::new(support::BIN)
            .arg("health")
            .env_clear()
            .env("XDG_RUNTIME_DIR", dir.path())
            .env(key, value)
            .env("HERMES_SESSION_PROFILE", "fixture-profile")
            .output()
            .unwrap();
        assert!(out.status.success());
        let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["data"]["session"], expected);
        assert!(!result.to_string().contains("fixture-"));
    }
}

#[test]
fn stale_login_is_distinct_from_an_offline_service() {
    let home = tempfile::tempdir().unwrap();
    let gone = home.path().join("missing");
    for runtime in [
        None,
        Some(gone.as_path()),
        Some(std::path::Path::new("relative")),
    ] {
        let run = |args: &[&str]| {
            let mut cmd = Command::new(support::BIN);
            cmd.env_clear()
                .env("HOME", home.path())
                .current_dir(home.path());
            if let Some(path) = runtime {
                cmd.env("XDG_RUNTIME_DIR", path);
            }
            let out = cmd.args(args).output().unwrap();
            serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
        };
        let health = run(&["health"]);
        for target in ["private", "personal"] {
            let error = run(&[target, "status"]);
            assert_eq!(error["code"], "login_runtime_required");
            assert_eq!(error["recovery"]["actor"], "operator");
            assert_eq!(error["recovery"]["effect"], "blocked");
            let info = &health["data"][target];
            assert_eq!(info["state"], "login_runtime_required");
            assert_eq!(info["next"], error["recovery"]["next"]);
        }
    }
    assert!(!gone.exists());
}

#[test]
fn personal_stop_is_a_ui_action() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(support::BIN)
        .args(["personal", "stop"])
        .env_clear()
        .env("XDG_RUNTIME_DIR", dir.path())
        .output()
        .unwrap();
    let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["code"], "invalid_command");
}
