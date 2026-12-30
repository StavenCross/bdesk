use super::*;

use bdesk::{
    directed::Window,
    indicator::{Badge, Endpoint, Live},
};
type Key = (String, String, &'static str, Option<Endpoint>);

pub(super) struct Gesture {
    connection: RustConnection,
    pid: u32,
    window: Window,
    tip: Endpoint,
}

pub(super) enum Presentation {
    Hidden,
    Changing,
    Shown(Key, Live),
    Unavailable,
}

impl State {
    fn desired(&self) -> Option<Key> {
        let action = self.flight.or_else(|| {
            self.activity
                .filter(|(_, time)| time.elapsed().as_millis() < 650)
                .map(|x| x.0)
        });
        if action == Some("screen-check") && !self.probe_visible {
            return None;
        }
        match (&self.control, &self.output, action.or(Some("In control"))) {
            (Control::Agent { who, .. }, Some(output), Some(op)) => Some((
                output.clone(),
                who.label.clone(),
                op,
                self.gesture.as_ref().map(|g| g.tip),
            )),
            _ => None,
        }
    }

    // A previous operation may still be visible during an asynchronous update.
    pub fn indicator(&self) -> Option<&'static str> {
        Some(match self.badge.as_ref()? {
            Presentation::Shown(key, _) if self.desired().as_ref() == Some(key) => "shown",
            Presentation::Hidden if self.desired().is_none() => "hidden",
            Presentation::Unavailable => "unavailable",
            _ => "changing",
        })
    }
}

impl Seat {
    // Recheck the current action label and lease together after slow queries.
    pub fn directed_ready(
        &self,
        who: &Session,
        proof: &str,
    ) -> std::result::Result<(), &'static str> {
        let mut state = self.get().map_err(|e| e.1)?;
        state.control.validate(who, proof, Instant::now())?;
        if !matches!(state.flight, Some("key" | "click" | "drag" | "hover"))
            || state.indicator() != Some("shown")
        {
            return Err("indicator_unavailable");
        }
        // Re-read the layer immediately at the dispatch boundary. The monitor
        // thread may still be waiting on geometry from the X server.
        match &state.badge {
            Some(Presentation::Shown(_, live)) => live.check(),
            _ => Err("indicator_unavailable"),
        }
    }

    pub fn confirm_gesture(
        &self,
        connection: RustConnection,
        pid: u32,
        window: Window,
        tip: Endpoint,
    ) {
        if let Ok(mut s) = self.get()
            && matches!(s.control, Control::Agent { .. })
            && matches!(s.flight, Some("click" | "drag" | "hover"))
        {
            s.gesture = Some(Arc::new(Gesture {
                connection,
                pid,
                window,
                tip,
            }));
            if let Some(worker) = &s.wake {
                worker.unpark()
            }
        }
    }

    // The compositor never runs on the agent dispatch thread. No frame timer
    // or indicator connection is needed while the indicator is hidden.
    pub fn monitor_actions(&self) -> Result<()> {
        let weak = Arc::downgrade(&self.0);
        let worker = std::thread::spawn(move || {
            let mut shown: Option<(Key, Arc<Mutex<Badge>>)> = None;
            loop {
                if shown.is_none() {
                    std::thread::park()
                } else {
                    std::thread::park_timeout(std::time::Duration::from_millis(25))
                }
                let Some(shared) = weak.upgrade() else { break };
                // Never hold checkout or Stop behind an X round trip.
                let Ok(sample) = shared.lock().map(|s| s.gesture.clone()) else {
                    break;
                };
                let valid = sample
                    .as_ref()
                    .is_none_or(|g| Window::focused(&g.connection, g.pid) == Ok(g.window));
                let lost = shown
                    .as_mut()
                    .is_some_and(|(_, badge)| !badge.lock().is_ok_and(|mut b| b.current()));
                let desired = {
                    let Ok(mut s) = shared.lock() else { break };
                    s.control.expire(Instant::now());
                    if !matches!(s.control, Control::Agent { .. }) {
                        s.revoke_remote()
                    }
                    if s.gesture.as_ref().map(Arc::as_ptr) != sample.as_ref().map(Arc::as_ptr) {
                        continue;
                    }
                    if !valid || s.desired().is_none() {
                        s.gesture = None;
                    }
                    let next = s.desired();
                    if shown.as_ref().map(|(key, _)| key) == next.as_ref() && !lost {
                        continue;
                    }
                    // Invalidate before dropping the layer, even if the next
                    // action changes back while Wayland is responding.
                    s.badge = Some(Presentation::Changing);
                    next
                };
                drop(shown.take());
                let status = match desired {
                    Some(key) => match bdesk::indicator::Badge::at(&key.0, &key.1, key.2, key.3) {
                        Ok(badge) => {
                            let badge = Arc::new(Mutex::new(badge));
                            let live = Live::new(&badge);
                            shown = Some((key.clone(), badge));
                            Presentation::Shown(key, live)
                        }
                        Err(_) => Presentation::Unavailable,
                    },
                    None => Presentation::Hidden,
                };
                if let Ok(mut s) = shared.lock() {
                    s.badge = Some(status)
                }
            }
        });
        let mut s = self.get()?;
        s.wake = Some(worker.thread().clone());
        s.badge = Some(Presentation::Hidden);
        Ok(())
    }
}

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
