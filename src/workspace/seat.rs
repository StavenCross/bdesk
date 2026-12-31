//! Operator commands remain available even if the agent's accessibility call stalls.
mod badge;
mod outputs;
mod remote;
use super::{Result, XERR};
use bdesk::checkout::{Control, Session};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};
use x11rb::rust_connection::RustConnection;

// Sample the same monotonic clock in the handler and controller so a
// request queued before a takeover cannot run under the next operator.
pub(super) fn link_time() -> i128 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    i128::from(t.tv_sec) * 1_000_000_000 + i128::from(t.tv_nsec)
}
#[derive(Default)]
pub struct State {
    pub link_start: i128,
    pub(super) remote: Option<Arc<bdesk::portal::Remote>>,
    pub control: Control,
    pub running: bool,
    pub server_pid: Option<rustix::process::Pid>,
    pub manager_pid: Option<rustix::process::Pid>,
    pub registry_pid: Option<rustix::process::Pid>,
    pub registry_lost: bool,
    pub manager_lost: bool,
    pub display_lost: bool,
    pub display: Option<Arc<RustConnection>>,
    pub(super) open_display: Option<super::DisplayOpener>,
    pub flight: Option<&'static str>,
    pub pointer: Option<super::pointer::Point>,
    pub stopped: bool,
    pub output: Option<String>,
    probe_visible: bool,
    badge: Option<badge::Presentation>,
    gesture: Option<Arc<badge::Gesture>>,
    pub(super) wake: Option<std::thread::Thread>,
    pub monitor_loss: Option<&'static str>,
    pub activity: Option<(&'static str, Instant)>,
    pub human: super::view::Human,
    pub refresh: bool,
}
// Observe without reaping. The workspace owns child cleanup.
pub(super) fn child_exited(pid: rustix::process::Pid) -> rustix::io::Result<bool> {
    use rustix::process::{WaitId, WaitIdOptions as W, waitid};
    rustix::io::retry_on_intr(|| waitid(WaitId::Pid(pid), W::EXITED | W::NOHANG | W::NOWAIT))
        .map(|status| status.is_some())
}
#[derive(Default, Clone)]
pub struct Seat(pub(super) Arc<Mutex<State>>);
impl Seat {
    pub fn get(&self) -> Result<MutexGuard<'_, State>> {
        let mut state = self.0.lock().map_err(|_| XERR)?;
        let exited = |child: Option<rustix::process::Pid>| -> Result<bool> {
            let Some(pid) = child else { return Ok(false) };
            child_exited(pid).map_err(|_| ("unavailable", "display_process_unverified"))
        };
        if exited(state.server_pid)? {
            state.registry_pid = None;
            state.registry_lost = false;
            state.manager_pid = None;
            state.manager_lost = false;
            state.server_pid = None;
            state.running = false;
            state.display_lost = true;
            if state.flight == Some("viewer-release-unknown") {
                state.flight = None;
            }
            state.display = None;
            state.open_display = None;
            state.control.pause();
            state.revoke_remote();
            state.stopped = true;
            // Held keys belonged to a now-dead server. Never send their
            // releases to a replacement, even if it gets the same X number.
            state.human = Default::default();
            state.pointer = None;
            state.activity = None;
        } else if exited(state.manager_pid)? {
            state.manager_pid = None;
            state.manager_lost = true;
            self.revoke(&mut state);
        }
        if exited(state.registry_pid)? {
            state.registry_pid = None;
            state.registry_lost = true;
            // The human viewer does not need the accessibility registry.
            if matches!(state.control, Control::Agent { .. }) {
                self.revoke(&mut state);
            }
        }
        Ok(state)
    }
    pub fn operator(&self, op: &str) -> Result<Value> {
        let mut state = self.get()?;
        match op {
            "status" => {}
            "stop" => self.revoke(&mut state),

            "play" if !state.stopped => return Err(("refused", "not_stopped")),
            "play" | "handback" if state.stopped || matches!(state.control, Control::Human) => {
                if let Some(reason) = state.monitor_loss {
                    return Err(("unavailable", reason));
                }
                self.handback(&mut state)?;
            }
            _ => return Err(("refused", "invalid_operator_command")),
        }
        Ok(state.status())
    }
    // Expire stale input without latching the operator’s Stop button.
    pub fn session_changed(&self) {
        if let Ok(mut state) = self.get()
            && matches!(state.control, Control::Agent { .. })
        {
            state.control.pause();
            state.revoke_remote();
        }
    }
    pub fn monitor_lock(&self) -> Result<()> {
        use zbus::blocking::{Proxy, connection::Builder};
        let error = ("unavailable", "lock_signal_unavailable");
        let bus = Builder::session()
            .map_err(|_| error)?
            .method_timeout(std::time::Duration::from_secs(2))
            .build()
            .map_err(|_| error)?;
        let proxy = Proxy::new(
            &bus,
            "org.freedesktop.ScreenSaver",
            "/ScreenSaver",
            "org.freedesktop.ScreenSaver",
        )
        .map_err(|_| error)?;
        let changes = proxy.receive_signal("ActiveChanged").map_err(|_| error)?;
        // A new locker can report unlocked without knowing whether the old
        // checkout crossed a lock boundary. Never carry authority across it.
        let owners = proxy.receive_owner_changed().map_err(|_| error)?;
        self.watch_lock(owners.map(|_| true));
        self.watch_lock(changes.map(|s| s.body().deserialize::<bool>().unwrap_or(true)));
        Ok(())
    }
    fn watch_lock(&self, events: impl Iterator<Item = bool> + Send + 'static) {
        let owner = self.clone();
        std::thread::spawn(move || {
            for revoke in events {
                if revoke {
                    owner.session_changed()
                }
            }
            owner.monitor_failed("lock_signal_lost");
        });
    }
    fn monitor_failed(&self, reason: &'static str) {
        if let Ok(mut state) = self.get() {
            state.control.pause();
            state.revoke_remote();
            state.monitor_loss.get_or_insert(reason);
        }
    }
    pub fn begin(&self, who: &Session, proof: &str, op: &'static str) -> Result<Flight> {
        let mut state = self.get()?;
        state
            .control
            .validate(who, proof, Instant::now())
            .map_err(|e| ("refused", e))?;
        if state.flight.is_some() {
            return Err(("refused", "in_flight"));
        }
        state.pointer = None;
        if op != "observe" {
            state.gesture = None;
        }
        state.flight = Some(op);
        if let Some(worker) = &state.wake {
            worker.unpark()
        }
        Ok(Flight(self.clone()))
    }
}
impl State {
    pub(super) fn clear_gesture(&mut self) {
        self.gesture = None;
    }
    pub fn status(&mut self) -> Value {
        let control = if self.stopped {
            json!({"owner":"stopped"})
        } else {
            self.control.status(Instant::now())
        };
        if control["owner"] != "agent"
            || self
                .activity
                .is_some_and(|(_, at)| at.elapsed().as_millis() > 650)
        {
            self.pointer = None;
            self.activity = None;
        }
        let mut status = json!({"control":control,"indicator":self.indicator(),"running":self.running,"in_flight":self.flight,"activity":self.activity.map(|a|a.0)});
        if self.gesture.is_some() && self.indicator() == Some("shown") {
            status["gesture_configured"] = true.into();
        }
        if let Some(reason) = self.monitor_loss {
            status["loss"] = json!(reason);
        } else if self.display_lost {
            status["loss"] = json!("private_display_lost");
        } else if self.manager_lost {
            status["loss"] = json!("private_manager_lost");
        } else if self.registry_lost {
            status["loss"] = json!("private_registry_lost");
        }
        status
    }
}
pub struct Flight(Seat);
impl Flight {
    pub fn probe_visible(&self, visible: bool) -> Result<()> {
        let mut state = self.0.get()?;
        state.probe_visible = visible;
        if let Some(worker) = &state.wake {
            worker.unpark();
        }
        Ok(())
    }
}
impl Drop for Flight {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.get() {
            state.probe_visible = false;
            if let Some(worker) = &state.wake {
                worker.unpark();
            }
            state.activity = state
                .flight
                .take()
                .filter(|op| *op != "screen-check")
                .map(|op| (op, Instant::now()));
        }
    }
}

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

#[cfg(test)]
mod transitions;
