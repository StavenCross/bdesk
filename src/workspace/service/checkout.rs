//! Validate the lease again after slow workspace startup or recovery.
use super::*;
impl Server {
    pub(super) fn checkout(
        &mut self,
        who: Session,
        mut state: std::sync::MutexGuard<'_, super::super::seat::State>,
    ) -> Result<(Value, String)> {
        let refused = |e| ("refused", e);
        state.control.expire(Instant::now());
        if matches!(state.control, bdesk::checkout::Control::Paused) {
            state.activity = None;
            state.revoke_remote();
        }
        let proof = state
            .control
            .checkout(&who, Instant::now())
            .map_err(refused)?;
        state.link_start = crate::workspace::seat::link_time();
        state.clear_gesture();
        let replace = state.display_lost;
        let restore = state.manager_lost;
        let registry = state.registry_lost;
        drop(state);
        if replace {
            // Only after confirmed server exit and operator handback.
            // Drop outside the seat lock so emergency stop stays live.
            self.desktop = None;
        }
        if self.desktop.is_none() {
            match DesktopState::start(self.target) {
                Ok(desktop) => {
                    let mut state = self.seat.get()?;
                    if let Backend::Private(ws) = &desktop.backend {
                        state.server_pid = Some(ws.server_pid);
                        state.manager_pid = ws.manager_pid;
                        state.registry_pid = ws.registry_pid;
                        state.display_lost = false;
                        state.open_display = Some(ws.open_display.clone());
                        state.display = Some(ws.x.clone())
                    }
                    state.running = true;
                    self.desktop = Some(desktop);
                }
                Err(e) => {
                    let _ = self
                        .seat
                        .get()?
                        .control
                        .release(&who, &proof, Instant::now());
                    return Err(e);
                }
            }
        }
        let desk = self.desktop.as_mut().unwrap();
        if restore && let Backend::Private(ws) = &mut desk.backend {
            if let Err(e) = ws.restore_manager() {
                self.seat.operator("stop")?;
                return Err(e);
            }
            let mut state = self.seat.get()?;
            if state.display_lost {
                return Err(refused("private_display_lost"));
            }
            state.manager_pid = ws.manager_pid;
            state.manager_lost = false;
        }
        if registry {
            if let Err(e) = desk.restore_registry() {
                // A human can still take over while registry repair waits.
                let mut state = self.seat.get()?;
                if state.control.release(&who, &proof, Instant::now()).is_ok() {
                    state.stopped = true;
                }
                return Err(e);
            }
            let mut state = self.seat.get()?;
            if state.display_lost {
                return Err(refused("private_display_lost"));
            }
            if let Backend::Private(ws) = &desk.backend {
                state.registry_pid = ws.registry_pid;
                state.registry_lost = false;
            }
        }
        if let Err(e) = desk.backend.refresh(&desk.bus) {
            let _ = self
                .seat
                .get()?
                .control
                .release(&who, &proof, Instant::now());
            return Err(e);
        }
        desk.browser = Default::default();
        desk.invalidate();
        let mut state = self.seat.get()?;
        if let Backend::Personal { seat, .. } = &desk.backend {
            state.output = seat.name()
        }
        state
            .control
            .validate(&who, &proof, Instant::now())
            .map_err(refused)?;
        drop(state);
        if publish_ticket(self.target, &who, &proof).is_err() {
            let _ = self.release(&who, &proof);
            return Err(("unavailable", "checkout_write_failed"));
        }
        let mut state = self.seat.get()?;
        state
            .control
            .validate(&who, &proof, Instant::now())
            .map_err(refused)?;
        if let Some(worker) = &state.wake {
            worker.unpark();
        }
        Ok((
            json!({"control":state.control.status(Instant::now())}),
            proof,
        ))
    }
}

#[test]
fn cleanup_accepts_only_session_file_names() {
    let valid = Session::new("codex", "Test", "one").unwrap();
    assert!(ticket_name(&valid.binding));
    for bad in [
        "",
        "operator",
        "../other",
        "lock",
        &"g".repeat(64),
        &"0".repeat(63),
        &format!("/{}", "a".repeat(63)),
    ] {
        assert!(!ticket_name(bad));
    }
}

fn ticket_name(binding: &str) -> bool {
    binding.len() == 64 && binding.bytes().all(|b| b.is_ascii_hexdigit())
}

// Only the serial request handler may remove a released ticket. A CLI
// cleaning up after receiving its reply could delete a newer checkout.
pub(super) fn retire_ticket(target: Target, who: &Session) -> bool {
    if !ticket_name(&who.binding) {
        return false;
    }
    let Ok(dir) = directory(target) else {
        return false;
    };
    match fs::remove_file(dir.join(&who.binding)) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

impl Server {
    pub(super) fn release(&mut self, who: &Session, proof: &str) -> Result<Value> {
        let mut state = self.seat.get()?;
        state
            .control
            .release(who, proof, Instant::now())
            .map_err(|e| ("refused", e))?;
        state.activity = None;
        state.revoke_remote();
        let mut status = state.status();
        drop(state);
        if !retire_ticket(self.target, who) {
            status["warning"] = json!("checkout_cleanup_failed");
        }
        let desktop = self.desktop.as_mut().ok_or(IO)?;
        desktop.browser = Default::default();
        desktop.invalidate();
        Ok(status)
    }
}

// Publish before replying. A late client must never replace a newer grant.
// File I/O stays outside the seat lock so the operator can always stop input.
pub(crate) fn publish_ticket(target: Target, who: &Session, proof: &str) -> Result<()> {
    if !ticket_name(&who.binding) {
        return Err(BAD);
    }
    let dir = directory(target)?;
    let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(|_| IO)?;
    file.write_all(proof.as_bytes()).map_err(|_| IO)?;
    file.persist(dir.join(&who.binding)).map_err(|_| IO)?;
    Ok(())
}
