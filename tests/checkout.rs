use bdesk::checkout::{Control, Session};
use std::time::{Duration, Instant};

fn user(id: &str) -> Session {
    Session::new("hermes", "test-profile", id).unwrap()
}
#[test]
fn independent_sessions_cannot_release_or_renew_each_others_checkout() {
    let mut control = Control::default();
    let now = Instant::now();
    let first = user("first");
    let second = user("second");
    let lease = control.checkout(&first, now).unwrap();
    assert_eq!(control.checkout(&second, now), Err("busy"));
    assert_eq!(control.checkout(&first, now), Err("already_checked_out"));
    assert_eq!(control.release(&second, &lease, now), Err("not_owner"));
    assert_eq!(control.validate(&first, "", now), Err("stale_checkout"));
    control.release(&first, &lease, now).unwrap();
    let next = control.checkout(&first, now).unwrap();
    assert_ne!(lease, next);
    assert_eq!(control.validate(&first, &lease, now), Err("stale_checkout"));
}
#[test]
fn takeover_blocks_new_checkout_until_handback_and_invalidates_old_handles() {
    let mut c = Control::default();
    let now = Instant::now();
    let first = user("first");
    let lease = c.checkout(&first, now).unwrap();
    c.takeover();
    assert!(c.validate(&first, &lease, now).is_err());
    assert_eq!(c.checkout(&first, now), Err("human_control"));
    c.pause();
    let second = c.checkout(&first, now).unwrap();
    assert_ne!(lease, second);
    assert!(c.validate(&first, &lease, now).is_err());
}
#[test]
fn expiration_is_checked_at_dispatch_and_cannot_be_revived() {
    let mut c = Control::default();
    let start = Instant::now();
    let client = user("one");
    let lease = c.checkout(&client, start).unwrap();
    let late = start + Duration::from_secs(600);
    assert!(c.validate(&client, &lease, late).is_err());
    assert!(c.checkout(&user("two"), late).is_ok());
}
