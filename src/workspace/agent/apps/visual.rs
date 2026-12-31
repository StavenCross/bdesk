//! Only a synthetic, owned X client on a disposable private display.
use super::*;
use crate::workspace::view_test;
use x11rb::{connection::Connection, protocol::xproto::ConnectionExt};
#[test]
#[ignore = "isolated Xvfb and Openbox with xmessage"]
fn visual_fallback() {
    let mut state = DesktopState::start(Target::Private).unwrap();
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "visual").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let Backend::Private(ws) = &mut state.backend else {
        panic!()
    };
    let mut cmd = ws.command("/usr/bin/xmessage");
    cmd.args([
        "-geometry",
        "260x104",
        "-buttons",
        "Leave:10,Keep:11",
        "Select Keep.",
    ]);
    let child = cmd.spawn().unwrap();
    let pid = child.id();
    ws.editors.0.push(child);
    state.apps.push(App {
        session: None,
        owner: who.clone(),
        id: "fixture".into(),
        pid,
        name: "synthetic".into(),
    });
    let window = wait(|| Window::focused(&ws.x, pid).ok(), "message").unwrap();
    assert_eq!(state.desktop.editable(pid).err(), Some("no_app"));
    assert!(Window::focused(&ws.x, pid + 1).is_err());
    let (window_id, left, top) = view_test::active(ws);
    let area = (i32::from(left), i32::from(top), 260, 104);
    assert!(window.crop(&ws.x, area, "1,0,260,104").is_err());
    let image = window.crop(&ws.x, area, "0,0,260,104").unwrap();
    assert!(image.starts_with(b"\x89PNG"));
    use x11rb::protocol::xproto::{CreateWindowAux, WindowClass};
    let overlay = ws.x.generate_id().unwrap();
    ws.x.create_window(
        0,
        overlay,
        ws.x.setup().roots[0].root,
        left + 40,
        top + 40,
        15,
        15,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().override_redirect(1),
    )
    .unwrap()
    .check()
    .unwrap();
    ws.x.map_window(overlay).unwrap().check().unwrap();
    assert!(Window::focused(&ws.x, pid).is_ok());
    assert!(window.crop(&ws.x, area, "0,0,260,104").is_err());
    ws.x.reparent_window(overlay, window_id, 40, 40)
        .unwrap()
        .check()
        .unwrap();
    ws.x.map_window(overlay).unwrap().check().unwrap();
    assert!(
        window.crop(&ws.x, area, "0,0,260,104").is_err(),
        "foreign child"
    );
    ws.x.destroy_window(overlay).unwrap().check().unwrap();
    assert!(window.crop(&ws.x, area, "0,0,260,104").is_ok());
    // Use the same dispatcher as real clients even without an accessibility tree.
    let mut call =
        |op: &str, arg: &str, body: &str| state.dispatch(&who, &seat, &proof, op, arg, body);
    let report = call("app", "window", "fixture").unwrap();
    assert_eq!(report["width"], 260);
    assert_eq!(report["height"], 104);
    let reference = report["ref"].as_str().unwrap();
    assert!(
        call("crop", reference, "0,0,260,104").unwrap()["png"]
            .as_str()
            .unwrap()
            .starts_with("iVBOR")
    );
    assert!(call("click", reference, "93,87").is_err());
    let fresh = call("app", "window", "fixture").unwrap();
    call("click", fresh["ref"].as_str().unwrap(), "93,87").unwrap();
    let child = state.backend.editors().last_mut().unwrap();
    assert_eq!(
        wait(|| child.try_wait().ok().flatten(), "dialog_exit")
            .unwrap()
            .code(),
        Some(11)
    );
}

#[test]
#[ignore = "two GTK top levels in one private client process"]
fn ambiguous_same_process_focus_is_refused() {
    let mut state = DesktopState::start(Target::Private).unwrap();
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "windows").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let Backend::Private(ws) = &mut state.backend else {
        panic!()
    };
    let file = ws.dir.path().join("two.ui");
    let win = |id: &str| {
        format!(
            r#"<object class="GtkWindow" id="{id}"><property name="visible">True</property><property name="title">Same title</property></object>"#
        )
    };
    fs::write(
        &file,
        format!("<interface>{}{}</interface>", win("a"), win("b")),
    )
    .unwrap();
    let mut cmd = ws.command("/usr/bin/gtk-builder-tool");
    cmd.args(["preview", "--id=b"]).arg(file);
    let child = cmd.spawn().unwrap();
    let pid = child.id();
    ws.editors.0.push(child);
    state.apps.push(App {
        session: None,
        owner: who.clone(),
        id: "pair".into(),
        pid,
        name: "fixture".into(),
    });
    wait(
        || {
            let count = ws
                .root_windows(b"_NET_CLIENT_LIST", 128)?
                .value32()?
                .filter(|w| Window::owned(&ws.x, *w, pid).is_some())
                .count();
            (count == 2)
                .then(|| Window::focused(&ws.x, pid).ok())
                .flatten()
        },
        "two_clients",
    )
    .unwrap();
    let active = view_test::active(ws).0;
    assert_eq!(
        state.dispatch(&who, &seat, &proof, "app", "web", "pair"),
        Err(("refused", "ambiguous_window"))
    );
    let result = state.dispatch(&who, &seat, &proof, "app", "focus", "pair");
    assert_eq!(result, Err(("refused", "private_focus_unavailable")));
    let Backend::Private(ws) = &state.backend else {
        panic!()
    };
    assert_eq!(view_test::active(ws).0, active);
}
