//! Deliberately change targets after observation in an isolated desktop only.
use super::{agent::DesktopState, seat::Seat, wait};
use bdesk::{accessibility::TextToolkit, checkout::Session};
use std::{env, fs, time::Instant};
use zbus::blocking::Proxy;

#[test]
#[ignore = "requires disposable staged workspace"]
fn modal_or_replaced_document_is_not_a_target() {
    let seat = Seat::default();
    let session = Session::new("codex", "fixture", "fixture").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&session, Instant::now())
        .unwrap();
    let folder = tempfile::tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap()).unwrap();
    for (action, reason) in [
        ("file_new", "document_changed"),
        ("file_open", "focus_changed"),
    ] {
        let mut state = DesktopState::start(super::backend::Target::Private).unwrap();
        let file = folder.path().join(format!("{action}.txt"));
        let opened = state
            .dispatch(&session, &seat, &proof, "new", file.to_str().unwrap(), "")
            .unwrap();
        let reference = opened["ref"].as_str().unwrap();
        let draft = state.latest(&session).unwrap();
        let control = Proxy::new(
            &state.bus,
            draft.peer.as_deref().unwrap(),
            format!("/kwrite/MainWindow_1/actions/{action}"),
            "org.qtproject.Qt.QAction",
        )
        .unwrap();
        control.call_noreply("trigger", &()).unwrap();
        wait(
            || (draft.window(&state.bus) == Err(("refused", reason))).then_some(()),
            "expected_change",
        )
        .unwrap();
        drop(control);
        assert_eq!(
            state.dispatch(
                &session,
                &seat,
                &proof,
                "type",
                reference,
                "must not appear"
            ),
            Err(("refused", reason))
        );
        assert!(matches!(
            state.dispatch(&session, &seat, &proof, "focus", "", ""),
            Err(("refused", "document_changed" | "private_focus_unavailable"))
        ));
        let controls = state.dispatch(&session, &seat, &proof, "app", "controls", "editor");
        if action == "file_new" {
            assert_eq!(controls.unwrap_err().1, "document_changed");
        } else {
            let dialog = controls.unwrap();
            assert_eq!(dialog["surface"], "dialog");
            let cancel = cancel_button(&dialog);
            // Simulate the operator dismissing the picker after discovery.
            let super::backend::Backend::Private(ws) = &state.backend else {
                panic!()
            };
            super::compatibility::chord(ws, &[9]);
            let original = state.latest(&session).unwrap();
            wait(|| original.window(&state.bus).ok(), "dismissed").unwrap();
            super::compatibility::chord(ws, &[37, 32]);
            wait(
                || (original.window(&state.bus) == Err(("refused", "focus_changed"))).then_some(()),
                "replacement",
            )
            .unwrap();
            assert!(
                state
                    .dispatch(&session, &seat, &proof, "app", "press", cancel)
                    .is_err()
            );
            let fresh = state
                .dispatch(&session, &seat, &proof, "app", "controls", "editor")
                .unwrap();
            assert_eq!(fresh["surface"], "dialog");
            editor::picker_entry(&mut state, &session, &seat, &proof, &fresh);
            let fresh = state
                .dispatch(&session, &seat, &proof, "app", "controls", "editor")
                .unwrap();
            let replacement = cancel_button(&fresh);
            assert_ne!(replacement, cancel);
            let reply = state
                .dispatch(&session, &seat, &proof, "app", "press", replacement)
                .unwrap();
            assert_eq!(reply["acknowledged"], true);
            wait(
                || {
                    state
                        .dispatch(&session, &seat, &proof, "observe", "", "")
                        .ok()
                },
                "editor_return",
            )
            .unwrap();
            assert!(
                state
                    .dispatch(&session, &seat, &proof, "app", "press", replacement)
                    .is_err()
            );
        }
        assert!(fs::read(&file).unwrap().is_empty());
    }
}

fn cancel_button(dialog: &serde_json::Value) -> &str {
    let mut buttons = dialog["controls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["role"] == "button" && c["enabled"] == true && c["name"] == "Cancel");
    let cancel = buttons.next().unwrap()["ref"].as_str().unwrap();
    assert!(buttons.next().is_none());
    cancel
}

#[test]
#[ignore = "requires disposable staged workspace"]
fn point_inside_editor() {
    use x11rb::{connection::Connection, protocol::xproto::ConnectionExt};
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "test").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let folder = tempfile::tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap()).unwrap();
    let mut desktop = DesktopState::start(super::backend::Target::Private).unwrap();
    let mut run =
        |op: &str, arg: &str, text: &str| desktop.dispatch(&who, &seat, &proof, op, arg, text);
    let file = folder.path().join("fixture.txt");
    let open = run("new", file.to_str().unwrap(), "").unwrap();
    let edit = run(
        "type",
        open["ref"].as_str().unwrap(),
        "Testing an actual cursor",
    )
    .unwrap();
    let old = edit["ref"].as_str().unwrap();
    assert!(run("point", old, "65535,4").is_err());
    let fresh = run("observe", "", "").unwrap();
    assert!(fresh["editor_size"][0].as_i64().unwrap() > 24);
    let valid = fresh["ref"].as_str().unwrap();
    let point = run("point", valid, "24,36").unwrap();
    assert!(run("point", valid, "24,36").is_err());
    let super::backend::Backend::Private(ws) = &desktop.backend else {
        panic!()
    };
    let pointer =
        ws.x.query_pointer(ws.x.setup().roots[0].root)
            .unwrap()
            .reply()
            .unwrap();
    assert_eq!(point["x"], pointer.root_x);
    assert_eq!(point["y"], pointer.root_y);
    let status = seat
        .get()
        .unwrap()
        .pointer
        .unwrap()
        .confirmed(&ws.x)
        .unwrap();
    assert_eq!(status["x"], pointer.root_x);
    assert_eq!(status["y"], pointer.root_y);
    let previous = seat.get().unwrap().pointer.unwrap();
    let (id, x, y) = super::view_test::active(ws);
    seat.get().unwrap().display = Some(ws.x.clone());
    let frame = || super::view::fixture_frame(&seat);
    assert_eq!(frame()["pointer"], point);
    seat.get().unwrap().activity =
        Some(("point", Instant::now() - std::time::Duration::from_secs(2)));
    assert_eq!(
        frame()["pointer"],
        point,
        "cursor outlives the action label"
    );
    let size = || ws.x.get_geometry(id).unwrap().reply().unwrap().height;
    let original = size();
    let resize = |height: u16| {
        let config = x11rb::protocol::xproto::ConfigureWindowAux::new().height(u32::from(height));
        ws.x.configure_window(id, &config).unwrap().check().unwrap();
        wait(|| (size() == height).then_some(()), "resize").unwrap();
    };
    resize(original - 32);
    assert_eq!(super::view_test::active(ws), (id, x, y));
    assert!(
        frame()["pointer"].is_null(),
        "cursor survived editor resize"
    );
    resize(original);
    assert!(frame()["pointer"].is_null(), "stale cue reappeared");
    assert!(previous.confirmed(&ws.x).is_some());
    // A foreign client can cover a pixel inside the same top-level frame.
    use x11rb::protocol::xproto::{CreateWindowAux, WindowClass};
    let cover = ws.x.generate_id().unwrap();
    ws.x.create_window(
        0,
        cover,
        id,
        pointer.root_x - x - 2,
        pointer.root_y - y - 2,
        5,
        5,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new(),
    )
    .unwrap()
    .check()
    .unwrap();
    ws.x.map_window(cover).unwrap().check().unwrap();
    assert!(
        previous.confirmed(&ws.x).is_none(),
        "foreign child owns this pixel"
    );
    ws.x.destroy_window(cover).unwrap().check().unwrap();
    assert!(previous.confirmed(&ws.x).is_some());
    let config = x11rb::protocol::xproto::ConfigureWindowAux::new()
        .x(x as i32 + 55)
        .y(y as i32);
    ws.x.configure_window(id, &config).unwrap().check().unwrap();
    wait(
        || (super::view_test::active(ws).1 != x).then_some(()),
        "window_move",
    )
    .unwrap();
    assert!(previous.confirmed(&ws.x).is_none());
    seat.operator("stop").unwrap();
    assert!(seat.get().unwrap().pointer.is_none());
}

mod editor;

#[test]
#[ignore = "disposable display and freshly launched private GTK fixture only"]
fn slow_child_keeps_its_original_reference() {
    use rustix::process::{Pid, Signal, kill_process};
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "slow").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let mut state = DesktopState::start(super::backend::Target::Private).unwrap();
    let opened = state
        .dispatch(&who, &seat, &proof, "app", "launch", "gtk3-widget-factory")
        .unwrap();
    let id = opened["app"].as_str().unwrap();
    // Hold only this test's new child before it can map a window. Resume it
    // before asserting results so a failed check cannot strand a frozen app.
    let [child] = state.backend.editors().as_slice() else {
        panic!()
    };
    let pid = Pid::from_child(child);
    kill_process(pid, Signal::STOP).unwrap();
    let inventory = state.dispatch(&who, &seat, &proof, "app", "list", "owned");
    let blocked = state.dispatch(&who, &seat, &proof, "app", "controls", id);
    kill_process(pid, Signal::CONT).unwrap();
    assert_eq!(inventory.unwrap()["apps"][0]["state"], "no_window");
    assert_eq!(blocked.unwrap_err().1, "controls_not_ready");
    let controls = state
        .dispatch(&who, &seat, &proof, "app", "controls", id)
        .unwrap();
    assert_eq!(controls["surface"], "window");
    assert!(
        controls["controls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["enabled"] == true)
    );
    let [same] = state.backend.editors().as_slice() else {
        panic!()
    };
    assert_eq!(Pid::from_child(same), pid);
}
mod cursor;
mod instance;
mod picker;
