//! Sample the outside viewer while driving a disposable editor.
use super::*;

fn metrics(
    outer: &Workspace,
    window: u32,
    name: &str,
    area: (i16, i16, u16, u16),
    send: impl Fn(i16),
) {
    let (x, y, width, height) = area;
    let read = || {
        outer
            .x
            .get_image(ImageFormat::Z_PIXMAP, window, x, y, width, height, u32::MAX)
            .unwrap()
            .reply()
            .unwrap()
            .data
    };
    let mut previous = read();
    let start = Instant::now();
    let mut last = start;
    let mut next = start;
    let mut count = 0;
    let mut step = 0;
    let mut max = Duration::ZERO;
    while start.elapsed() < Duration::from_secs(2) {
        if Instant::now() >= next {
            send(step);
            step += 1;
            next += Duration::from_millis(16);
        }
        let pixels = read();
        if pixels != previous {
            let gap = last.elapsed();
            max = max.max(gap);
            if count == 0 {
                eprintln!("{name} first_ms={}", gap.as_millis())
            }
            last = Instant::now();
            count += 1;
            previous = pixels;
        }
        thread::sleep(Duration::from_millis(4));
    }
    eprintln!(
        "{name} changes={count} changes_per_second={:.1} worst_ms={}",
        f64::from(count) / start.elapsed().as_secs_f64(),
        max.max(last.elapsed()).as_millis()
    );
    assert!(count > 20);
}

#[test]
#[ignore = "two disposable Xvfb servers and staged Openbox"]
fn viewer_motion_and_input() {
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let bin = env::var("BDESK_TEST_BIN").unwrap();
    let mut inner = Workspace::start(&prefix).unwrap();
    let mut outer = Workspace::at_size(&prefix, "2304x1440x24").unwrap();
    let seat = display_seat(&outer, &inner);
    let personal = personal_panel(&outer);
    let file = inner.dir.path().join("scroll.txt");
    fs::write(
        &file,
        (0..3000)
            .map(|i| format!("Test {i:04} {}\n", "#".repeat(i % 35)))
            .collect::<String>(),
    )
    .unwrap();
    let mut edit = inner.command("/usr/bin/kwrite");
    edit.arg(file);
    inner.spawn(edit).unwrap();
    let (_, left, top) = active(&inner);
    let viewer = outer.command(&bin);
    let mut viewer = viewer;
    viewer.arg("view");
    outer.spawn(viewer).unwrap();
    let (window, vx, vy) = active(&outer);
    thread::sleep(Duration::from_millis(350));
    let root = outer.x.setup().roots[0].root;
    let event = |kind, code, x, y| {
        outer
            .x
            .xtest_fake_input(kind, code, 0, root, x, y, 0)
            .unwrap()
            .check()
            .unwrap()
    };
    let motion = |x, y| event(6, 0, vx + x, vy + y);
    let click = |x, y| {
        motion(x, y);
        event(4, 1, 0, 0);
        event(5, 1, 0, 0)
    };
    let menu_row = |row: i16| {
        motion(20, 10);
        event(4, 3, 0, 0);
        event(5, 3, 0, 0);
        click(70, 36 + row * 36);
    };
    let owner = |name: &str| seat.operator("status").unwrap()["control"]["owner"] == name;
    let ready = || ready_to_type(&outer, window);
    // A takeover can own the seat while the previous save is settling.
    // Losing focus in that interval must cancel the takeover.
    let who = bdesk::checkout::Session::new("codex", "Fixture", "focus").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let action = seat.begin(&who, &proof, "save").unwrap();
    click(160, 160);
    until(|| owner("human"));
    thread::sleep(Duration::from_millis(150));
    assert!(!ready(), "viewer signaled input before Save settled");
    outer
        .x
        .set_input_focus(InputFocus::POINTER_ROOT, root, 0u32)
        .unwrap()
        .check()
        .unwrap();
    until(|| owner("stopped"));
    assert_eq!(seat.get().unwrap().flight, Some("save"));
    drop(action);
    outer
        .x
        .set_input_focus(InputFocus::PARENT, window, 0u32)
        .unwrap()
        .check()
        .unwrap();
    assert!(seat.begin(&who, &proof, "append").is_err());
    menu_row(1);
    until(|| owner("paused"));
    let start = Instant::now();
    click(160, 160);
    until(|| owner("human"));
    eprintln!(
        "take_ms={} editor_origin={left},{top}",
        start.elapsed().as_millis()
    );
    until(ready);
    eprintln!("ready_ms={}", start.elapsed().as_millis());
    let shift = || inner.x.query_keymap().unwrap().reply().unwrap().keys[6] & 4 != 0;
    event(2, 50, 0, 0);
    until(shift);
    outer
        .x
        .set_input_focus(InputFocus::POINTER_ROOT, root, 0u32)
        .unwrap()
        .check()
        .unwrap();
    until(|| owner("paused") && seat.get().unwrap().flight.is_none());
    assert!(!shift());
    event(3, 50, 0, 0);
    outer
        .x
        .set_input_focus(InputFocus::PARENT, window, 0u32)
        .unwrap()
        .check()
        .unwrap();
    click(160, 160);
    until(|| owner("human"));
    motion(left + 240, top + 308);
    metrics(
        &outer,
        window,
        "scroll",
        (left + 40, top + 252, 350, 140),
        |_| {
            event(4, 5, 0, 0);
            event(5, 5, 0, 0)
        },
    );
    thread::sleep(Duration::from_millis(200));
    // The overlay must leave the desktop at its original scale.
    let toggle = || menu_row(6);
    toggle();
    thread::sleep(Duration::from_millis(200));
    motion(left + 240, top + 256);
    until(|| {
        let p = inner
            .x
            .query_pointer(inner.x.setup().roots[0].root)
            .unwrap()
            .reply()
            .unwrap();
        (p.root_x - left - 240).abs() < 3 && (p.root_y - top - 256).abs() < 3
    });
    metrics(
        &outer,
        window,
        "panel_scroll",
        (left + 40, top + 200, 280, 106),
        |_| {
            event(4, 4, 0, 0);
            event(5, 4, 0, 0)
        },
    );
    toggle();
    thread::sleep(Duration::from_millis(200));
    let (x, y) = (left + 180, top + 42);
    motion(x, y);
    event(4, 1, 0, 0);
    metrics(
        &outer,
        window,
        "drag",
        (left - 50, top + 32, 460, 64),
        |step| motion(x + step * 2, y),
    );
    event(5, 1, 0, 0);
    thread::sleep(Duration::from_millis(100));
    assert!(active(&inner).1 > left + 140);
    menu_row(1);
    until(|| owner("paused"));
    menu_row(4);
    until(|| personal.operator("status").unwrap()["control"]["owner"] == "stopped");
    assert!(owner("paused"));
    thread::sleep(Duration::from_millis(350));
    menu_row(5);
    until(|| personal.operator("status").unwrap()["control"]["owner"] == "paused");
    assert!(owner("paused"));
}
