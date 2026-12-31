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
    // This is the last confirmed accessibility focus, never a pointer move.
    pub(crate) fn note_focus(
        &mut self,
        output: bdesk::portal::Monitor,
        (x, y, w, h): (i32, i32, i32, i32),
    ) {
        self.gesture = None;
        self.focus = y
            .checked_add(h / 2)
            .filter(|_| w > 0 && h > 0)
            .and_then(|mid| Endpoint::new(output, (x, mid)))
            .map(|tip| (Instant::now(), tip));
        if let Some(worker) = &self.wake {
            worker.unpark()
        }
    }
    pub(super) fn focus_tip(&self) -> Option<Endpoint> {
        self.focus
            .filter(|(when, _)| when.elapsed() < bdesk::indicator::CURSOR_HOLD)
            .map(|(_, tip)| tip)
    }
    fn desired(&self) -> Option<Key> {
        let action = self.flight.or_else(|| {
            self.activity
                .filter(|(_, time)| time.elapsed().as_millis() < 650)
                .map(|x| x.0)
        });
        if action == Some("screen-check") && !self.probe_visible {
            return None;
        }
        // Action text is part of the layer identity. Keep the label stable
        // while a marker points to the same last observed control.
        let focus = self.focus_tip();
        let action = if focus.is_some() {
            Some("Focus")
        } else {
            action
        };
        match (&self.control, &self.output, action.or(Some("In control"))) {
            (Control::Agent { who, .. }, Some(output), Some(op)) => Some((
                output.clone(),
                who.label.clone(),
                op,
                self.gesture.as_ref().map(|g| g.tip).or(focus),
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
            s.focus = None;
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
            let mut glide = bdesk::indicator::Glide::default();
            let mut last = None;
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
                let mut lost = shown
                    .as_mut()
                    .is_some_and(|(_, badge)| !badge.lock().is_ok_and(|mut b| b.current()));
                if let Some(((.., Some(tip)), badge)) = &shown {
                    let frame = tip.frame(&mut glide);
                    if last != Some(frame) {
                        lost |= !badge.lock().is_ok_and(|b| b.reposition(frame));
                        last = Some(frame);
                    }
                }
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
                    if let (Some((old, badge)), Some(key)) = (&mut shown, &next) {
                        if old.0 != key.0 || old.1 != key.1 {
                            glide = Default::default();
                        } else if !lost
                            && old.2 == key.2
                            && matches!((old.3,key.3),(Some(a),Some(b)) if a.same_orientation(b))
                        {
                            *old = key.clone();
                            s.badge = Some(Presentation::Shown(key.clone(), Live::new(badge)));
                            continue;
                        }
                    } else {
                        glide = Default::default();
                    }
                    // Invalidate before dropping the layer, even if the next
                    // action changes back while Wayland is responding.
                    s.badge = Some(Presentation::Changing);
                    next
                };
                last = desired
                    .as_ref()
                    .and_then(|key| key.3)
                    .map(|tip| tip.frame(&mut glide));
                drop(shown.take());
                let status = match desired {
                    Some(key) => match bdesk::indicator::Badge::at(&key.0, &key.1, key.2, last) {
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

#[cfg(test)]
mod tests;
