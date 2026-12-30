//! Two isolated servers. Inspect the viewer's actual output independently.
//! XTEST is sent only to our own authenticated outer test display.
use super::*;
use std::os::unix::net::UnixListener;
use x11rb::protocol::{
    xproto::{AtomEnum, InputFocus},
    xtest::ConnectionExt as _,
};

pub(super) fn active(ws: &Workspace) -> (u32, i16, i16) {
    let root = ws.x.setup().roots[0].root;
    let id =
        ws.x.intern_atom(false, b"_NET_ACTIVE_WINDOW")
            .unwrap()
            .reply()
            .unwrap()
            .atom;
    let window = wait(
        || {
            ws.x.get_property(false, root, id, AtomEnum::WINDOW, 0, 1)
                .ok()?
                .reply()
                .ok()?
                .value32()?
                .find(|v| *v != 0)
        },
        "window",
    )
    .unwrap();
    let pos =
        ws.x.translate_coordinates(window, root, 0, 0)
            .unwrap()
            .reply()
            .unwrap();
    (window, pos.dst_x, pos.dst_y)
}
#[track_caller]
fn until(check: impl Fn() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::sleep(Duration::from_millis(5))
    }
}
// Read only the ownership stripe on the outer fixture.
fn ready_to_type(outer: &Workspace, window: u32) -> bool {
    let pixel = outer
        .x
        .get_image(ImageFormat::Z_PIXMAP, window, 99, 51, 1, 1, u32::MAX)
        .unwrap()
        .reply()
        .unwrap();
    pixel.data[..3] == [185, 223, 95]
}

mod handback;
mod motion;

fn personal_panel(outer: &Workspace) -> seat::Seat {
    use std::os::unix::fs::PermissionsExt;
    let personal = seat::Seat::default();
    let pdir = outer.dir.path().join(bdesk::package::PERSONAL);
    fs::create_dir_all(&pdir).unwrap();
    fs::set_permissions(&pdir, fs::Permissions::from_mode(0o700)).unwrap();
    let listener = UnixListener::bind(pdir.join("operator")).unwrap();
    let peer = personal.clone();
    thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let _ = service::operator_request(&mut s, &peer);
        }
    });
    personal
}
mod live;

mod clipboard;
mod compact;
fn display_seat(outer: &Workspace, inner: &Workspace) -> seat::Seat {
    let seat = seat::Seat::default();
    seat.get().unwrap().display = Some(inner.x.clone());
    seat.get().unwrap().open_display = Some(inner.open_display.clone());
    let folder = outer.dir.path().join(bdesk::package::PRIVATE);
    fs::create_dir(&folder).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    view::start(
        UnixListener::bind(folder.join(bdesk::package::endpoint("view"))).unwrap(),
        seat.clone(),
    );
    seat
}
mod idle;
mod native;

#[test]
#[ignore = "isolated viewer display with both services initially unavailable"]
fn viewer_personal_late_start() {
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let bin = env::var("BDESK_TEST_BIN").unwrap();
    let mut outer = Workspace::at_size(&prefix, "2304x1440x24").unwrap();
    let mut viewer = outer.command(&bin);
    viewer.arg("view");
    outer.spawn(viewer).unwrap();
    let (window, x, y) = active(&outer);
    assert!(!ready_to_type(&outer, window));
    let personal = personal_panel(&outer);
    let width = outer.x.get_geometry(window).unwrap().reply().unwrap().width as i16;
    let root = outer.x.setup().roots[0].root;
    for (right, top) in [(24, 23), (48, 212)] {
        thread::sleep(Duration::from_millis(350));
        for (kind, button, px, py) in [
            (6, 0, x + width - right, y + top),
            (4, 1, 0, 0),
            (5, 1, 0, 0),
        ] {
            outer
                .x
                .xtest_fake_input(kind, button, 0, root, px, py, 0)
                .unwrap()
                .check()
                .unwrap();
        }
    }
    until(|| personal.operator("status").unwrap()["control"]["owner"] == "stopped");
}
