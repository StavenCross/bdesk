mod support;
use std::process::Command;

#[test]
fn identify_build_and_isolate_control_paths() {
    let temp = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_bdesk"))
            .args(args)
            .env_clear()
            .env("XDG_RUNTIME_DIR", temp.path())
            .output()
            .unwrap();
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let v = run(&["version"]);
    assert_eq!(v["data"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(v["data"]["packaged"], cfg!(feature = "packaged"));
    let (own, other) = if cfg!(feature = "packaged") {
        ("bdesk-release", "bdesk-dev")
    } else {
        ("bdesk-dev", "bdesk-release")
    };
    // Start with personal status so a stray private checkout directory is observable.
    for (target, suffix, code) in [
        ("personal", "-personal", "personal_service_unavailable"),
        ("private", "", "workspace_unavailable"),
    ] {
        let reply = run(&[target, "status"]);
        assert_eq!(reply["status"], "unavailable");
        assert_eq!(reply["code"], code);
        assert!(temp.path().join(format!("{own}{suffix}")).exists());
        assert!(!temp.path().join(format!("{other}{suffix}")).exists());
        if target == "personal" {
            assert!(!temp.path().join(own).exists());
        }
    }
}

#[test]
fn unauthorized_operations_require_session_before_startup() {
    let temp = tempfile::tempdir().unwrap();
    for args in [["private", "observe"], ["personal", "checkout"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_bdesk"))
            .args(args)
            .env_clear()
            .env("XDG_RUNTIME_DIR", temp.path())
            .output()
            .unwrap();
        let reply: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["code"], "session_required");
    }
}

#[test]
#[ignore = "compile with --features packaged, BDESK_TEST_BIN and BDESK_REVISION set"]
fn stale_socket_left_after_rollback_cannot_mask_running_revision() {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixListener,
    };
    // Exercise the immutable installed layout, including its real revision.
    let revision = bdesk::package::REVISION.expect("set BDESK_REVISION");
    assert_eq!(option_env!("BDESK_TEST_BIN"), Some(support::BIN));
    let version = Command::new(support::BIN).arg("version").output().unwrap();
    let reply: serde_json::Value = serde_json::from_slice(&version.stdout).unwrap();
    assert_eq!(reply["data"]["packaged"], true);
    assert_eq!(reply["data"]["revision"], revision);
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(bdesk::package::PRIVATE);
    std::fs::DirBuilder::new().create(&dir).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    drop(UnixListener::bind(dir.join(bdesk::package::endpoint("control"))).unwrap());
    let listener = UnixListener::bind(dir.join("operator")).unwrap();
    let mut child = Command::new(support::BIN)
        .args(["private", "release"])
        .env_clear()
        .env("CODEX_THREAD_ID", "fixture")
        .env("XDG_RUNTIME_DIR", root.path())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    listener.set_nonblocking(true).unwrap();
    while child.try_wait().unwrap().is_none() {
        if let Ok((mut peer, _)) = listener.accept() {
            let mut line = String::new();
            BufReader::new(&peer).read_line(&mut line).unwrap();
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            assert_eq!(request["op"], "status");
            writeln!(
                peer,
                "{}",
                serde_json::json!({"data":{"service_revision":"other"},"status":"verified"})
            )
            .unwrap();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    let reply: serde_json::Value =
        serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(reply["code"], "service_revision_mismatch");
}
