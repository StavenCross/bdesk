use serde_json::Value;
use std::process::Command;

#[test]
fn compiled_identity_is_independent_of_runtime_settings() {
    let dir = tempfile::tempdir().unwrap();
    let run = |command: &str| {
        let reply = Command::new(env!("CARGO_BIN_EXE_bdesk"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", dir.path())
            .env("XDG_RUNTIME_DIR", dir.path())
            .env("BDESK_DIAGNOSTICS", "1")
            .arg(command)
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&reply.stdout).unwrap()
    };
    let expected = if cfg!(feature = "diagnostics") {
        "diagnostics"
    } else {
        "production"
    };
    assert_eq!(run("version")["data"]["edition"], expected);
    assert_eq!(run("health")["data"]["edition"], expected);
    assert!(!dir.path().join(".local/state/bdesk/diagnostics").exists());
}

#[test]
fn endpoints_keep_the_same_lock_but_separate_editions() {
    let control = bdesk::package::endpoint("control");
    if cfg!(feature = "diagnostics") {
        assert!(control.starts_with("control.d-"));
    } else {
        assert!(!control.starts_with("control.d-"));
    }
    assert_eq!(
        std::path::Path::new(&control)
            .with_extension("lock")
            .to_str(),
        Some("control.lock")
    );
}
