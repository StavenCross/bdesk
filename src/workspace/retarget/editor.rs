//! Independent edits and window closure during manual takeover.
use super::*;
use crate::workspace::{
    backend::{Backend, Target},
    wait_for_exit,
};

pub(super) fn picker_entry(
    state: &mut DesktopState,
    who: &Session,
    seat: &Seat,
    proof: &str,
    fresh: &serde_json::Value,
) {
    fn field(data: &serde_json::Value) -> &str {
        let mut entries = data["controls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["role"] == "entry" && c["focused"] == true);
        let entry = entries.next().expect("focused picker entry");
        assert!(entries.next().is_none());
        entry["ref"].as_str().unwrap()
    }
    // Change only the selection, keeping the same native window and field.
    let Backend::Private(ws) = &state.backend else {
        panic!()
    };
    super::super::compatibility::chord(ws, &[115]);
    let typed = state
        .dispatch(who, seat, proof, "type", field(fresh), "Fixture-Ω.txt")
        .unwrap();
    assert_eq!(typed["filled"], true);
}

#[test]
#[ignore = "requires disposable staged workspace"]
fn ordinary_edit_after_outside_changes() {
    for unit in ["a", "é"] {
        outside_edit(unit);
    }
}

fn outside_edit(unit: &str) {
    use bdesk::accessibility::Desktop;
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "test").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let folder = tempfile::tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap()).unwrap();
    let mut state = DesktopState::start(Target::Private).unwrap();
    let file = folder.path().join("fixture.txt");
    let run = |state: &mut DesktopState, op: &str, arg: &str, text: &str| {
        state.dispatch(&who, &seat, &proof, op, arg, text)
    };
    let open = run(&mut state, "new", file.to_str().unwrap(), "").unwrap();
    let _typed = run(
        &mut state,
        "type",
        open["ref"].as_str().unwrap(),
        "Original",
    )
    .unwrap();
    let Backend::Private(ws) = &state.backend else {
        panic!()
    };
    let external = Desktop::on_address(&ws.bus).unwrap();
    let editor = external.editable(state.latest(&who).unwrap().pid).unwrap();
    editor
        .append_checked(TextToolkit::Qt, "Original", " human", || Ok(()))
        .unwrap();
    let fresh = run(&mut state, "observe", "", "").unwrap();
    assert!(fresh.get("disk_verified").is_none());
    let reconciled = run(
        &mut state,
        "append",
        fresh["ref"].as_str().unwrap(),
        " + agent",
    )
    .unwrap();
    assert_eq!(editor.text().unwrap(), "Original human + agent");
    let replacement = run(
        &mut state,
        "type",
        reconciled["ref"].as_str().unwrap(),
        "Reviewed Ω\nSecond line",
    )
    .unwrap();
    assert_eq!(editor.text().unwrap(), "Reviewed Ω\nSecond line");
    run(&mut state, "save", replacement["ref"].as_str().unwrap(), "").unwrap();
    let expected = "Reviewed Ω\nSecond line\n";
    wait(
        || (fs::read_to_string(&file).ok().as_deref() == Some(expected)).then_some(()),
        "saved_bytes",
    )
    .unwrap();

    // The bounded reader must not return a partial document as complete.
    let initial = editor.text().unwrap();
    let initial = initial.as_str();
    let suffix = unit.repeat((65536 - initial.len()) / unit.len())
        + &" ".repeat((65536 - initial.len()) % unit.len())
        + "\n";
    editor
        .append_checked(TextToolkit::Qt, initial, &suffix, || Ok(()))
        .unwrap();
    let boundary = format!("{initial}{suffix}");
    assert_eq!(boundary.len(), 65537);
    assert!(editor.text().is_ok_and(|t| t == boundary));
    let valid = run(&mut state, "observe", "", "").unwrap();
    let reference = valid["ref"].as_str().unwrap();
    editor
        .append_checked(TextToolkit::Qt, &boundary, unit, || Ok(()))
        .unwrap();
    assert_eq!(
        run(&mut state, "observe", "", "").err(),
        Some(("unavailable", "editor_too_large"))
    );
    assert_eq!(
        run(&mut state, "save", reference, "").err(),
        Some(("refused", "observe_again"))
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), expected);
}

#[test]
#[ignore = "requires disposable staged workspace"]
fn external_editor_exit_retires_only_expired_targets() {
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "test").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let folder = tempfile::tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap()).unwrap();
    let mut state = DesktopState::start(Target::Private).unwrap();
    let mut apps = Vec::new();
    for name in ["first.txt", "latest.txt"] {
        let path = folder.path().join(name);
        state
            .dispatch(&who, &seat, &proof, "new", path.to_str().unwrap(), "")
            .unwrap();
        let draft = state.latest(&who).unwrap();
        apps.push((draft.peer.clone().unwrap(), draft.pid, path));
    }
    for (index, (peer, pid, path)) in apps.iter().enumerate() {
        // Simulate an operator closing KWrite without using the agent's Close.
        let window = Proxy::new(
            &state.bus,
            peer.as_str(),
            "/kwrite/MainWindow_1",
            "org.qtproject.Qt.QWidget",
        )
        .unwrap();
        assert!(window.call::<_, _, bool>("close", &()).unwrap());
        drop(window);
        let proc = std::path::PathBuf::from(format!("/proc/{pid}/stat"));
        wait_for_exit(*pid);
        let result = state.dispatch(&who, &seat, &proof, "observe", "", "");
        assert!(!proc.exists(), "exited editor still waiting for collection");
        if index == 0 {
            result.unwrap();
        } else {
            assert_eq!(result, Err(("refused", "no_draft")));
            assert_eq!(
                state.dispatch(&who, &seat, &proof, "reopen", "", ""),
                Err(("refused", "no_draft"))
            );
        }
        assert!(fs::read(path).unwrap().is_empty());
    }
}

#[test]
#[ignore = "disposable private KWrite with inline Find"]
fn inline_find_after_handback_is_not_the_document() {
    use bdesk::accessibility::Desktop;
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "find").unwrap();
    let checkout = || {
        seat.get()
            .unwrap()
            .control
            .checkout(&who, Instant::now())
            .unwrap()
    };
    let mut state = DesktopState::start(Target::Private).unwrap();
    let folder = tempfile::tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap()).unwrap();
    let file = folder.path().join("blank.txt");
    state
        .dispatch(&who, &seat, &checkout(), "new", file.to_str().unwrap(), "")
        .unwrap();
    let draft = state.latest(&who).unwrap();
    let pid = draft.pid;
    let Backend::Private(ws) = &state.backend else {
        panic!()
    };
    let desktop = Desktop::on_address(&ws.bus).unwrap();
    let document = desktop.editable(pid).unwrap();
    seat.operator("stop").unwrap();
    use x11rb::protocol::xtest::ConnectionExt;
    // Ctrl+F on the disposable X server opens KWrite’s inline search.
    for (kind, key) in [(2, 37), (2, 41), (3, 41), (3, 37)] {
        ws.x.xtest_fake_input(kind, key, 0, 0, 0, 0, 0)
            .unwrap()
            .check()
            .unwrap();
    }
    let search = wait(
        || {
            desktop
                .editable(pid)
                .ok()
                .filter(|e| e.identity() != document.identity())
        },
        "inline_find_missing",
    )
    .unwrap();
    assert!(search.text().unwrap().is_empty());
    draft.window(&state.bus).unwrap();
    seat.operator("handback").unwrap();
    let result = state.dispatch(&who, &seat, &checkout(), "observe", "", "");
    assert_eq!(result.err(), Some(("refused", "editor_changed")));
    assert!(search.text().unwrap().is_empty());
    assert!(document.text().unwrap().is_empty());
    assert!(fs::read(file).unwrap().is_empty());
}
