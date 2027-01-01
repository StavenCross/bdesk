use super::*;
#[test]
#[ignore = "disposable display and staged automatic viewer"]
fn activity_preview_preserves_focus() {
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let bin = env::var("BDESK_TEST_BIN").unwrap();
    let mut outer = Workspace::at_size(&prefix, "1920x1080x24").unwrap();
    let mut sentinel = outer.command("/usr/bin/xmessage");
    sentinel.arg("Focus fixture");
    outer.spawn(sentinel).unwrap();
    let (prior, _, _) = active(&outer);
    let mut server = outer.command(&bin);
    server
        .args(["private", "serve"])
        .env("BDESK_SERVICE", "private")
        .env("BDESK_TEST_PREFIX", &prefix);
    outer.spawn(server).unwrap();
    let call = |args: &[&str]| handback::cli(&outer, &bin, "private", args, "");
    until(|| call(&["status"])["status"] == "verified");
    assert_eq!(call(&["checkout"])["status"], "verified");
    let file = outer.dir.path().join("preview.txt");
    let opened = call(&["new", file.to_str().unwrap()]);
    assert_eq!(opened["status"], "verified", "{}", opened["code"]);
    let root = outer.x.setup().roots[0].root;
    let find_preview = || {
        outer
            .x
            .query_tree(root)
            .ok()?
            .reply()
            .ok()?
            .children
            .into_iter()
            .find(|id| {
                outer
                    .x
                    .get_property(false, *id, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 40)
                    .unwrap()
                    .reply()
                    .is_ok_and(|r| {
                        r.value
                            == if cfg!(feature = "diagnostics") {
                                bdesk::package::LABEL.as_bytes()
                            } else {
                                b"Bdesk Preview"
                            }
                    })
            })
    };
    let first = wait(find_preview, "preview").unwrap();
    let size = |id| outer.x.get_geometry(id).unwrap().reply().unwrap();
    // Read the actual tip from the packaged viewer after the shorter action
    // label has expired. Exercise the same native input in both window sizes.
    let check_tip = |window, bar: u16| {
        let label = call(&["status"])["data"]["control"]["label"]
            .as_str()
            .unwrap()
            .to_owned();
        let tint = bdesk::indicator::color(&label);
        assert_eq!(
            call(&["pointer", "desktop", "hover:960,540"])["status"],
            "verified"
        );
        thread::sleep(Duration::from_millis(900));
        let area = size(window);
        let pixel = outer
            .x
            .get_image(
                ImageFormat::Z_PIXMAP,
                window,
                (area.width / 2) as i16 - 1,
                ((area.height + bar) / 2) as i16 - 1,
                3,
                3,
                u32::MAX,
            )
            .unwrap()
            .reply()
            .unwrap();
        assert!(
            pixel
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[..3] == tint[..3])
        );
    };
    check_tip(first, 41);
    let g = size(first);
    // Model a compositor carrying the full viewer's origin onto the mini.
    outer
        .x
        .configure_window(
            first,
            &x11rb::protocol::xproto::ConfigureWindowAux::new()
                .x(220)
                .y(130),
        )
        .unwrap()
        .check()
        .unwrap();
    until(|| (size(first).x, size(first).y) == (g.x, g.y));
    // Drag the upper left corner away from the anchored bottom right.
    for (kind, button, x, y) in [
        (6, 0, g.x + 6, g.y + 6),
        (4, 1, 0, 0),
        (6, 0, g.x - 94, g.y - 54),
        (5, 1, 0, 0),
    ] {
        outer
            .x
            .xtest_fake_input(kind, button, 0, root, x, y, 0)
            .unwrap()
            .check()
            .unwrap();
    }
    until(|| {
        outer.x.get_geometry(first).unwrap().reply().is_ok_and(|r| {
            (r.width, r.height, r.x, r.y) == (g.width + 100, g.height + 60, g.x - 100, g.y - 60)
        })
    });
    assert_eq!(active(&outer).0, prior);
    // The compact window menu can move it without activating it.
    for (left, top) in [
        (true, false),
        (true, true),
        (false, true),
        (false, false),
        (true, false),
    ] {
        let g = size(first);
        for (kind, button, x, y) in [
            (6, 0, g.x + 80, g.y + 10),
            (4, 3, 0, 0),
            (5, 3, 0, 0),
            (6, 0, g.x + 120, g.y + 190),
            (4, 1, 0, 0),
            (5, 1, 0, 0),
        ] {
            outer
                .x
                .xtest_fake_input(kind, button, 0, root, x, y, 0)
                .unwrap()
                .check()
                .unwrap();
        }

        let expected_x = if left { 28 } else { 1920 - 28 - g.width as i16 };
        let expected_y = if top {
            28
        } else {
            1080 - 100 - g.height as i16
        };
        until(|| {
            let p = size(first);
            (p.x, p.y) == (expected_x, expected_y)
        });
    }
    assert_eq!(active(&outer).0, prior);
    // Manual launch while the background viewer is already showing activity.
    let mut manual = outer.command(&bin);
    manual.arg("view");
    let mut viewer = manual.spawn().unwrap();
    until(|| active(&outer).0 != prior);
    until(|| find_preview().is_none());
    let manual_id = active(&outer).0;
    check_tip(manual_id, 52);
    outer
        .x
        .configure_window(
            manual_id,
            &x11rb::protocol::xproto::ConfigureWindowAux::new()
                .x(147)
                .y(133)
                .width(1000)
                .height(620),
        )
        .unwrap()
        .check()
        .unwrap();
    until(|| size(manual_id).width == 1000);
    let (_, saved_x, saved_y) = active(&outer);
    let changed = handback::cli(
        &outer,
        &bin,
        "private",
        &["type", opened["data"]["ref"].as_str().unwrap()],
        "Activity",
    );
    assert_eq!(changed["status"], "verified");
    thread::sleep(Duration::from_millis(300));
    assert!(find_preview().is_none());
    assert!(viewer.wait().unwrap().success());
    // A forwarded launcher exits. Close the actual window through the WM protocol.
    let atom = |name: &[u8]| {
        outer
            .x
            .intern_atom(false, name)
            .unwrap()
            .reply()
            .unwrap()
            .atom
    };
    outer
        .x
        .send_event(
            false,
            manual_id,
            x11rb::protocol::xproto::EventMask::NO_EVENT,
            x11rb::protocol::xproto::ClientMessageEvent::new(
                32,
                manual_id,
                atom(b"WM_PROTOCOLS"),
                [atom(b"WM_DELETE_WINDOW"), 0, 0, 0, 0],
            ),
        )
        .unwrap()
        .check()
        .unwrap();
    let saved = call(&["save", changed["data"]["ref"].as_str().unwrap()]);
    assert_eq!(saved["status"], "verified");
    let preview = wait(find_preview, "preview returns after manual close").unwrap();
    assert_eq!(
        (size(preview).width, size(preview).height),
        (g.width + 100, g.height + 60)
    );
    assert_eq!(size(preview).x, 28);
    check_brand(&outer, preview, 20);
    assert_eq!(active(&outer).0, prior);
    let g = outer.x.get_geometry(preview).unwrap().reply().unwrap();
    let click = |x, y| {
        for (kind, code, px, py) in [(6, 0, x, y), (4, 1, 0, 0), (5, 1, 0, 0)] {
            outer
                .x
                .xtest_fake_input(kind, code, 0, root, px, py, 0)
                .unwrap()
                .check()
                .unwrap();
        }
    };
    click(g.x + g.width as i16 - 24, g.y + 20);
    until(|| active(&outer).0 != prior);
    let (full, x, y) = active(&outer);
    let owner = |name: &str| call(&["status"])["data"]["control"]["owner"] == name;
    assert_eq!((size(full).width, size(full).height), (1000, 620));
    assert_eq!((x, y), (saved_x, saved_y));
    assert!(owner("agent"));
    thread::sleep(Duration::from_millis(350));
    click(x + 155, y + 150);
    until(|| owner("human") && ready_to_type(&outer, full));
    let mut request = outer.command(&bin);
    assert!(
        request
            .args(["view", "preview"])
            .status()
            .unwrap()
            .success()
    );
    thread::sleep(Duration::from_millis(200));
    assert!(owner("human") && find_preview().is_none());
    outer
        .x
        .set_input_focus(InputFocus::PARENT, prior, 0u32)
        .unwrap()
        .check()
        .unwrap();
    until(|| owner("agent"));
    assert_eq!(
        call(&["save", changed["data"]["ref"].as_str().unwrap()])["code"],
        "observe_again"
    );
    let observed = call(&["observe"]);
    assert_eq!(observed["status"], "verified");
    assert_eq!(
        call(&["point", observed["data"]["ref"].as_str().unwrap(), "30,30"])["status"],
        "verified"
    );
    outer
        .x
        .set_input_focus(InputFocus::PARENT, full, 0u32)
        .unwrap()
        .check()
        .unwrap();
    // Compact action inside the directly opened Control Center.
    click(x + 862, y + 278);
    let restored = wait(find_preview, "shrink to saved corner").unwrap();
    until(|| {
        let r = size(restored);
        (r.x, r.y, r.width, r.height) == (g.x, g.y, g.width, g.height)
    });
}
