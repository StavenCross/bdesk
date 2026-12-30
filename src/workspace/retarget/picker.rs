//! Open an existing synthetic file without the draft or KWrite action APIs.
use super::*;
use serde_json::Value;

fn unique<'a>(scan: &'a Value, role: &str, name: Option<&str>) -> &'a str {
    let mut matched = scan["controls"].as_array().unwrap().iter().filter(|c| {
        c["enabled"] == true
            && c["role"] == role
            && name.map_or_else(|| c["focused"] == true, |s| c["name"] == s)
    });
    let row = matched
        .next()
        .unwrap_or_else(|| panic!("missing {role} {name:?}"));
    assert!(matched.next().is_none());
    row["ref"].as_str().unwrap()
}

#[test]
#[ignore = "isolated KWrite picker with a synthetic file"]
fn open_file_with_generic_controls() {
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "picker").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let folder = tempfile::tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap()).unwrap();
    let file = folder.path().join("Sample Ω.txt");
    let contents = "Selected document Ω";
    fs::write(&file, contents).unwrap();
    let mut state = DesktopState::start(super::super::backend::Target::Private).unwrap();
    let mut call = |op: &str, action: &str, arg: &str| {
        state
            .dispatch(&who, &seat, &proof, op, action, arg)
            .unwrap()
    };
    let app = call("app", "launch", "org.kde.kwrite");
    let id = app["app"].as_str().unwrap();
    let window = call("app", "controls", id);
    assert_eq!(window["surface"], "window");
    let open = unique(&window, "button", Some("Open"));
    assert_eq!(call("app", "click", open)["observation_required"], true);
    let dialog = wait(
        || {
            let scan = call("app", "controls", id);
            (scan["surface"] == "dialog").then_some(scan)
        },
        "file_picker",
    )
    .unwrap();
    let entry = unique(&dialog, "entry", None);
    assert_eq!(call("type", entry, "Sample Ω")["filled"], true);
    for (op, value) in [
        ("select", "0:4"),
        ("select", "4:4"),
        ("insert", "!"),
        ("append", " 🦀"),
    ] {
        let scan = call("app", "controls", id);
        call(op, unique(&scan, "entry", None), value);
        let scan = call("app", "controls", id);
        let read = call("app", "read", unique(&scan, "entry", None));
        match value {
            "0:4" => assert_eq!(read["selected_text"], "Samp"),
            "4:4" => assert_eq!(read["caret"], 4),
            "!" => assert_eq!(read["text"], "Samp!le Ω"),
            _ => assert_eq!(read["text"], "Samp!le Ω 🦀"),
        }
    }
    let scan = call("app", "controls", id);
    let entry = unique(&scan, "entry", None);
    assert_eq!(call("type", entry, file.to_str().unwrap())["filled"], true);
    let ready = call("app", "controls", id);
    assert_eq!(ready["surface"], "dialog");
    let read = call("app", "read", unique(&ready, "entry", None));
    assert_eq!(read["text"], file.to_str().unwrap());
    let ready = call("app", "controls", id);
    let confirm = unique(&ready, "button", Some("Open"));
    call("app", "press", confirm);
    // Check the result on the original private child, independently of
    // action acknowledgments and without asking the tool to echo any text.
    let super::super::backend::Backend::Private(ws) = &state.backend else {
        panic!()
    };
    let [child] = ws.editors.0.as_slice() else {
        panic!()
    };
    let desktop = bdesk::accessibility::Desktop::on_address(&ws.bus).unwrap();
    let peer = format!("org.kde.kwrite-{}", child.id());
    let properties = Proxy::new(
        &state.bus,
        peer.as_str(),
        "/kwrite/MainWindow_1",
        "org.freedesktop.DBus.Properties",
    )
    .unwrap();
    wait(
        || {
            let path: zbus::zvariant::OwnedValue = properties
                .call("Get", &("org.qtproject.Qt.QWidget", "windowFilePath"))
                .ok()?;
            (std::path::Path::new(&String::try_from(path).ok()?) == file).then_some(())
        },
        "picker_path",
    )
    .unwrap();
    wait(
        || {
            let editor = desktop.bound_editor(child.id(), None).ok()?;
            (editor.text().ok()? == contents).then_some(())
        },
        "selected_document",
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), contents);
    let (x, y, _, _) = desktop
        .bound_editor(child.id(), None)
        .unwrap()
        .bounds()
        .unwrap();
    let (left, top, _, _) = bdesk::directed::Window::focused(&ws.x, child.id())
        .unwrap()
        .bounds();
    let (x, y) = (x - left, y - top + 8);
    let mut run =
        |op: &str, arg: &str, body: &str| state.dispatch(&who, &seat, &proof, op, arg, body);
    let window = run("app", "window", id).unwrap();
    assert!(
        run(
            "drag",
            window["ref"].as_str().unwrap(),
            &format!("{},{}:99999,{}", x + 10, y, y)
        )
        .is_err()
    );
    let mut call = |op: &str, arg: &str, body: &str| run(op, arg, body).unwrap();
    let window = call("app", "window", id);
    call(
        "drag",
        window["ref"].as_str().unwrap(),
        &format!("{},{}:{},{}", x + 10, y, x + 75, y),
    );
    let scan = call("app", "controls", id);
    let read = call("app", "read", unique(&scan, "entry", None));
    let selected = read["selected_text"].as_str().unwrap();
    assert!(!selected.is_empty() && contents.contains(selected));
    // A second drag must move the selected text, not just change selection.
    let window = call("app", "window", id);
    call(
        "drag",
        window["ref"].as_str().unwrap(),
        &format!("{},{}:{},{}", x + 40, y, x + 260, y),
    );
    let expected = contents.replacen(selected, "", 1) + selected;
    assert_ne!(expected, contents);
    let scan = call("app", "controls", id);
    let moved = call("app", "read", unique(&scan, "entry", None));
    assert_eq!(moved["text"], expected);
    call("shortcut", id, "Ctrl+Z");
    // Use the same entry operations in the actual document, not just its picker.
    for (op, value) in [
        ("read", ""),
        ("select", "0:8"),
        ("read", "Selected"),
        ("select", "8:8"),
        ("insert", "!"),
        ("append", "\nSecond 🦀"),
    ] {
        let scan = call("app", "controls", id);
        let field = unique(&scan, "entry", None);
        if op == "read" {
            let read = call("app", "read", field);
            assert_eq!(read["text"], contents);
            if !value.is_empty() {
                assert_eq!(read["selected_text"], value);
            }
        } else {
            call(op, field, value);
        }
    }
    let scan = call("app", "controls", id);
    let read = call("app", "read", unique(&scan, "entry", None));
    let expected = "Selected! document Ω\nSecond 🦀";
    assert_eq!(read["text"], expected);
    let scan = call("app", "controls", id);
    call("app", "click", unique(&scan, "button", Some("Save")));
    wait(
        || (fs::read_to_string(&file).unwrap().trim_end() == expected).then_some(()),
        "saved_bytes",
    )
    .unwrap();

    // A wheel event must move the content under the same physical click.
    let scan = call("app", "controls", id);
    call("type", unique(&scan, "entry", None), &"line\n".repeat(180));
    let scan = call("app", "controls", id);
    call("select", unique(&scan, "entry", None), "0:0");
    let mut action = |op: &str| {
        let scan = call("app", "controls", id);
        call("app", op, unique(&scan, "entry", None))
    };
    let mut at_center = |wheel: Option<&str>| {
        if let Some(op) = wheel {
            action(op);
            // Space test clicks beyond the toolkit's multi-click interval.
            std::thread::sleep(std::time::Duration::from_millis(550));
        }
        action("click");
        action("read")["caret"].as_i64().unwrap()
    };
    let initial = at_center(None);
    let lower = at_center(Some("scroll-down"));
    assert!(lower > initial, "{initial} -> {lower}");
    let higher = at_center(Some("scroll-up"));
    assert!(higher < lower, "{initial} -> {lower} -> {higher}");
    action("right-click");
    let super::super::backend::Backend::Private(ws) = &state.backend else {
        panic!()
    };
    wait(
        || super::super::compatibility::popup(ws).then_some(()),
        "context_menu",
    )
    .unwrap();
    assert_eq!(
        state
            .dispatch(&who, &seat, &proof, "shortcut", id, "Escape")
            .unwrap()["dispatched"],
        true
    );
    let super::super::backend::Backend::Private(ws) = &state.backend else {
        panic!()
    };
    wait(
        || (!super::super::compatibility::popup(ws)).then_some(()),
        "menu_dismissed",
    )
    .unwrap();
    state
        .dispatch(&who, &seat, &proof, "shortcut", id, "Alt+E")
        .unwrap();
    let mut app = |verb: &str, target: &str| {
        state
            .dispatch(&who, &seat, &proof, "app", verb, target)
            .unwrap()
    };

    let menu = app("controls", id);
    let entries = menu["controls"].as_array().unwrap();
    let undo = entries
        .iter()
        .find(|c| {
            c["role"] == "menu item"
                && c["enabled"] == true
                && c["name"]
                    .as_str()
                    .unwrap()
                    .replace('&', "")
                    .starts_with("Undo")
        })
        .expect("Undo")["ref"]
        .as_str()
        .unwrap();
    app("press", undo);
    let scan = app("controls", id);
    let read = app("read", unique(&scan, "entry", None));
    assert_eq!(read["text"], fs::read_to_string(&file).unwrap());
}
