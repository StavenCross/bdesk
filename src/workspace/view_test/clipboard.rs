//! Synthetic selections on isolated displays only.
use super::*;
#[test]
#[ignore = "two disposable clipboards and a staged viewer"]
fn deliberate_paste() {
    paste_case(Case::Editor);
}
#[test]
#[ignore = "disposable local HTML field and fresh Chrome with login Secret Service"]
fn deliberate_paste_chrome() {
    paste_case(Case::Chrome);
}
#[test]
#[ignore = "two disposable clipboards and a staged viewer"]
fn deliberate_paste_focus_switch() {
    paste_case(Case::Switch);
}
#[test]
#[ignore = "two disposable clipboards and a staged viewer"]
fn deliberate_paste_stop() {
    paste_case(Case::Stop);
}
#[test]
#[ignore = "oversized transfer followed by Unicode paste and cut"]
fn deliberate_paste_recovery() {
    paste_case(Case::Recovery);
}
enum Case {
    Editor,
    Chrome,
    Switch,
    Stop,
    Recovery,
}
fn paste_case(case: Case) {
    let chrome = matches!(case, Case::Chrome);
    use crate::workspace::compatibility::{chord, start};
    let text = "First line\nΚαλημέρα ☀";
    let mut outer = start(text);
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let mut inner = Workspace::start(&prefix).unwrap();
    let seat = display_seat(&outer, &inner);
    let mut editor_pid = None;
    let bus = if matches!(case, Case::Editor | Case::Recovery) {
        let bus = bdesk::accessibility::Desktop::on_address(&inner.bus).unwrap();
        inner
            .spawn(inner.command("/usr/libexec/at-spi2-registryd"))
            .unwrap();
        Some(bus)
    } else {
        None
    };
    let other = inner.dir.path().join("other.txt");
    fs::write(&other, b"").unwrap();
    let mut second = inner.command("/usr/bin/kwrite");
    second.arg(&other);
    inner.spawn(second).unwrap();
    let destination = active(&inner).0;
    let file = inner.dir.path().join("paste.txt");
    fs::write(&file, b"").unwrap();
    if chrome {
        let html = inner.dir.path().join("fixture.html");
        fs::write(&html,r#"<meta charset="utf-8"><textarea style="position:fixed;inset:0;width:100%;height:100%" autofocus oninput="if(this.value==='First line\nΚαλημέρα ☀') document.title='Accepted'"></textarea>"#).unwrap();
        let profile = inner.dir.path().join("disposable-profile");
        fs::create_dir(&profile).unwrap();
        inner
            .launch_chrome(&profile, || Ok(()), html.to_str().unwrap())
            .unwrap();
    } else {
        let mut editor = inner.command("/usr/bin/kwrite");
        editor.arg(&file);
        editor_pid = Some(inner.spawn(editor).unwrap());
    }
    until(|| active(&inner).0 != destination);
    let editor = bus.as_ref().map(|bus| {
        wait(
            || bus.editable(editor_pid.unwrap()).ok(),
            "private_editor_ready",
        )
        .unwrap()
    });
    let original = active(&outer).0;
    let mut viewer = outer.command(&env::var("BDESK_TEST_BIN").unwrap());
    viewer.arg("view");
    outer.spawn(viewer).unwrap();
    until(|| active(&outer).0 != original);
    let (id, x, y) = active(&outer);
    thread::sleep(Duration::from_millis(350));
    chord(&outer, &[37, 55]);
    assert_ne!(
        seat.operator("status").unwrap()["control"]["owner"],
        "human"
    );
    let root = outer.x.setup().roots[0].root;
    for (kind, code, px, py) in [(6, 0, x + 300, y + 150), (4, 1, 0, 0), (5, 1, 0, 0)] {
        outer
            .x
            .xtest_fake_input(kind, code, 0, root, px, py, 0)
            .unwrap()
            .check()
            .unwrap();
    }
    until(|| ready_to_type(&outer, id));
    let offer = |bytes: &[u8], before_reply: &dyn Fn()| {
        use x11rb::{
            protocol::{Event, xproto::*},
            wrapper::ConnectionExt as _,
        };
        let x = &outer.x;
        let clip = x
            .intern_atom(false, b"CLIPBOARD")
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        x.set_selection_owner(root, clip, 0u32)
            .unwrap()
            .check()
            .unwrap();
        chord(&outer, &[37, 55]);
        let start = std::time::Instant::now();
        let e = loop {
            if let Some(Event::SelectionRequest(e)) = x.poll_for_event().unwrap() {
                break e;
            }
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(2));
        };
        before_reply();
        x.change_property8(PropMode::REPLACE, e.requestor, e.property, e.target, bytes)
            .unwrap()
            .check()
            .unwrap();
        x.send_event(
            false,
            e.requestor,
            EventMask::NO_EVENT,
            SelectionNotifyEvent {
                response_type: SELECTION_NOTIFY_EVENT,
                sequence: 0,
                time: e.time,
                requestor: e.requestor,
                selection: e.selection,
                target: e.target,
                property: e.property,
            },
        )
        .unwrap()
        .check()
        .unwrap();
    };
    if matches!(case, Case::Stop | Case::Switch) {
        offer(b"forbidden", &|| {
            if matches!(case, Case::Stop) {
                seat.operator("stop").unwrap();
            } else {
                inner
                    .x
                    .set_input_focus(InputFocus::PARENT, destination, 0u32)
                    .unwrap()
                    .check()
                    .unwrap();
                assert_eq!(
                    inner.x.get_input_focus().unwrap().reply().unwrap().focus,
                    destination
                );
            }
        });
        thread::sleep(Duration::from_millis(450));
        chord(&inner, &[37, 39]);
        thread::sleep(Duration::from_millis(250));
        assert!(fs::read(other).unwrap().is_empty() && fs::read(file).unwrap().is_empty());
        let status = seat.operator("status").unwrap();
        assert_eq!(
            status["control"]["owner"],
            if matches!(case, Case::Stop) {
                "stopped"
            } else {
                "human"
            }
        );
        return;
    }
    if matches!(case, Case::Recovery) {
        let editor = editor.as_ref().unwrap();
        // A large but otherwise valid response must never be pasted in part.
        // Check the visible warning and recovery on the actual viewer window.
        // The notice moves with the owner badge and available header width.
        let width = outer.x.get_geometry(id).unwrap().reply().unwrap().width;
        let warning = || {
            let strip = outer
                .x
                .get_image(ImageFormat::Z_PIXMAP, id, 0, 3, width, 46, u32::MAX)
                .unwrap()
                .reply()
                .unwrap();
            strip
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[2] > 195 && p[1] > 130 && p[0] < 155)
        };
        assert!(!warning());
        offer(&vec![b'a'; 128 * 1024 + 1], &|| {});
        until(warning);
        assert!(editor.text().unwrap().is_empty());
        offer(text.as_bytes(), &|| {});
        until(|| !warning());
    } else {
        chord(&outer, &[37, 55]);
    }
    if let Some(ref editor) = editor {
        wait(
            || (editor.text().as_deref() == Ok(text)).then_some(()),
            "private_paste",
        )
        .unwrap();
        until(|| seat.operator("status").unwrap()["in_flight"].is_null());
        // A new native paste must still work after the viewer shortcut ends.
        thread::sleep(Duration::from_millis(450));
        chord(&inner, &[37, 55]);
        let twice = text.repeat(2);
        wait(
            || (editor.text().as_deref() == Ok(twice.as_str())).then_some(()),
            "clipboard_lost",
        )
        .unwrap();
        chord(&inner, &[37, 38]);
        chord(&inner, &[37, 55]);
        until(|| editor.text().as_deref() == Ok(text));
        assert_eq!(
            seat.operator("status").unwrap()["control"]["owner"],
            "human"
        );
    }
    if chrome {
        let name = inner
            .x
            .intern_atom(false, b"_NET_WM_NAME")
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        until(|| {
            inner
                .x
                .get_property(false, active(&inner).0, name, AtomEnum::ANY, 0, 10)
                .unwrap()
                .reply()
                .unwrap()
                .value
                .starts_with(b"Accepted")
        });
    } else {
        chord(&outer, &[37, 39]);
        until(|| fs::read_to_string(&file).is_ok_and(|s| s.trim_end() == text));
    }
    // Select just the last line. Seeing the original outer clipboard would fail.
    chord(&outer, &[115]);
    chord(&outer, &[50, 110]);
    if matches!(case, Case::Recovery) {
        chord(&outer, &[37, 53]);
        until(|| {
            editor
                .as_ref()
                .unwrap()
                .text()
                .is_ok_and(|s| s.trim_end_matches('\n') == "First line")
        });
    } else {
        chord(&outer, &[37, 54]);
    }
    thread::sleep(Duration::from_millis(420));
    outer
        .x
        .set_input_focus(InputFocus::PARENT, original, 0u32)
        .unwrap()
        .check()
        .unwrap();
    until(|| seat.operator("status").unwrap()["control"]["owner"] != "human");
    chord(&outer, &[37, 38]);
    chord(&outer, &[37, 55]);
    thread::sleep(Duration::from_millis(250));
    chord(&outer, &[37, 39]);
    until(|| {
        fs::read_to_string(outer.dir.path().join("fixture.txt"))
            .is_ok_and(|s| s.trim_end() == "Καλημέρα ☀")
    });
}
