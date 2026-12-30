//! Only inside the verified KWin guest. Keep native clipboard clients on its
//! Wayland socket and direct synthetic events to the focused viewer alone.
use super::{support::BIN, *};
use std::io::Write;
use x11rb::protocol::xproto::*;

fn copy(text: &str) {
    let mut child = Command::new("/usr/bin/wl-copy")
        .args(["--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
    wait(|| (paste() == text.as_bytes()).then_some(()));
}
fn paste() -> Vec<u8> {
    Command::new("/usr/bin/timeout")
        .args(["2", "/usr/bin/wl-paste", "-n"])
        .output()
        .unwrap()
        .stdout
}

pub(super) fn exercise(x: &x11rb::rust_connection::RustConnection, root: u32) {
    assert_eq!(env::var("WAYLAND_DISPLAY").unwrap(), "wayland-guest");
    let private = || {
        let mut cmd = Command::new(BIN);
        cmd.env("HERMES_SESSION_PROFILE", "synthetic")
            .env("HERMES_SESSION_ID", "clipboard")
            .arg("private");
        cmd
    };
    let call = |args: &[&str]| {
        let out = private().args(args).output().unwrap();
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let mut server = private()
        .arg("serve")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    wait(|| (call(&["status"])["status"] == "verified").then_some(()));
    assert_eq!(call(&["checkout"])["status"], "verified");
    let path = env::current_dir().unwrap().join("note.txt");
    assert_eq!(call(&["new", path.to_str().unwrap()])["status"], "verified");
    let mut viewer = Command::new(BIN)
        .arg("view")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let focus = || x.get_input_focus().unwrap().reply().unwrap().focus;
    let window = wait(|| {
        let w = focus();
        if w <= 1 {
            return None;
        }
        let class = x
            .get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64)
            .ok()?
            .reply()
            .ok()?;
        let width = x.get_geometry(w).ok()?.reply().ok()?.width;
        (width >= 820 && class.value == b"bdesk\0Bdesk\0").then_some(w)
    });
    // Include KWrite’s final line break so both checks compare exact bytes.
    let text = "First line\nΚαλημέρα ☀\n";
    let clip = x
        .intern_atom(false, b"CLIPBOARD")
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    copy(text);
    wait(|| (x.get_selection_owner(clip).ok()?.reply().ok()?.owner != 0).then_some(()));
    thread::sleep(Duration::from_millis(400));
    for response_type in [BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT] {
        let e = ButtonPressEvent {
            response_type,
            detail: 1,
            root,
            event: window,
            event_x: 350,
            event_y: 240,
            same_screen: true,
            ..Default::default()
        };
        x.send_event(
            false,
            window,
            EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE,
            e,
        )
        .unwrap()
        .check()
        .unwrap();
    }
    let human = || call(&["status"])["data"]["control"]["owner"] == "human";
    wait(|| human().then_some(()));
    wait(|| {
        let stripe = x
            .get_image(ImageFormat::Z_PIXMAP, window, 99, 51, 1, 1, u32::MAX)
            .ok()?
            .reply()
            .ok()?;
        (stripe.data[..3] == [185, 223, 95]).then_some(())
    });
    let chord = |key: u8| {
        assert_eq!(focus(), window);
        assert!(human());
        let ctrl = KeyButMask::CONTROL;
        for (detail, response_type, state) in [
            (37, KEY_PRESS_EVENT, KeyButMask::default()),
            (key, KEY_PRESS_EVENT, ctrl),
            (key, KEY_RELEASE_EVENT, ctrl),
            (37, KEY_RELEASE_EVENT, ctrl),
        ] {
            let e = KeyPressEvent {
                response_type,
                detail,
                root,
                event: window,
                state,
                same_screen: true,
                ..Default::default()
            };
            x.send_event(
                false,
                window,
                EventMask::KEY_PRESS | EventMask::KEY_RELEASE,
                e,
            )
            .unwrap()
            .check()
            .unwrap();
            thread::sleep(Duration::from_millis(18));
        }
    };
    chord(55); // Paste from Wayland.
    thread::sleep(Duration::from_millis(350));
    chord(39); // Save to verify the private editor actually received the text.
    wait(|| (fs::read(&path).ok()? == text.as_bytes()).then_some(()));
    chord(38); // Select all.
    copy("sentinel"); // A stale Wayland clipboard must not satisfy the return check.
    chord(54);
    wait(|| (paste() == text.as_bytes()).then_some(()));
    chord(25); // Close the saved guest note before tearing down its display.
    thread::sleep(Duration::from_millis(500));
    for child in [&mut viewer, &mut server] {
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
