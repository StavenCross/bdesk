use super::*;
#[test]
fn failed_release_still_releases_modifiers_and_discards_session() {
    let mut calls = Vec::new();
    let mut cached = Some(());
    let result = chord(
        &[1, 2],
        || Ok(()),
        |symbol, pressed| {
            calls.push((symbol, pressed));
            if symbol == 2 && !pressed {
                Err(UNKNOWN)
            } else {
                Ok(())
            }
        },
    );
    let retired = retire_on_failure(&mut cached, &result);
    assert!(retired.is_some() && cached.is_none());
    assert_eq!(result, Err(UNKNOWN));
    assert_eq!(calls, [(1, true), (2, true), (2, false), (1, false)]);
}

#[test]
fn disconnected_during_consent_cannot_type() {
    let live = std::cell::Cell::new(true);
    let auth = || ensure_live(|| live.get()).map_err(|e| ("refused", e));
    assert!(auth().is_ok());
    live.set(false);
    let mut sent = Vec::new();
    assert!(
        chord(&[0xff0d], auth, |k, down| {
            sent.push((k, down));
            Ok(())
        })
        .is_err()
    );
    assert!(sent.is_empty());
    live.set(true);
    assert!(
        chord(&[0xffe3, 0xff0d], auth, |k, down| {
            sent.push((k, down));
            live.set(false);
            Ok(())
        })
        .is_err()
    );
    assert_eq!(sent, [(0xffe3, true), (0xffe3, false)]);
}

#[test]
fn switching_windows_stops_the_batch_after_first_release() {
    let active = std::cell::Cell::new(true);
    let mut events = vec![];
    let result = send_batch(
        &[vec![97], vec![98]],
        false,
        || active.get().then_some(()).ok_or(STALE),
        |k, down| {
            events.push((k, down));
            active.set(false);
            Ok(())
        },
    );
    assert_eq!(events, [(97, true), (97, false)]);
    assert_eq!(result, Err(UNKNOWN));
}

#[test]
fn stalled_clipboard_owner_is_reaped_on_cancellation() {
    let mut cmd = std::process::Command::new("/usr/bin/sleep");
    cmd.arg("8");
    let start = Instant::now();
    assert!(clipboard::publish(&mut cmd, "hello", || false).is_err());
    assert!(start.elapsed().as_secs() < 2);
}
