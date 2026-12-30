//! Reverse of the paired demo. Lose only a fixture service with no personal apps.
use super::{Client, support::BIN};
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "requires disposable service runtime and authorized unlocked personal session"]
fn private_survives_personal_loss() {
    exercise(false, None);
}

#[test]
#[ignore = "requires both fixture services and InaccessiblePaths=/usr/bin/kwrite"]
fn missing_editor_leaves_no_document() {
    assert!(rustix::fs::access("/usr/bin/kwrite", rustix::fs::Access::EXEC_OK).is_err());
    exercise(true, None);
}

#[test]
#[ignore = "mask one private host component, Xvfb case also launches disposable personal KWrite"]
fn private_host_dependency_loss() {
    let mut missing = [
        ("/usr/bin/xauth", "private_xauth_unavailable"),
        ("/usr/bin/Xvfb", "private_xvfb_unavailable"),
        ("/usr/bin/dbus-daemon", "private_dbus_unavailable"),
        (
            "/usr/libexec/at-spi-bus-launcher",
            "private_atspi_launcher_unavailable",
        ),
        (
            "/usr/libexec/at-spi2-registryd",
            "private_atspi_registry_unavailable",
        ),
    ]
    .into_iter()
    .filter(|(path, _)| rustix::fs::access(*path, rustix::fs::Access::EXEC_OK).is_err());
    let (_, expected) = missing.next().expect("one masked dependency");
    assert!(missing.next().is_none());
    exercise(false, Some(expected));
}

#[test]
#[ignore = "substitute a failing registry binary only inside a disposable service unit"]
fn unusable_private_registry() {
    use std::os::unix::fs::MetadataExt;
    let id = |file| {
        let meta = fs::metadata(file).unwrap();
        (meta.dev(), meta.ino())
    };
    assert_eq!(id("/usr/libexec/at-spi2-registryd"), id("/usr/bin/false"));
    exercise(false, Some("private_atspi_registry_unavailable"));
}

fn exercise(missing_editor: bool, private_failure: Option<&str>) {
    assert_eq!(env::var("BDESK_PERSONAL_TEST").unwrap(), "disposable");
    let dir = PathBuf::from(env::var_os("RUNTIME_DIRECTORY").unwrap());
    assert!(
        dir.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("bdesk-loss-")
    );
    let lab = tempfile::tempdir_in(dir).unwrap();
    let root = lab.path();
    let display = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap())
        .join(env::var_os("WAYLAND_DISPLAY").unwrap());
    let cli = Client::new("independence", root);
    let ok = |args: &[&str]| cli.ok(args, "");
    let start = |name: &str| {
        let mut service = Command::new(BIN)
            .args([name, "serve"])
            .env("XDG_RUNTIME_DIR", root)
            .env("WAYLAND_DISPLAY", &display)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(4);
        while cli.run(&[name, "status"], "")["status"] != "verified" {
            assert!(service.try_wait().unwrap().is_none() && Instant::now() < until);
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            fs::read_link(format!("/proc/{}/exe", service.id())).unwrap(),
            fs::canonicalize(BIN).unwrap()
        );
        assert_eq!(ok(&[name, "status"])["control"]["owner"], "paused");
        service
    };
    let mut private = start("private");
    let mut personal = start("personal");
    ok(&["personal", "checkout"]);
    if let Some(expected) = private_failure {
        for op in ["checkout", "check"] {
            let result = cli.run(&["private", op], "");
            assert_eq!(result["status"], "unavailable");
            assert_eq!(result["code"], expected);
        }
        let status = ok(&["private", "status"]);
        assert_eq!(status["control"]["owner"], "paused");
        assert_eq!(status["running"], false);
        assert_eq!(ok(&["personal", "status"])["control"]["owner"], "agent");
        if expected == "private_xvfb_unavailable" {
            assert_eq!(
                Command::new("/usr/bin/pgrep")
                    .args(["-x", "kwrite"])
                    .stdout(Stdio::null())
                    .status()
                    .unwrap()
                    .code(),
                Some(1)
            );
            let file = root.join("independent.txt");
            ok(&["personal", "new", file.to_str().unwrap()]);
            super::note(
                "personal",
                &file,
                "Example Domain — documentation",
                |args, text| cli.ok(args, text),
            );
        } else {
            ok(&["personal", "release"]);
        }
        for service in [&mut personal, &mut private] {
            service.kill().unwrap();
            service.wait().unwrap();
        }
        return;
    }
    ok(&["private", "checkout"]);
    if missing_editor {
        for target in ["private", "personal"] {
            let path = root.join(format!("{target}.txt"));
            let reply = cli.run(&[target, "new", path.to_str().unwrap()], "");
            assert!(
                !path.try_exists().unwrap(),
                "{target} created file: {reply}"
            );
            assert_eq!(reply["status"], "unavailable");
            assert_eq!(reply["code"], "kwrite_unavailable");
            ok(&[target, "release"]);
        }
        for service in [&mut personal, &mut private] {
            service.kill().unwrap();
            service.wait().unwrap();
        }
        assert_eq!(
            cli.run(&["private", "check"], "")["code"],
            "kwrite_unavailable"
        );
        return;
    }
    let path = root.join("fixture.txt");
    let fresh = ok(&["private", "new", path.to_str().unwrap()]);
    let typed = cli.ok(
        &["private", "type", fresh["ref"].as_str().unwrap()],
        "Still private",
    );
    assert_eq!(ok(&["personal", "status"])["control"]["owner"], "agent");
    personal.kill().unwrap();
    personal.wait().unwrap();
    assert_eq!(
        cli.run(&["personal", "status"], "")["code"],
        "personal_service_unavailable"
    );
    assert!(fs::read(&path).unwrap().is_empty());
    ok(&["private", "save", typed["ref"].as_str().unwrap()]);
    assert_eq!(fs::read(&path).unwrap(), b"Still private\n");
    let saved = ok(&["private", "observe"]);
    let mut replacement = start("personal");
    assert_eq!(cli.run(&["personal", "release"], "")["status"], "refused");
    ok(&["personal", "checkout"]);
    ok(&["personal", "release"]);
    ok(&["private", "close", saved["ref"].as_str().unwrap()]);
    ok(&["private", "release"]);
    for service in [&mut replacement, &mut private] {
        service.kill().unwrap();
        service.wait().unwrap();
    }
}
