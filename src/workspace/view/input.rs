use super::*;
use crate::workspace::seat::State;
impl Human {
    pub(super) fn send(&mut self, event: Input) -> Result<()> {
        let (kind, detail, x, y) = match event {
            Input::Move(x @ 0..=1919, y @ 0..=1079) => (6, 0, x, y),
            Input::Key(k @ 8..=255, down) => (if down { 2 } else { 3 }, k, 0, 0),
            Input::Button(b @ 1..=7, down) => (if down { 4 } else { 5 }, b, 0, 0),
            _ => return Err(BAD),
        };
        let display = self.display.as_ref().ok_or(XERR)?;
        let binding = (kind & !1, detail);
        if kind != 6 {
            let pressed = self.held.contains(&binding);
            if pressed == (kind % 2 == 0) {
                return Ok(());
            }
            // Record a possible press before dispatch. Remove only after release.
            if !pressed {
                self.held.push(binding)
            }
        }
        display
            .xtest_fake_input(kind, detail, 0, display.setup().roots[0].root, x, y, 0)
            .map_err(|_| IO)?
            .check()
            .map_err(|_| IO)?;
        if kind % 2 == 1 {
            self.held.retain(|v| *v != binding)
        }
        Ok(())
    }
    pub fn clear(&mut self) -> Result<()> {
        self.owner = None;
        while let Some(&(kind, code)) = self.held.last() {
            self.send(if kind == 2 {
                Input::Key(code, false)
            } else {
                Input::Button(code, false)
            })?;
        }
        self.display = None;
        Ok(())
    }
}
impl Seat {
    // Revocation never waits for the display. Keep the seat unavailable
    // until all pending input and compensating releases have settled.
    pub fn revoke(&self, s: &mut State) {
        s.control.pause();
        s.revoke_remote();
        s.stopped = true;
        let mut human = std::mem::take(&mut s.human);
        // A manual return or viewer disconnect ends the same editing interval as idle return.
        s.refresh |= human.owner.is_some();
        if human.held.is_empty() {
            return;
        }
        s.flight = Some("viewer-release");
        let seat = self.clone();
        thread::spawn(move || {
            let released = human.clear().is_ok();
            if let Ok(mut state) = seat.get() {
                state.flight =
                    (!released && !state.display_lost).then_some("viewer-release-unknown");
            }
        });
    }
    pub fn handback(&self, s: &mut State) -> Result<()> {
        if s.flight.is_none() {
            self.revoke(s);
        }
        if s.flight.is_some() {
            return Err(("refused", "in_flight"));
        }
        s.stopped = false;
        Ok(())
    }
}

impl Viewer {
    // Bind the destination before waiting for the host clipboard owner.
    pub(super) fn paste_target(&self) -> Result<Value> {
        let current = || {
            let s = self.seat.get()?;
            if s.human.owner != Some(self.id) || s.flight.is_some() || s.stopped {
                return Err(OWNER);
            }
            s.human.display.clone().ok_or(OWNER)
        };
        let display = current()?;
        let target = paste::target(&display);
        if !Arc::ptr_eq(&display, &current()?) {
            return Err(OWNER);
        }
        Ok(serde_json::json!({"target":target}))
    }
    pub(super) fn input(&self, peer: &UnixStream, events: Vec<Input>) -> Result<Value> {
        if events.len() > 64 {
            return Err(BAD);
        }
        let mut s = self.seat.get()?;
        if s.human.owner != Some(self.id) {
            return Err(OWNER);
        }
        if s.flight.is_some() {
            return Err(("refused", "in_flight"));
        }
        let mut human = std::mem::take(&mut s.human);
        s.human.owner = Some(self.id);
        s.flight = Some("viewer-input");
        let mut copied = None;
        let mut paste_cancelled = false;
        for event in events {
            drop(s);
            // A suspended server may wake after the viewer has gone away.
            // Check for hangup before dispatching each remaining event.
            use rustix::event::{PollFd, PollFlags, Timespec, poll};
            let connected = || {
                matches!(
                    poll(
                        &mut [PollFd::new(peer, PollFlags::RDHUP)],
                        Some(&Timespec::default())
                    ),
                    Ok(0)
                )
            };
            let allowed = || {
                connected()
                    && self
                        .seat
                        .get()
                        .is_ok_and(|s| s.human.owner == Some(self.id) && !s.stopped)
            };
            let sent = if !connected() {
                Err(IO)
            } else if let Input::Copy(key) = event {
                paste::copy(&mut human, key, allowed).map(|value| copied = value)
            } else if let Input::Paste(key, target, text) = event {
                let open = self.seat.get()?.open_display.clone();
                open.ok_or(IO)
                    .and_then(|open| paste::paste(&mut human, key, target, text, open, allowed))
                    .map(|sent| paste_cancelled = !sent)
            } else {
                human.send(event)
            };
            s = self.seat.get()?;
            if sent.is_err() || s.human.owner != Some(self.id) {
                s.flight = None;
                if !s.display_lost {
                    s.human = human;
                    self.seat.revoke(&mut s);
                }
                return Err(IO);
            }
        }
        s.human = human;
        s.flight = None;
        let mut status = self.status(&mut s);
        if paste_cancelled {
            status["paste_cancelled"] = true.into();
        }
        if let Some(text) = copied {
            status["copy"] = text.into();
        }
        Ok(status)
    }
}

// Return only our own active takeover. Rotate the checkout proof so input
// queued before takeover cannot run after it. Never clear a concurrent Stop.
impl Viewer {
    pub(super) fn return_control(&self) -> Result<()> {
        let mut s = self.seat.get()?;
        if s.stopped || s.human.owner != Some(self.id) {
            return Err(OWNER);
        }
        if s.flight.is_some() {
            self.seat.revoke(&mut s);
            return Err(("refused", "in_flight"));
        }
        let mut human = std::mem::take(&mut s.human);
        s.flight = Some("viewer-release");
        drop(s);
        let released = human.clear();
        let mut s = self.seat.get()?;
        if released.is_err() {
            self.seat.revoke(&mut s);
            s.flight = (!s.display_lost).then_some("viewer-release-unknown");
            return Err(IO);
        }
        s.flight = None;
        if s.stopped || s.display_lost || s.manager_lost || s.registry_lost {
            self.seat.revoke(&mut s);
            return Err(OWNER);
        }
        s.control.pause();
        s.revoke_remote();
        s.refresh = true;
        let Some((who, expires)) = human.previous else {
            return Ok(());
        };
        let now = std::time::Instant::now();
        if now >= expires {
            return Ok(());
        }
        let proof = s.control.checkout(&who, now).map_err(|c| ("refused", c))?;
        s.link_start = crate::workspace::seat::link_time();
        // Keep replacement checkouts out until publication finishes. Stop remains independent.
        s.flight = Some("viewer-release");
        drop(s);
        let published = service::publish_ticket(service::Target::Private, &who, &proof);
        let mut s = self.seat.get()?;
        s.flight = None;
        if published.is_err() {
            let _ = s.control.release(&who, &proof, std::time::Instant::now());
            return Err(IO);
        }
        Ok(())
    }
}

// A normal window may contain an inline sign-in page. The owner accepts
// timed return there. Keep dialogs, menu grabs and ambiguous focus with them.
pub(super) fn ordinary_window(x: &RustConnection) -> bool {
    use x11rb::protocol::xproto::{AtomEnum, MapState};
    let check = || {
        let keyboard = paste::target(x)?;
        let root = x.setup().roots[0].root;
        let prop = x
            .intern_atom(true, b"_NET_ACTIVE_WINDOW")
            .ok()?
            .reply()
            .ok()?
            .atom;
        let active = || {
            x.get_property(false, root, prop, AtomEnum::WINDOW, 0, 1)
                .ok()?
                .reply()
                .ok()?
                .value32()?
                .next()
        };
        let id = active()?;
        if keyboard != id && x.query_tree(keyboard).ok()?.reply().ok()?.parent != id {
            return None;
        }
        crate::workspace::manager::normal_client(x, id)?;
        let attrs = x.get_window_attributes(id).ok()?.reply().ok()?;
        (attrs.map_state == MapState::VIEWABLE
            && !attrs.override_redirect
            && active() == Some(id)
            && paste::target(x) == Some(keyboard))
        .then_some(())
    };
    check().is_some()
}
