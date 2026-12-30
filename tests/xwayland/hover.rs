//! Independent appearance and pointer checks in the synthetic KWin guest.
use super::*;
pub(super) fn hover_new(note: &Value, server: u32) -> Value {
    use x11rb::{connection::Connection as _, protocol::xproto::ConnectionExt};
    let (x, screen) = x11rb::connect(None).unwrap();
    let pointer = || {
        let p = x
            .query_pointer(x.setup().roots[screen].root)
            .unwrap()
            .reply()
            .unwrap();
        (p.root_x, p.root_y, p.mask)
    };
    // Check the application itself rather than trusting a successful motion send.
    let pid = fs::read_to_string(format!("/proc/{server}/task/{server}/children"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let desktop = bdesk::accessibility::Desktop::connect().unwrap();
    let control = desktop
        .controls(pid)
        .unwrap()
        .into_iter()
        .find(|c| c.name == "New" && c.role == "button")
        .unwrap();
    let (left, top, w, h) = desktop.control_bounds(pid, &control).unwrap();
    let id = x.get_input_focus().unwrap().reply().unwrap().focus;
    let pos = x
        .translate_coordinates(id, x.setup().roots[screen].root, 0, 0)
        .unwrap()
        .reply()
        .unwrap();
    assert!((1..=160).contains(&w) && (1..=100).contains(&h));
    let button = || {
        x.get_image(
            x11rb::protocol::xproto::ImageFormat::Z_PIXMAP,
            id,
            left as i16 - pos.dst_x,
            top as i16 - pos.dst_y,
            w as u16,
            h as u16,
            u32::MAX,
        )
        .unwrap()
        .reply()
        .unwrap()
        .data
    };
    thread::sleep(Duration::from_millis(300));
    let plain = button();
    let before = pointer();
    let hovered = ok(&["hover", reference(note), "New"], "");
    assert_eq!(hovered["characters"], note["characters"]);
    assert_eq!(hovered["selection"], note["selection"]);
    wait(|| (ok(&["status"], "")["gesture_configured"] == true).then_some(()));
    wait(|| (button() != plain).then_some(()));
    eprintln!("guest New button changed appearance on hover");
    assert_eq!(pointer(), before);
    assert_ne!(
        call(&["hover", reference(note), "New"], "")["status"],
        "verified"
    );
    ok(&["observe"], "")
}
