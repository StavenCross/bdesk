//! No session lock or name acquisition on the host bus.
use super::*;
use std::{env, process::Command, thread, time::Duration};
use zbus::blocking::Connection;

#[test]
fn isolated_lock_transitions() {
    let root = tempfile::tempdir().unwrap();
    let child = Command::new("/usr/bin/dbus-run-session")
        .arg("--")
        .arg(env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "workspace::seat::transitions::locker_guest",
            "--nocapture",
        ])
        .env_clear()
        .current_dir(root.path())
        .env("HOME", root.path())
        .env("PATH", "/usr/bin:/bin")
        .env("XDG_RUNTIME_DIR", root.path())
        .env("BDESK_LOCK_FIXTURE", "isolated")
        .stderr(std::process::Stdio::inherit())
        .output()
        .unwrap();
    assert!(child.status.success());
    assert!(
        String::from_utf8(child.stdout)
            .unwrap()
            .contains("::locker_guest ... ok")
    );
}

#[test]
#[ignore = "only launched by isolated_lock_transitions"]
fn locker_guest() {
    assert_eq!(env::var("BDESK_LOCK_FIXTURE").as_deref(), Ok("isolated"));
    let seat = Seat::default();
    let user = Session::new("codex", "Test", "locker").unwrap();
    let acquire = || {
        seat.get()
            .unwrap()
            .control
            .checkout(&user, Instant::now())
            .unwrap()
    };
    let revoked = |cause: &str, lease: &str| {
        let deadline = Instant::now() + Duration::from_secs(1);
        while seat.operator("status").unwrap()["control"]["owner"] != "paused" {
            assert!(Instant::now() < deadline, "old checkout survived {cause}");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(seat.begin(&user, lease, "type").is_err());
    };
    let signal = |bus: &Connection, locked: bool| {
        bus.emit_signal(
            None::<&str>,
            "/ScreenSaver",
            "org.freedesktop.ScreenSaver",
            "ActiveChanged",
            &(locked,),
        )
        .unwrap()
    };
    let name = "org.freedesktop.ScreenSaver";
    let first = Connection::session().unwrap();
    first.request_name(name).unwrap();
    seat.monitor_lock().unwrap();
    let original = acquire();
    signal(&first, true);
    signal(&first, false);
    revoked("lock and unlock", &original);
    let next = acquire();
    // Queue the second fixture before release for one atomic transfer.
    let replacement = Connection::session().unwrap();
    let queued = replacement
        .request_name_with_flags(name, zbus::fdo::RequestNameFlags::AllowReplacement.into())
        .unwrap();
    assert_eq!(queued, zbus::fdo::RequestNameReply::InQueue);
    assert!(first.release_name(name).unwrap());
    revoked("lock service replacement", &next);
    let fresh = acquire();
    signal(&replacement, true);
    revoked("new lock source", &fresh);
}

#[test]
fn disconnected_lock_monitor_reports_loss_without_stop() {
    let seat = Seat::default();
    seat.watch_lock(std::iter::empty());
    let deadline = Instant::now() + Duration::from_secs(1);
    while seat.get().unwrap().monitor_loss.is_none() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    let status = seat.operator("status").unwrap();
    assert_eq!(status["loss"], "lock_signal_lost");
    assert_eq!(status["control"]["owner"], "paused");
}

#[test]
fn manual_stop_survives_session_changes() {
    let seat = Seat::default();
    seat.operator("stop").unwrap();
    seat.session_changed();
    assert_eq!(
        seat.operator("status").unwrap()["control"]["owner"],
        "stopped"
    );
    assert_eq!(seat.operator("play").unwrap()["control"]["owner"], "paused");
}
