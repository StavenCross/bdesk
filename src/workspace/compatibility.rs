//! Synthetic clipboard owners on two authenticated private displays only.
use super::*;
use bdesk::accessibility::Desktop;
use x11rb::protocol::{xproto::MapState, xtest::ConnectionExt as _};

pub(super) fn chord(ws: &Workspace, keys: &[u8]) {
    for &key in keys {
        ws.x.xtest_fake_input(2, key, 0, 0, 0, 0, 0)
            .unwrap()
            .check()
            .unwrap()
    }
    for &key in keys.iter().rev() {
        ws.x.xtest_fake_input(3, key, 0, 0, 0, 0, 0)
            .unwrap()
            .check()
            .unwrap()
    }
}
pub(super) fn popup(ws: &Workspace) -> bool {
    let root = ws.x.setup().roots[0].root;
    ws.x.query_tree(root)
        .unwrap()
        .reply()
        .unwrap()
        .children
        .into_iter()
        .any(|w| {
            ws.x.get_window_attributes(w)
                .unwrap()
                .reply()
                .is_ok_and(|a| a.override_redirect && a.map_state == MapState::VIEWABLE)
                && ws
                    .x
                    .get_geometry(w)
                    .unwrap()
                    .reply()
                    .is_ok_and(|g| g.width > 70 && g.height > 70)
        })
}
fn owner(ws: &Workspace) -> u32 {
    let atom =
        ws.x.intern_atom(false, b"CLIPBOARD")
            .unwrap()
            .reply()
            .unwrap()
            .atom;
    ws.x.get_selection_owner(atom)
        .unwrap()
        .reply()
        .unwrap()
        .owner
}
pub(super) fn start(text: &str) -> Workspace {
    let mut ws = Workspace::start(&bdesk::package::native().unwrap()).unwrap();
    let desktop = wait(|| Desktop::on_address(&ws.bus).ok(), "bus").unwrap();
    ws.spawn(ws.command("/usr/libexec/at-spi2-registryd"))
        .unwrap();
    let file = ws.dir.path().join("fixture.txt");
    fs::write(&file, b"").unwrap();
    let mut kwrite = ws.command("/usr/bin/kwrite");
    kwrite.arg(file);
    let pid = ws.spawn(kwrite).unwrap();
    let editor = wait(|| desktop.editable(pid).ok(), "editor").unwrap();
    editor.replace(text).unwrap();
    assert_eq!(editor.text().unwrap(), text);
    assert!(!popup(&ws));
    chord(&ws, &[64, 41]); // Alt+F
    wait(|| popup(&ws).then_some(()), "menu_open").unwrap();
    chord(&ws, &[9]);
    wait(|| (!popup(&ws)).then_some(()), "menu_close").unwrap();
    assert_eq!(owner(&ws), 0);
    chord(&ws, &[37, 38]); // Ctrl+A
    chord(&ws, &[37, 54]); // Ctrl+C
    wait(|| (owner(&ws) != 0).then_some(()), "copy").unwrap();
    ws
}
#[test]
#[ignore = "two disposable displays, staged window manager and Zenity"]
fn menus_clipboard_and_gtk() {
    let mut a = start("One");
    let mut b = start("Two");
    assert_ne!(a.display, b.display);
    for (ws, expected) in [(&mut a, "One"), (&mut b, "Two")] {
        let mut prompt = ws.command("/usr/bin/zenity");
        prompt
            .args(["--entry", "--text=Fixture"])
            .env("GTK_A11Y", "atspi")
            .stdout(Stdio::piped());
        let pid = ws.spawn(prompt).unwrap();
        // GTK does not expose the same enabled-state bits as Qt. This is a
        // viewer input compatibility check, independent of semantic editing.
        let property =
            ws.x.intern_atom(false, b"_NET_WM_PID")
                .unwrap()
                .reply()
                .unwrap()
                .atom;
        let focused = || {
            let w = super::view_test::active(ws).0;
            let keyboard = ws.x.get_input_focus().ok()?.reply().ok()?.focus;
            // GTK places X focus on an input child. Only its active top-level
            // carries the process property. Refuse unrelated focused windows.
            if keyboard != w && ws.x.query_tree(keyboard).ok()?.reply().ok()?.parent != w {
                return None;
            }
            let owner =
                ws.x.get_property(
                    false,
                    w,
                    property,
                    x11rb::protocol::xproto::AtomEnum::CARDINAL,
                    0,
                    1,
                )
                .ok()?
                .reply()
                .ok()?
                .value32()?
                .next()?;
            (owner == pid).then_some(w)
        };
        let window = wait(focused, "dialog_focus").unwrap();
        chord(ws, &[37, 55]); // Ctrl+V
        // X11 transfers clipboard data asynchronously between applications.
        thread::sleep(Duration::from_millis(150));
        assert_eq!(focused(), Some(window));
        chord(ws, &[36]); // Enter
        let child = ws.children.0.last_mut().unwrap();
        assert!(
            wait(|| child.try_wait().ok().flatten(), "dialog_exit")
                .unwrap()
                .success()
        );
        let mut value = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut value)
            .unwrap();
        assert_eq!(value.trim_end(), expected);
    }
}

// Compare a window-addressed event with the desktop-wide guest portal result.
// This test never connects to the host display.
#[test]
#[ignore = "two target processes on one disposable X server"]
fn directed_window_events() {
    use x11rb::protocol::xproto::{EventMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, KeyPressEvent};
    let mut ws = Workspace::start(&bdesk::package::native().unwrap()).unwrap();
    let desktop = wait(|| Desktop::on_address(&ws.bus).ok(), "bus").unwrap();
    ws.spawn(ws.command("/usr/libexec/at-spi2-registryd"))
        .unwrap();
    let launch = |ws: &mut Workspace, name: &str| {
        let file = ws.dir.path().join(name);
        fs::write(&file, b"").unwrap();
        let mut kwrite = ws.command("/usr/bin/kwrite");
        kwrite.arg(file);
        let pid = ws.spawn(kwrite).unwrap();
        let editor = wait(|| desktop.editable(pid).ok(), "ready").unwrap();
        let window = super::view_test::active(ws).0;
        assert_eq!(
            ws.x.get_input_focus().unwrap().reply().unwrap().focus,
            window
        );
        (window, editor)
    };
    let (first_window, first) = launch(&mut ws, "a.txt");
    let root = ws.x.setup().roots[0].root;
    let direct = |ws: &Workspace, key: u8| {
        for response_type in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
            let event = KeyPressEvent {
                response_type,
                detail: key,
                event: first_window,
                root,
                same_screen: true,
                ..Default::default()
            };
            ws.x.send_event(false, first_window, EventMask::NO_EVENT, event)
                .unwrap()
                .check()
                .unwrap();
        }
    };
    direct(&ws, 38);
    wait(
        || (first.text().ok()?.as_str() == "a").then_some(()),
        "addressed_key",
    )
    .unwrap();
    direct(&ws, 56);
    direct(&ws, 54);
    wait(
        || (first.text().ok()?.as_str() == "abc").then_some(()),
        "verify",
    )
    .unwrap();
    for _ in 0..36 {
        direct(&ws, 38)
    }
    wait(
        || (first.text().ok()?.len() == 39).then_some(()),
        "long_line",
    )
    .unwrap();
    let (left, top, _, _) = first.bounds().unwrap();
    let origin =
        ws.x.translate_coordinates(first_window, root, 0, 0)
            .unwrap()
            .reply()
            .unwrap();
    let pos = |x: i16| (left as i16 + x, top as i16 + 8);
    let send = |kind, detail, x: i16, state: u16| {
        let (root_x, root_y) = pos(x);
        let event = KeyPressEvent {
            response_type: kind,
            detail,
            event: first_window,
            root,
            same_screen: true,
            root_x,
            root_y,
            event_x: root_x - origin.dst_x,
            event_y: root_y - origin.dst_y,
            state: state.into(),
            ..Default::default()
        };
        ws.x.send_event(false, first_window, EventMask::NO_EVENT, event)
            .unwrap()
            .check()
            .unwrap();
    };
    let physical = || {
        let p = ws.x.query_pointer(root).unwrap().reply().unwrap();
        (p.root_x, p.root_y, p.mask)
    };
    let pointer = physical();
    send(4, 1, 80, 0);
    send(6, 0, 135, 256);
    send(5, 1, 135, 256);
    let directed = wait(
        || first.selection().ok().filter(|(a, b)| a < b),
        "addressed_drag",
    )
    .unwrap();
    assert_eq!(physical(), pointer);
    send(4, 1, 80, 0);
    send(5, 1, 80, 256);
    wait(
        || matches!(first.selection(), Err("selection_empty")).then_some(()),
        "addressed_click",
    )
    .unwrap();
    assert_eq!(physical(), pointer);
    // Compare against the authenticated virtual pointer in this test only.
    for (kind, code, x) in [(6, 0, 80), (4, 1, 80), (6, 0, 135), (5, 1, 135)] {
        let (a, b) = pos(x);
        ws.x.xtest_fake_input(kind, code, 0, root, a, b, 0)
            .unwrap()
            .check()
            .unwrap();
    }
    let standard = wait(|| first.selection().ok(), "standard_drag").unwrap();
    assert_eq!(directed, standard);
    chord(&ws, &[37, 38]);
    wait(
        || (first.selection() == Ok((0, 39))).then_some(()),
        "select_all",
    )
    .unwrap();
    let (second_window, second) = launch(&mut ws, "b.txt");
    assert_ne!(first_window, second_window);
    // Prove that a raw addressed event can reach the old, now inactive
    // application. Production still has to guard focus before dispatch.
    direct(&ws, 56);
    wait(
        || (first.text().ok()?.as_str() == "b").then_some(()),
        "inactive_destination",
    )
    .unwrap();
    assert!(second.text().unwrap().is_empty());
    assert_eq!(super::view_test::active(&ws).0, second_window);
}

mod gtk;

mod collections;
mod controls;

mod electron;
