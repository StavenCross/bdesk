use super::*;
#[test]
fn stop_revokes_even_during_an_effect() {
    let seat = Seat::default();
    let who = Session::new("codex", "Test", "one").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let action = seat.begin(&who, &proof, "save").unwrap();
    assert_eq!(seat.operator("stop").unwrap()["in_flight"], "save");
    assert!(seat.operator("handback").is_err());
    drop(action);
    seat.operator("handback").unwrap();
    assert!(seat.begin(&who, &proof, "save").is_err());
}

#[test]
fn brief_action_label_never_leaks_to_the_next_controller() {
    let seat = Seat::default();
    let who = Session::new("codex", "Test", "a").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    drop(seat.begin(&who, &proof, "type").unwrap());
    let status = seat.operator("status").unwrap();
    assert!(status["in_flight"].is_null());
    assert_eq!(status["activity"], "type");
    assert!(seat.operator("stop").unwrap()["activity"].is_null());
}

#[test]
fn intervening_screen_lock_invalidates_personal_checkout() {
    let seat = Seat::default();
    let user = Session::new("codex", "Test", "a").unwrap();
    let lease = seat
        .get()
        .unwrap()
        .control
        .checkout(&user, Instant::now())
        .unwrap();
    seat.session_changed();
    assert_eq!(
        seat.operator("status").unwrap()["control"]["owner"],
        "paused"
    );
    assert!(seat.begin(&user, &lease, "type").is_err());
}
