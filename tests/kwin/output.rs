//! Only reached in the lab's empty D-Bus session and virtual compositor.
#[path = "capture.rs"]
mod capture;
use super::*;
use serde_json::Value;

pub(super) struct Unlocked;
#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl Unlocked {
    fn get_active(&self) -> bool {
        capture::preflight();
        if std::path::Path::new("interrupted.txt").exists() {
            let stop = Command::new(support::BIN)
                .args(["personal", "stop"])
                .output()
                .unwrap();
            assert!(stop.status.success());
        }
        false
    }
}

pub(super) fn exercise(bus: &Connection, compositor: u32) {
    let name = "org.freedesktop.ScreenSaver";
    if pid(bus, name).is_none() {
        bus.object_server().at("/ScreenSaver", Unlocked).unwrap();
        bus.request_name(name).unwrap();
    }
    let mut server = child(support::BIN, &["personal", "serve"]);
    let call = |op: &str| {
        let out = Command::new(support::BIN)
            .args(["personal", op])
            .env("HERMES_SESSION_ID", "output")
            .env("HERMES_SESSION_PROFILE", "Lab")
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    wait(|| {
        assert!(server.try_wait().unwrap().is_none());
        (call("status")["status"] == "verified").then_some(())
    });
    let ok = |op: &str| {
        let result = call(op);
        assert_eq!(result["status"], "verified", "{op} {}", result["code"]);
        result["data"].clone()
    };

    let active: String = Proxy::new(bus, "org.kde.KWin", "/KWin", "org.kde.KWin")
        .unwrap()
        .call("activeOutputName", &())
        .unwrap();
    let other = match active.as_str() {
        "Virtual-0" => "Virtual-1",
        "Virtual-1" => "Virtual-0",
        _ => panic!("not a fixture output"),
    };
    let screen = |args: &[&str]| {
        assert_eq!(pid(bus, "org.kde.KWin"), Some(compositor));
        let output = Command::new("/usr/bin/kscreen-doctor")
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        output.stdout
    };
    let snapshot = || {
        let data: Value = serde_json::from_slice(&screen(&["-j"])).unwrap();
        let displays = data["outputs"].as_array().unwrap();
        assert_eq!(displays.len(), 2);
        assert!(
            displays
                .iter()
                .all(|d| d["name"] == active || d["name"] == other)
        );
        displays.clone()
    };
    let choose = |primary: &str, secondary: &str| {
        screen(&[
            &format!("output.{primary}.priority.1"),
            &format!("output.{secondary}.priority.2"),
        ]);
        wait(|| {
            snapshot()
                .iter()
                .any(|d| d["name"] == primary && d["priority"] == 1)
                .then_some(())
        });
    };
    snapshot();
    choose(&active, other);
    capture::exercise(bus, call);
    ok("checkout");
    let scale = |factor: u32| {
        screen(&[&format!("output.{active}.scale.{factor}")]);
        wait(|| {
            snapshot()
                .iter()
                .any(|d| d["name"] == active && d["scale"].as_f64() == Some(factor as f64))
                .then_some(())
        });
    };
    scale(2);
    scale(1);
    let status = ok("status");
    assert_eq!(
        status["control"]["owner"], "stopped",
        "checkout survived scale change and restoration"
    );
    assert_eq!(call("release")["code"], "stopped");
    ok("handback");
    assert_eq!(call("release")["code"], "stale_checkout");
    // Reject known-incompatible geometry before granting a new checkout.
    scale(2);
    let result = call("checkout");
    assert_eq!(
        result["code"], "unsupported_layout",
        "checkout {}",
        result["status"]
    );
    assert_eq!(ok("status")["control"]["owner"], "paused");
    scale(1);
    ok("checkout");
    choose(other, &active);
    choose(&active, other);
    assert!(matches!(
        call("observe")["code"].as_str(),
        Some("primary_changed" | "stopped")
    ));
    assert_eq!(
        ok("status")["control"]["owner"],
        "stopped",
        "checkout survived primary replacement"
    );
    ok("handback");
    ok("checkout");
    ok("release");
    assert_eq!(
        pid(bus, name),
        Some(std::process::id()),
        "fixture must own the guest locker"
    );
    ok("checkout");
    let file = env::current_dir().unwrap().join("interrupted.txt");
    let result = Command::new(support::BIN)
        .args(["personal", "new"])
        .arg(&file)
        .env("HERMES_SESSION_ID", "output")
        .env("HERMES_SESSION_PROFILE", "Lab")
        .output()
        .unwrap();
    let result: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(ok("status")["control"]["owner"], "stopped");
    assert_eq!(fs::metadata(file).unwrap().len(), 0);
    let children = fs::read_to_string(format!(
        "/proc/{}/task/{}/children",
        server.id(),
        server.id()
    ))
    .unwrap();
    assert!(children.trim().is_empty(), "editor launched after Stop");
    assert_eq!(result["status"], "unknown");
    assert_eq!(result["code"], "created_launch_failed");
    stop([("service", server)]);
}
