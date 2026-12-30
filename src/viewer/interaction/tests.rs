use super::*;

#[test]
fn only_an_idle_uninterrupted_claim_can_return() {
    let mut ui = Ui {
        active: true,
        ready: true,
        ..Default::default()
    };
    let mut status = json!({"mine":true,"returnable":true,"held":0});
    let t = Instant::now();
    let remaining = |ui: &mut Ui, s: &Value, seconds| {
        ui.idle(s, t + Duration::from_secs(seconds), Duration::from_secs(45))
    };
    let due = |ui: &mut Ui, s: &Value, seconds| remaining(ui, s, seconds) == Some(0);
    assert_eq!(remaining(&mut ui, &status, 0), Some(45));
    assert_eq!(remaining(&mut ui, &status, 1), Some(44));
    assert_eq!(remaining(&mut ui, &status, 2), Some(43));
    assert!(!due(&mut ui, &status, 44));
    ui.activity = Some(t + Duration::from_secs(44));
    assert_eq!(remaining(&mut ui, &status, 45), Some(44));
    status["held"] = 1.into();
    assert_eq!(remaining(&mut ui, &status, 90), None);
    status["held"] = 0.into();
    assert!(!due(&mut ui, &status, 91));
    assert!(due(&mut ui, &status, 136));
    for field in ["mine", "returnable"] {
        status[field] = false.into();
        assert_eq!(remaining(&mut ui, &status, 200), None);
        status[field] = true.into();
        assert!(!due(&mut ui, &status, 201));
    }
    assert!(!due(
        &mut ui,
        &json!({"mine":true,"held":0,"returnable":true,"in_flight":"save"}),
        247
    ));
}

#[test]
fn claim_click_never_leaks_or_clears_stop() {
    assert_eq!(hit(false, false, true, 1), Intent::Claim);
    assert_eq!(hit(false, true, true, 1), Intent::Ignore);
    assert_eq!(hit(false, false, true, 3), Intent::Menu);
    assert_eq!(hit(true, false, true, 3), Intent::Forward);
    assert_eq!(hit(true, false, false, 3), Intent::Menu);
}

#[test]
fn control_center_reflects_each_desktop_independently() {
    let layout = Layout::new(880, 540).with_panel(true);
    let mut shell = shell::Shell::new().unwrap();
    let mut pixels = vec![0; 880 * 540 * 4];
    let mut render = |agent: &str, personal: &str| {
        let state = json!({"control":{"owner":agent},"personal":personal});
        shell.paint(&layout, &mut pixels, &state, false, "");
        let sample = |right: usize, y: usize| {
            let start = ((BAR + y) * 880 + 880 - right) * 4;
            [pixels[start + 2], pixels[start + 1], pixels[start]]
        };
        [
            sample(108, 90),
            sample(62, 90),
            sample(108, 160),
            sample(62, 160),
        ]
    };
    let [play, off, idle, stop] = render("paused", "Stopped");
    assert!(play[1] > 140 && play[1] > play[0]);
    assert!(stop[0] > 140 && stop[0] > stop[1]);
    assert_eq!(off, idle);
    assert_eq!(render("stopped", "Agent"), [off, stop, play, off]);
    assert_eq!(render("offline", "Offline"), [off; 4]);
}

#[test]
fn panel_keeps_desktop_scale_and_masks_only_its_footprint() {
    let closed = Layout::new(2560, 1492);
    let open = Layout::new(2560, 1492).with_panel(true);
    assert_eq!((closed.w, closed.h), (2560, 1440));
    assert_eq!(open.point(1280, 772), Some((960, 540)));
    assert_eq!(open.point(2400, 250), None);
    assert_eq!(open.point(2559, 1491), None);
    assert_eq!(
        open.point(2560 - PANEL as i16 - 1, 700),
        closed.point(2560 - PANEL as i16 - 1, 700)
    );
    assert!(closed.point(2400, 250).is_some());
}
