use super::*;
// Check the window manager's icon and the actual painted header independently.
pub(super) fn check_brand(ws: &Workspace, id: u32, mid: i16) {
    let icon =
        ws.x.intern_atom(false, b"_NET_WM_ICON")
            .unwrap()
            .reply()
            .unwrap()
            .atom;
    let r =
        ws.x.get_property(false, id, icon, AtomEnum::CARDINAL, 0, 20000)
            .unwrap()
            .reply()
            .unwrap();
    let pixels: Vec<_> = r.value32().expect("Bdesk task icon").collect();
    assert_eq!(&pixels[..2], &[32, 32]);
    assert_eq!(&pixels[1026..1028], &[128, 128]);
    assert_eq!(pixels[2] >> 24, 0);
    assert!(pixels[2 + 16 * 32 + 16] >> 24 > 240);
    until(|| {
        let region =
            ws.x.get_image(ImageFormat::Z_PIXMAP, id, 10, mid - 16, 32, 32, u32::MAX)
                .unwrap()
                .reply()
                .unwrap();
        region
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 175 && p[1] < 120 && p[2] < 175)
            .count()
            > 80
    });
}
