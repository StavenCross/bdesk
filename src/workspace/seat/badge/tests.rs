use super::*;
#[test]
fn prior_badge_cannot_confirm_a_different_action() {
    let seat = Seat::default();
    let who = Session::new("codex", "Test", "one").unwrap();
    let proof = {
        let mut s = seat.get().unwrap();
        s.output = Some("Virtual-1".into());
        s.control.checkout(&who, Instant::now()).unwrap()
    };
    let first = seat.begin(&who, &proof, "type").unwrap();
    let old = seat.get().unwrap().desired().unwrap();
    seat.get().unwrap().badge = Some(Presentation::Shown(old.clone(), Live::default()));
    assert_eq!(seat.operator("status").unwrap()["indicator"], "shown");
    drop(first);
    let second = seat.begin(&who, &proof, "save").unwrap();
    assert_eq!(seat.operator("status").unwrap()["indicator"], "changing");
    let current = seat.get().unwrap().desired().unwrap();
    seat.get().unwrap().badge = Some(Presentation::Shown(current, Live::default()));
    assert_eq!(seat.operator("status").unwrap()["indicator"], "shown");
    seat.get().unwrap().output = Some("Virtual-2".into());
    assert_ne!(seat.operator("status").unwrap()["indicator"], "shown");
    // A late compositor acknowledgement after Stop cannot establish visibility.
    seat.operator("stop").unwrap();
    seat.get().unwrap().badge = Some(Presentation::Shown(old, Live::default()));
    assert_ne!(seat.operator("status").unwrap()["indicator"], "shown");
    drop(second);
    seat.operator("handback").unwrap();
    let next = Session::new("codex", "Test", "two").unwrap();
    let lease = {
        let mut s = seat.get().unwrap();
        s.output = Some("Virtual-1".into());
        s.control.checkout(&next, Instant::now()).unwrap()
    };
    let _new_action = seat.begin(&next, &lease, "type").unwrap();
    assert_eq!(seat.operator("status").unwrap()["indicator"], "changing");
}

#[test]
fn directed_dispatch_requires_current_indicator_and_checkout() {
    let seat = Seat::default();
    let who = Session::new("codex", "Test", "direct").unwrap();
    let proof = {
        let mut s = seat.get().unwrap();
        s.output = Some("Virtual-1".into());
        s.control.checkout(&who, Instant::now()).unwrap()
    };
    let _flight = seat.begin(&who, &proof, "key").unwrap();
    let check = || seat.directed_ready(&who, &proof);
    assert_eq!(check(), Err("indicator_unavailable"));
    let current = seat.get().unwrap().desired().unwrap();
    seat.get().unwrap().badge = Some(Presentation::Shown(current, Live::default()));
    // An earlier acknowledgement cannot authorize a key after layer loss.
    assert_eq!(check(), Err("indicator_unavailable"));
    seat.get().unwrap().output = Some("Virtual-2".into());
    assert_eq!(check(), Err("indicator_unavailable"));
    seat.operator("stop").unwrap();
    assert_eq!(check(), Err("stale_checkout"));
}
#[test]
fn checkout_keeps_identity_visible_without_inventing_activity() {
    let seat = Seat::default();
    let who = Session::new("codex", "Fixture", "checkout").unwrap();
    let mut s = seat.get().unwrap();
    s.output = Some("Virtual-1".into());
    let proof = s.control.checkout(&who, Instant::now()).unwrap();
    assert_eq!(s.desired().unwrap().2, "In control");
    s.activity = Some(("type", Instant::now() - std::time::Duration::from_secs(1)));
    assert_eq!(s.desired().unwrap().2, "In control");
    s.control.release(&who, &proof, Instant::now()).unwrap();
    assert!(s.desired().is_none());
}
#[test]
fn focus_marker_expires_and_clears_on_control_change() {
    let seat = Seat::default();
    let who = Session::new("codex", "Test", "one").unwrap();
    let monitor = bdesk::portal::Monitor {
        position: (100, 0),
        size: (1200, 900),
    };
    let mut s = seat.get().unwrap();
    s.control.checkout(&who, Instant::now()).unwrap();
    s.output = Some("main".into());
    let point = |s: &State| s.desired().and_then(|k| k.3);
    assert!(point(&s).is_none());
    s.note_focus(monitor, (120, 50, 80, 30));
    assert!(point(&s) == Endpoint::new(monitor, (120, 65)));
    s.focus.as_mut().unwrap().0 -= std::time::Duration::from_secs(5);
    assert!(point(&s).is_none());
    s.note_focus(monitor, (10, 25, 60, 20));
    assert!(point(&s).is_none());
    s.note_focus(monitor, (120, 50, 80, 30));
    s.clear_gesture();
    assert!(point(&s).is_none());
    s.note_focus(monitor, (120, 50, 80, 30));
    s.control.pause();
    assert!(point(&s).is_none());
}
#[test]
fn shortcut_keeps_the_same_layer_until_focus_is_resolved() {
    let seat = Seat::default();
    let who = Session::new("codex", "Test", "one").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    seat.get().unwrap().note_focus(
        bdesk::portal::Monitor {
            position: (0, 0),
            size: (1920, 1080),
        },
        (50, 50, 10, 20),
    );
    let mut s = seat.get().unwrap();
    s.output = Some("main".into());
    let before = s.desired().unwrap();
    s.focus.as_mut().unwrap().0 -= std::time::Duration::from_secs(4);
    assert!(s.desired() == Some(before.clone()));
    drop(s);
    let flight = seat.begin(&who, &proof, "shortcut").unwrap();
    let mut s = seat.get().unwrap();
    assert!(s.desired() == Some(before.clone()));
    let output = bdesk::portal::Monitor {
        position: (0, 0),
        size: (1920, 1080),
    };
    s.note_focus(output, (50, 50, 10, 20));
    drop(s);
    drop(flight);
    let mut s = seat.get().unwrap();
    assert!(s.desired() == Some(before.clone()));
    s.activity.as_mut().unwrap().1 -= std::time::Duration::from_secs(1);
    s.focus.as_mut().unwrap().0 -= std::time::Duration::from_secs(2);
    assert!(s.desired() == Some(before.clone()));
    s.note_focus(output, (90, 90, 10, 20));
    assert!(s.desired().unwrap().3 == Endpoint::new(output, (90, 100)));
    s.clear_gesture();
    assert!(s.desired().unwrap().3.is_none());
    s.note_focus(output, (90, 90, 10, 20));
    drop(s);
    seat.operator("stop").unwrap();
    assert!(seat.get().unwrap().desired().is_none());
}
