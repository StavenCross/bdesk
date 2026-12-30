//! Exercise the real viewer, CLI and service together in two disposable displays.
//! Only drive the outer fixture. Changes inside must pass through viewer input.
use super::*;
use serde_json::Value;
mod editing;

#[test]
#[ignore = "staged binary and disposable outer Xvfb"]
fn viewer_service_handback() {
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let bin = env::var("BDESK_TEST_BIN").unwrap();
    let mut outer = Workspace::at_size(&prefix, "2304x1440x24").unwrap();
    let file = outer.dir.path().join("handoff.txt");
    let mut server = outer.command(&bin);
    server
        .args(["private", "serve"])
        .env("BDESK_TEST_PREFIX", &prefix);
    outer.spawn(server).unwrap();
    until(|| {
        outer
            .dir
            .path()
            .join(bdesk::package::PRIVATE)
            .join(bdesk::package::endpoint("view"))
            .exists()
    });
    let mut viewer = outer.command(&bin);
    viewer
        .arg("view")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    outer.spawn(viewer).unwrap();
    let run = |args: &[&str], text: &str| cli(&outer, &bin, "private", args, text);
    let call = |args: &[&str]| run(args, "");
    until(|| call(&["status"])["status"] == "verified");
    let ok = |args: &[&str]| {
        let response = call(args);
        assert_eq!(
            response["status"], "verified",
            "{} {}",
            args[0], response["code"]
        );
        response["data"].clone()
    };
    ok(&["checkout"]);
    let (window, x, y) = active(&outer);
    let root = outer.x.setup().roots[0].root;
    let event = |kind, code, px, py| {
        outer
            .x
            .xtest_fake_input(kind, code, 0, root, px, py, 0)
            .unwrap()
            .check()
            .unwrap()
    };
    let click = |row: i16, owner: &str| {
        if row >= 0 {
            event(6, 0, x + 20, y + 10);
            event(4, 3, 0, 0);
            event(5, 3, 0, 0);
            event(6, 0, x + 70, y + 36 + row * 36);
        } else {
            event(6, 0, x + 160, y + 160);
        }
        event(4, 1, 0, 0);
        event(5, 1, 0, 0);
        until(|| ok(&["status"])["control"]["owner"] == owner);
    };
    let opened = ok(&["new", file.to_str().unwrap()]);
    let edit = run(&["type", opened["ref"].as_str().unwrap()], "Draft");
    let old = edit["data"]["ref"].as_str().unwrap();
    let key = |code| {
        event(2, code, 0, 0);
        event(3, code, 0, 0)
    };
    thread::sleep(Duration::from_millis(300));
    // Independently sample the disposable editor area. Pause must erase
    // its pixels, and View alone must not unblock the old checkout.
    let visible = || {
        outer
            .x
            .get_image(ImageFormat::Z_PIXMAP, window, 850, 550, 160, 90, u32::MAX)
            .unwrap()
            .reply()
            .unwrap()
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] != [0; 3])
    };
    until(visible);
    click(3, "stopped");
    until(|| !visible());
    assert_eq!(call(&["save", old])["code"], "stopped");
    click(2, "stopped");
    until(visible);
    assert_eq!(call(&["checkout"])["code"], "stopped");
    assert_eq!(fs::metadata(&file).unwrap().len(), 0);
    click(1, "paused");
    click(-1, "human");
    until(|| ready_to_type(&outer, window));
    assert_eq!(call(&["save", old])["status"], "refused");
    assert_eq!(call(&["checkout"])["status"], "refused");
    key(38); // a
    thread::sleep(Duration::from_millis(150));
    click(1, "paused");
    ok(&["checkout"]);
    assert_eq!(call(&["save", old])["code"], "observe_again");
    let changed = ok(&["observe"]);
    assert_eq!(changed["characters"], 6);
    assert_eq!(changed["handoff"]["change"], "unknown");
    assert!(ok(&["observe"]).get("handoff").is_none());
    assert!(fs::read(&file).unwrap().is_empty());
    click(-1, "human");
    until(|| ready_to_type(&outer, window));
    // KWrite can merge both writers into one Undo. Remove only the new key.
    key(22); // Backspace
    thread::sleep(Duration::from_millis(150));
    click(1, "agent");
    let restored = ok(&["observe"]);
    assert_eq!(restored["characters"], 5);
    ok(&["save", restored["ref"].as_str().unwrap()]);
    assert_eq!(fs::read(&file).unwrap(), b"Draft\n");
    // Only the disposable outer display repeats a held key. Its real
    // repeat events must reach the editor through the running viewer.
    use x11rb::protocol::xproto::{AutoRepeatMode, ChangeKeyboardControlAux};
    let repeat = ChangeKeyboardControlAux::new().auto_repeat_mode(AutoRepeatMode::ON);
    outer
        .x
        .change_keyboard_control(&repeat)
        .unwrap()
        .check()
        .unwrap();
    click(-1, "human");
    until(|| ready_to_type(&outer, window));
    until(|| ready_to_type(&outer, window));
    event(2, 38, 0, 0);
    thread::sleep(Duration::from_millis(1100));
    event(3, 38, 0, 0);
    thread::sleep(Duration::from_millis(150));
    click(1, "agent");
    assert!(ok(&["observe"])["characters"].as_u64().unwrap() > 6);
    assert_eq!(fs::read(file).unwrap(), b"Draft\n");
    editing::handoff(&outer, &bin, run, || {
        click(-1, "human");
        until(|| ready_to_type(&outer, window));
        key(38);
        thread::sleep(Duration::from_millis(150));
        click(1, "agent");
    });
    ok(&["release"]);
}

// A private transport failure must not remove the personal emergency stop.
#[test]
#[ignore = "isolated viewer display, staged binary and fixture operator"]
fn viewer_personal_after_private_loss() {
    verify_panel(Transport::Lost);
}

#[test]
#[ignore = "isolated viewer display and fixture operator without private service"]
fn viewer_personal_without_private_service() {
    verify_panel(Transport::Absent);
}

#[test]
#[ignore = "private fixture socket accepts requests but sends no replies"]
fn viewer_personal_during_private_stall() {
    verify_panel(Transport::Stalled);
}
enum Transport {
    Absent,
    Lost,
    Stalled,
}
fn verify_panel(transport: Transport) {
    let connected = !matches!(transport, Transport::Absent);
    use std::os::unix::fs::PermissionsExt;
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let bin = env::var("BDESK_TEST_BIN").unwrap();
    let mut outer = Workspace::at_size(&prefix, "2304x1440x24").unwrap();
    let personal = personal_panel(&outer);
    let who = bdesk::checkout::Session::new("codex", "Test", "one").unwrap();
    let proof = personal
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let action = personal.begin(&who, &proof, "save").unwrap();
    let folder = outer.dir.path().join(bdesk::package::PRIVATE);
    fs::create_dir(&folder).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    let listener = connected
        .then(|| UnixListener::bind(folder.join(bdesk::package::endpoint("view"))).unwrap());
    let mut viewer = outer.command(&bin);
    viewer
        .arg("view")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    outer.spawn(viewer).unwrap();
    let stream = listener.as_ref().map(|listener| listener.accept().unwrap());
    let (_, x, y) = active(&outer);
    if matches!(transport, Transport::Lost) {
        drop(stream);
    }
    thread::sleep(Duration::from_millis(320));
    let click = |offset: i16| {
        panel_button(&outer, x, y, offset);
    };
    let owner = |name: &str| personal.operator("status").unwrap()["control"]["owner"] == name;
    let start = Instant::now();
    click(155);
    until(|| owner("stopped"));
    let elapsed = start.elapsed();
    eprintln!("personal_stop_ms={}", elapsed.as_millis());
    assert!(elapsed < Duration::from_secs(1));
    assert_eq!(personal.operator("status").unwrap()["in_flight"], "save");
    assert!(personal.begin(&who, &proof, "append").is_err());
    drop(action);
    thread::sleep(Duration::from_millis(400));
    click(349);
    until(|| owner("paused"));
    assert!(personal.begin(&who, &proof, "append").is_err());
    let Some(listener) = listener else { return };
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

pub(super) fn cli(outer: &Workspace, bin: &str, target: &str, args: &[&str], text: &str) -> Value {
    let mut child = outer
        .command(bin)
        .env("HERMES_PROFILE_NAME", "Lab")
        .env("HERMES_SESSION_ID", "fixture")
        .arg(target)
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

pub(super) fn panel_button(outer: &Workspace, x: i16, y: i16, offset: i16) {
    let root = outer.x.setup().roots[0].root;
    let yy = if offset < 250 { 180 } else { 216 };
    for (kind, code, px, py) in [
        (6, 0, x + 20, y + 10),
        (4, 3, 0, 0),
        (5, 3, 0, 0),
        (6, 0, x + 70, y + yy),
        (4, 1, 0, 0),
        (5, 1, 0, 0),
    ] {
        outer
            .x
            .xtest_fake_input(kind, code, 0, root, px, py, 0)
            .unwrap()
            .check()
            .unwrap();
    }
}

#[test]
#[ignore = "cold Openbox startup on disposable Xvfb"]
fn manager_initializes_window_list_before_launch() {
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    for _ in 0..8 {
        let ws = Workspace::start(&prefix).unwrap();
        let root = ws.x.setup().roots[0].root;
        let atom =
            ws.x.intern_atom(false, b"_NET_CLIENT_LIST")
                .unwrap()
                .reply()
                .unwrap()
                .atom;
        let p =
            ws.x.get_property(false, root, atom, AtomEnum::WINDOW, 0, 0)
                .unwrap()
                .reply()
                .unwrap();
        assert_eq!(p.format, 32, "initial window list missing");
    }
}
