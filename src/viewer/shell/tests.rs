use super::*;
#[test]
fn enrollment_is_not_a_connection_claim() {
    assert_eq!(enrollment_text(&json!({"state":"stored"})), "");
    assert_eq!(
        enrollment_text(&json!({"state":"missing"})),
        "No entry found"
    );
    assert_eq!(enrollment_text(&json!({"state":"locked"})), "Locked");
    assert_eq!(enrollment_text(&json!({"state":"other"})), "Check keyring");
}

#[test]
fn profile_recovery_is_visible_beside_the_affected_profile() {
    let mut shell = Shell::new().unwrap();
    let layout = Layout::new(820, 520).with_panel(true);
    let mut frame = vec![0; layout.width * layout.height * 4];
    let mut paint = |step: &str| {
        let (tx, rx) = std::sync::mpsc::channel();
        shell.enrollment.pending = Some(rx);
        tx.send(json!({"private":{"state":"locked","next":step},
                       "personal":{"state":"missing","next":"Check the connection."}}))
            .unwrap();
        shell.paint(&layout, &mut frame, &json!({}), false, "");
        frame.clone()
    };
    let a = paint("Unlock the login keyring.");
    let b = paint("Check the login.");
    // A changed image alone also passes when the label, status and hint
    // are drawn over each other. Check each row at the minimum panel size.
    let ink = |x: usize, y: usize, width: usize| {
        (y..y + 17).any(|row| {
            let start = row * layout.width + layout.width - PANEL + 21 + x;
            a[start * 4..(start + width) * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[1] > 140)
        })
    };
    for top in [BAR + 301, BAR + 357] {
        assert!(ink(0, top, 65), "profile label missing from heading");
        assert!(ink(233, top, 81), "status missing from heading");
        assert!(ink(0, top + 22, 150), "missing recovery hint");
    }
    assert!(a != b, "missing recovery hint");
    assert!(a[420 * layout.width * 4..] == b[420 * layout.width * 4..]);
}

#[test]
fn unavailable_desktops_do_not_invite_takeover() {
    let mut shell = Shell::new().unwrap();
    let layout = Layout::fit(940, 540, false, (1920, 1080));
    let mut frame = vec![0; layout.width * layout.bar * 4];
    let mut render = |status: Value| {
        shell.paint(&layout, &mut frame, &status, false, "");
        (
            shell.controls.get_available(),
            shell.controls.get_detail().to_string(),
        )
    };
    let other = json!({"control":{"owner":"human"},"bytes":BYTES});
    let (enabled, detail) = render(other);
    assert!(!enabled && detail.contains("other viewer"));
    let (enabled, detail) = render(json!({"control":{"owner":"paused"}}));
    assert!(!enabled && detail.contains("frame"));
    let (enabled, detail) = render(json!({}));
    assert!(!enabled && detail.contains("connection"));
    let (enabled, detail) = render(json!({"control":{"owner":"agent"},"bytes":BYTES}));
    assert!(enabled && detail.contains("take control"));
    let (enabled, detail) = render(json!({"loss":"viewer_disconnected"}));
    assert!(!enabled && detail.contains("Reopen"));
    assert_eq!(shell.controls.get_workspace().as_str(), "Offline");
}

#[test]
fn panel_reaches_every_edge_without_a_surround() {
    let mut shell = Shell::new().unwrap();
    for (w, h) in [(820, 520), (1120, 682), (1920, 1132)] {
        let layout = Layout::new(w, h).with_panel(true);
        let mut frame = vec![255; w * h * 4];
        shell.paint(&layout, &mut frame, &json!({}), false, "");
        for y in [layout.bar, h - 1] {
            let offset = (y * w + w - PANEL) * 4;
            assert_eq!(frame[offset - 4..offset], [255; 4]);
            for pixel in frame[offset..(y + 1) * w * 4].as_chunks::<4>().0 {
                assert_eq!(*pixel, [43, 29, 25, 0]);
            }
        }
    }
}

#[test]
fn only_actionable_rows_are_drawn() {
    let mut shell = Shell::new().unwrap();
    let layout = Layout::new(940, 640).with_panel(true);
    let mut paint = |private: &str, personal: &str, remaining: u64| {
        let mut frame = vec![0; layout.width * layout.height * 4];
        let (tx, rx) = std::sync::mpsc::channel();
        shell.enrollment.pending = Some(rx);
        tx.send(json!({"private":{"state":private}, "personal":{"state":personal}}))
            .unwrap();
        shell.paint(
            &layout,
            &mut frame,
            &json!({"remaining":remaining}),
            true,
            "",
        );
        let ink = |top: usize, end: usize| {
            frame[top * 940 * 4..end * 940 * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[1] > 140)
        };
        (
            [ink(400, 432), ink(435, 485), ink(490, 542), ink(590, 640)],
            frame,
        )
    };
    assert_eq!(paint("stored", "stored", 0).0, [false; 4]);
    assert_eq!(paint("stored", "missing", 0).0, [true, true, false, false]);
    assert_eq!(paint("locked", "stored", 0).0, [true, true, false, false]);
    let (rows, a) = paint("stored", "stored", 45);
    assert_eq!(rows, [false, false, false, true]);
    assert_ne!(a, paint("stored", "stored", 44).1);
}
