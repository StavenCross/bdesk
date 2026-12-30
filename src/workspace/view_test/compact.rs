//! Input goes to the toolbar and viewer on a disposable outer Xvfb only.
use super::*;
mod brand;
use brand::check_brand;
#[test]
#[ignore = "two disposable displays and staged viewer"]
fn viewer_small_display() {
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let bin = env::var("BDESK_TEST_BIN").unwrap();
    let inner = Workspace::start(&prefix).unwrap();
    let mut outer = Workspace::at_size(&prefix, "1024x768x24").unwrap();
    let desktop = inner.frame().unwrap();
    assert_ne!(
        &desktop[0..3],
        &desktop[4 * 1800..4 * 1800 + 3],
        "private wallpaper"
    );
    let seat = display_seat(&outer, &inner);
    let personal = personal_panel(&outer);
    let mut viewer = outer.command(&bin);
    viewer.arg("view");
    let viewer_pid = outer.spawn(viewer).unwrap();
    let (id, left, top) = active(&outer);
    check_brand(&outer, id, 26);
    let geometry = || outer.x.get_geometry(id).unwrap().reply().unwrap();
    let size = geometry();
    eprintln!("initial {}x{} at {left},{top}", size.width, size.height);
    assert!(
        left >= 0
            && top >= 0
            && i32::from(left) + i32::from(size.width) <= 1024
            && i32::from(top) + i32::from(size.height) <= 768
    );
    let event = |kind, code, x, y| {
        outer
            .x
            .xtest_fake_input(kind, code, 0, outer.x.setup().roots[0].root, x, y, 0)
            .unwrap()
            .check()
            .unwrap()
    };
    let click = |x, y| {
        let (_, left, top) = active(&outer);
        event(6, 0, left + x, top + y);
        event(4, 1, 0, 0);
        event(5, 1, 0, 0);
    };
    let owner = |name: &str| seat.operator("status").unwrap()["control"]["owner"] == name;
    thread::sleep(Duration::from_millis(350));
    // The panel can neither claim the desktop nor pass a click to its apps.
    let side = || {
        outer
            .x
            .get_image(
                ImageFormat::Z_PIXMAP,
                id,
                // Check the change from the bright fixture wallpaper to the dark panel.
                (size.width - 345) as i16,
                225,
                1,
                1,
                u32::MAX,
            )
            .unwrap()
            .reply()
            .unwrap()
            .data
    };
    until(|| side()[0] > 140);
    let closed = side();
    // Pixels arrive before the X11 marker. Keep independent gestures outside
    // that interval and sample the panel beyond the menu bounds.
    let settle = || thread::sleep(Duration::from_millis(120));
    let toggle = || {
        click(size.width as i16 - 24, 23);
    };
    toggle();
    until(|| side()[0] < 100);
    settle();
    click(size.width as i16 - 80, 225);
    // Give Openbox a normal click interval before the next independent gesture.
    thread::sleep(Duration::from_millis(100));
    toggle();
    until(|| side() == closed);
    assert!(owner("paused"));
    settle();
    click(130, 160);
    until(|| owner("human"));
    until(|| ready_to_type(&outer, id));
    let check_point = |x, y, target_x: i16, target_y: i16| {
        click(x, y);
        until(|| {
            let p = inner
                .x
                .query_pointer(inner.x.setup().roots[0].root)
                .unwrap()
                .reply()
                .unwrap();
            (p.root_x - target_x).abs() <= 2 && (p.root_y - target_y).abs() <= 2
        });
    };
    event(6, 0, left + 50, top + 180);
    until(|| {
        inner
            .x
            .query_pointer(inner.x.setup().roots[0].root)
            .unwrap()
            .reply()
            .unwrap()
            .root_x
            < 180
    });
    check_point(
        (size.width / 2) as i16,
        ((size.height + 52) / 2) as i16,
        960,
        540,
    );
    // Queue a stale panel click while the viewer is unable to repaint.
    toggle();
    until(|| side()[0] < 100);
    let pointer = || {
        inner
            .x
            .query_pointer(inner.x.setup().roots[0].root)
            .unwrap()
            .reply()
            .unwrap()
            .root_x
    };
    // A sampled pixel may precede the X11 repaint marker. Confirm input
    // has resumed on the visible overlay before suspending the client.
    until(|| {
        event(6, 0, left + 200, top + 350);
        pointer().abs_diff((200 * 1920 / i32::from(size.width)) as i16) <= 2
    });
    let queued = |actions: &dyn Fn()| {
        use rustix::process::{Pid, Signal, kill_process};
        let pid = Pid::from_raw(viewer_pid as i32).unwrap();
        let watchdog = thread::spawn(move || {
            thread::sleep(Duration::from_millis(180));
            kill_process(pid, Signal::CONT).unwrap();
        });
        kill_process(pid, Signal::STOP).unwrap();
        actions();
        watchdog.join().unwrap();
    };
    queued(&|| {
        // The final wheel tick and Hide panel can arrive in one frame.
        event(4, 5, 0, 0);
        event(5, 5, 0, 0);
        toggle();
        click(size.width as i16 - 80, 300);
    });
    until(|| side() == closed);
    thread::sleep(Duration::from_millis(180));

    assert!(
        pointer().abs_diff((200 * 1920 / i32::from(size.width)) as i16) <= 2,
        "click leaked through the panel"
    );
    // A refused panel transition must also drain stale input.
    queued(&|| {
        event(2, 50, 0, 0);
        toggle();
        click(size.width as i16 - 110, 52 + 26 + 6 * 36);
        event(3, 50, 0, 0);
    });
    thread::sleep(Duration::from_millis(250));
    assert!(owner("human") && side() == closed);
    assert!(
        pointer().abs_diff((200 * 1920 / i32::from(size.width)) as i16) <= 2,
        "refused panel click leaked to the desktop"
    );
    click(size.width as i16 - 80, 300);
    until(|| pointer() > 1700);
    outer
        .x
        .configure_window(
            id,
            &x11rb::protocol::xproto::ConfigureWindowAux::new()
                .width(880)
                .height(540),
        )
        .unwrap()
        .check()
        .unwrap();
    until(|| owner("stopped") && geometry().width == 880 && geometry().height == 540);
    let control = |right: i16, y: i16| click(880 - right, 52 + y);
    control(24, -29);
    settle();
    control(94, 90);
    until(|| owner("paused"));
    click(130, 160);
    until(|| owner("human"));
    check_point(223, 215, 480, 360);
    check_point(440, 296, 960, 540);
    let shift = || inner.x.query_keymap().unwrap().reply().unwrap().keys[6] & 4 != 0;
    event(2, 50, 0, 0);
    until(shift);
    queued(&|| {
        event(3, 50, 0, 0);
        control(48, 160);
    });
    until(|| personal.operator("status").unwrap()["control"]["owner"] == "stopped");
    assert!(owner("human"));
    until(|| !shift());
    control(48, 90);
    until(|| owner("stopped"));
    thread::sleep(Duration::from_millis(350));
    control(94, 160);
    until(|| personal.operator("status").unwrap()["control"]["owner"] == "paused");
    assert!(owner("stopped"));
}

mod automatic;
