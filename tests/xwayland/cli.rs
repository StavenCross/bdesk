//! Called after isolated_xwayland validates the private bus and guest output.
use super::support::BIN;
use super::*;
use serde_json::Value;
use std::io::Write;
struct Unlocked;
#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl Unlocked {
    fn get_active(&self) -> bool {
        false
    }
}
fn cmd(mode: &str) -> Command {
    let mut c = Command::new(BIN);
    c.arg(mode)
        .env("QT_QPA_PLATFORM", "wayland")
        .env("HERMES_SESSION_PROFILE", "Lab")
        .env("HERMES_SESSION_ID", "directed");
    c
}
fn call(args: &[&str], text: &str) -> Value {
    let mut child = cmd("personal")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap()
}
fn ok(args: &[&str], text: &str) -> Value {
    let result = call(args, text);
    assert_eq!(
        result["status"], "verified",
        "{} {}",
        args[0], result["code"]
    );
    result["data"].clone()
}
fn reference(v: &Value) -> &str {
    v["ref"].as_str().unwrap()
}
pub(super) fn exercise(bus: &Connection, set: impl Fn(&str)) {
    assert_eq!(env::var("WAYLAND_DISPLAY").unwrap(), "wayland-guest");
    let screen = |arg: &str| {
        Command::new("/usr/bin/kscreen-doctor")
            .env("QT_QPA_PLATFORM", "wayland")
            .arg(arg)
            .output()
            .unwrap()
    };
    let layout: Value = serde_json::from_slice(&screen("-j").stdout).unwrap();
    assert_eq!(layout["outputs"].as_array().unwrap().len(), 1);
    assert_eq!(layout["outputs"][0]["name"], "Virtual-0");
    assert!(screen("output.Virtual-0.priority.1").status.success());
    bus.object_server().at("/ScreenSaver", Unlocked).unwrap();
    bus.request_name("org.freedesktop.ScreenSaver").unwrap();
    use std::os::unix::process::CommandExt;
    let mut server = cmd("personal")
        .process_group(0)
        .arg("serve")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    wait(|| {
        assert!(server.try_wait().unwrap().is_none());
        (call(&["status"], "")["status"] == "verified").then_some(())
    });
    assert_eq!(
        fs::read_link(format!("/proc/{}/exe", server.id())).unwrap(),
        fs::canonicalize(BIN).unwrap()
    );
    ok(&["checkout"], "");
    wait(|| (ok(&["status"], "")["indicator"] == "shown").then_some(()));
    assert_ne!(ok(&["status"], "")["gesture_configured"], true);
    mixed::existing_apps();
    mixed::native_window(bus);
    let path = env::current_dir().unwrap().join("directed.txt");
    let open = ok(&["new-x11", path.to_str().unwrap()], "");
    assert_eq!(open["directed"], true);
    let text = "Example Domain — documentation";
    let typed = ok(&["type", reference(&open)], text);
    let typed = hover_new(&typed, server.id());
    let drag = ok(&["drag", reference(&typed), "10,8:75,8"], "");
    assert!(drag["selection"].is_array());
    let visible = || (ok(&["status"], "")["gesture_configured"] == true).then_some(());
    wait(visible);
    thread::sleep(Duration::from_millis(1000));
    assert!(visible().is_some(), "confirmed point must survive idle");
    move_after_drag();
    assert_eq!(
        call(&["click", reference(&drag), "68,8"], "")["code"],
        "foreground_changed"
    );
    let fresh = ok(&["observe"], "");
    let inside = ok(&["click", reference(&fresh), "68,8"], "");
    let inserted = ok(&["key", reference(&inside)], "x");
    let at = inside["caret"].as_u64().unwrap() as usize;
    assert!(at > 0 && at < 14);
    let mut expected = text.to_owned();
    expected.insert(at, 'x');
    ok(&["save", reference(&inserted)], "");
    wait(|| (fs::read_to_string(&path).ok()? == format!("{expected}\n")).then_some(()));
    let saved = ok(&["observe"], "");
    let positioned = ok(&["click", reference(&saved), "35,8"], "");
    assert_ne!(positioned["caret"], inside["caret"]);
    let selected = ok(&["drag", reference(&positioned), "10,8:75,8"], "");
    let range = selected["selection"].as_array().unwrap();
    let start = range[0].as_u64().unwrap() as usize;
    let end = range[1].as_u64().unwrap() as usize;
    expected.replace_range(start..end, "y");
    let replaced = ok(&["key", reference(&selected)], "y");
    ok(&["save", reference(&replaced)], "");
    wait(|| (fs::read_to_string(&path).ok()? == format!("{expected}\n")).then_some(()));
    let saved = ok(&["observe"], "");
    let restored = ok(&["type", reference(&saved)], text);
    let drag = ok(&["drag", reference(&restored), "10,8:75,8"], "");
    let click = ok(&["click", reference(&drag), "220,8"], "");
    assert!(click["selection"].is_null());
    wait(visible);
    support::personal_stop(env::var_os("XDG_RUNTIME_DIR").unwrap());
    assert_ne!(ok(&["status"], "")["gesture_configured"], true);
    ok(&["handback"], "");
    ok(&["checkout"], "");
    wait(|| (ok(&["status"], "")["indicator"] == "shown").then_some(()));
    assert_ne!(ok(&["status"], "")["gesture_configured"], true);
    let click = ok(&["observe"], "");
    let key = ok(&["key", reference(&click)], "x");
    ok(&["save", reference(&key)], "");
    assert_eq!(fs::read(&path).unwrap(), format!("{text}x\n").as_bytes());
    let clean = ok(&["observe"], "");
    ok(&["close", reference(&clean)], "");
    let reopened = ok(&["reopen"], "");
    ok(&["close", reference(&reopened)], "");
    mixed::mixed_workflow();
    mixed::full_note();
    // Simulate a human changing a separate unsaved note during takeover.
    let second = env::current_dir().unwrap().join("takeover.txt");
    let draft = ok(&["new-x11", second.to_str().unwrap()], "");
    let old = ok(&["type", reference(&draft)], "Agent");
    support::personal_stop(env::var_os("XDG_RUNTIME_DIR").unwrap());
    let pid = fs::read_to_string(format!(
        "/proc/{}/task/{}/children",
        server.id(),
        server.id()
    ))
    .unwrap()
    .trim()
    .parse::<u32>()
    .unwrap();
    let desktop = bdesk::accessibility::Desktop::connect().unwrap();
    let editor = desktop.editable(pid).unwrap();
    editor
        .append_checked(
            bdesk::accessibility::TextToolkit::Qt,
            "Agent",
            " human",
            || Ok(()),
        )
        .unwrap();
    ok(&["handback"], "");
    ok(&["checkout"], "");
    wait(|| (ok(&["status"], "")["indicator"] == "shown").then_some(()));
    assert_ne!(ok(&["status"], "")["gesture_configured"], true);
    assert_eq!(
        call(&["key", reference(&old)], "x")["code"],
        "observe_again"
    );
    let fresh = ok(&["observe"], "");
    ok(&["append", reference(&fresh)], " reconciled");
    assert_eq!(editor.text().unwrap(), "Agent human reconciled");
    assert!(fs::read(second).unwrap().is_empty());
    sleep_during_checkout(set, server.id(), pid);
    ok(&["release"], "");
    // End only this guest's service and its two unsaved synthetic editors
    // before the virtual display disappears underneath those clients.
    use rustix::process::{Pid, Signal, kill_process_group};
    kill_process_group(Pid::from_child(&server), Signal::TERM).unwrap();
    server.wait().unwrap();
    eprintln!("guest CLI drag click key save close verified");
}

mod hover;
use hover::hover_new;

// Only the XWayland display created by the virtual test compositor.
fn move_after_drag() {
    use x11rb::{
        connection::Connection as _,
        protocol::xproto::{ConfigureWindowAux, ConnectionExt},
    };
    let (x, screen) = x11rb::connect(None).unwrap();
    let id = x.get_input_focus().unwrap().reply().unwrap().focus;
    let root = x.setup().roots[screen].root;
    let pos = || {
        x.translate_coordinates(id, root, 0, 0)
            .unwrap()
            .reply()
            .unwrap()
            .dst_x
    };
    let before = pos();
    let next = if before > 80 {
        before - 50
    } else {
        before + 50
    };
    let start = Instant::now();
    x.configure_window(id, &ConfigureWindowAux::new().x(i32::from(next)))
        .unwrap()
        .check()
        .unwrap();
    wait(|| (pos() != before).then_some(()));
    wait(|| (ok(&["status"], "")["gesture_configured"] != true).then_some(()));
    eprintln!(
        "guest gesture invalidated after move in {} ms",
        start.elapsed().as_millis()
    );
    assert!(start.elapsed() < Duration::from_millis(400));
}

mod mixed;

// Check the effect via the original accessibility node even if wake leaves
// the guest editor without focus. Never activate a window to make it pass.
fn sleep_during_checkout(set: impl Fn(&str), server: u32, prior: u32) {
    let path = env::current_dir().unwrap().join("sleep.txt");
    let draft = ok(&["new-x11", path.to_str().unwrap()], "");
    let old = ok(&["type", reference(&draft)], "Agent");
    assert_eq!(old["directed"], true);
    let children = fs::read_to_string(format!("/proc/{server}/task/{server}/children")).unwrap();
    let pid = children
        .split_whitespace()
        .map(|s| s.parse::<u32>().unwrap())
        .find(|p| *p != prior)
        .unwrap();
    let desktop = bdesk::accessibility::Desktop::connect().unwrap();
    let editor = desktop.editable(pid).unwrap();
    assert_eq!(editor.text().unwrap(), "Agent");
    set("off");
    let asleep = call(&["key", reference(&old)], "x");
    assert_eq!(asleep["status"], "refused");
    set("on");
    assert_eq!(
        call(&["key", reference(&old)], "x")["code"],
        "stale_checkout"
    );
    ok(&["checkout"], "");
    wait(|| (ok(&["status"], "")["indicator"] == "shown").then_some(()));
    assert_ne!(ok(&["status"], "")["gesture_configured"], true);
    assert_eq!(
        call(&["key", reference(&old)], "x")["code"],
        "observe_again"
    );
    let observed = call(&["observe"], "");
    assert_eq!(observed["code"], "focus_changed");
    assert_eq!(editor.text().unwrap(), "Agent");
    assert!(fs::read(path).unwrap().is_empty());
    eprintln!(
        "guest sleeping refusal {}, stale authority revoked and text preserved",
        asleep["code"]
    );
}
