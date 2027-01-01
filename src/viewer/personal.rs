//! Independent operator socket. Never route viewer input into a personal app.
use super::{Duration, Instant, Value, service, thread};
use std::sync::mpsc::{self, Receiver, SyncSender};
pub(super) struct Panel {
    command: SyncSender<&'static str>,
    updates: Receiver<(Instant, bool, Value)>,
    current: Value,
    refreshed: Instant,
    pending: bool,
    message: Option<&'static str>,
}
impl Panel {
    pub fn new() -> Self {
        let (command, rx) = mpsc::sync_channel(1);
        let (send, updates) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut op = "status";
            loop {
                let reply = crate::envelope(service::call(service::Target::Personal, &[op]));
                if send.send((Instant::now(), op != "status", reply)).is_err() {
                    break;
                }
                op = match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(op) => op,
                    Err(mpsc::RecvTimeoutError::Timeout) => "status",
                    Err(_) => break,
                };
            }
        });
        Self {
            command,
            updates,
            current: Value::Null,
            refreshed: Instant::now(),
            pending: false,
            message: None,
        }
    }
    pub fn submit(&mut self, stop: bool) {
        if self.pending {
            return;
        }
        let op = if stop {
            "stop"
        } else if self.current["control"]["owner"] == "stopped"
            && self.refreshed.elapsed() < Duration::from_secs(1)
        {
            "handback"
        } else {
            return;
        };
        if self.command.try_send(op).is_ok() {
            self.pending = true;
        }
    }
    pub fn status(&mut self) -> &'static str {
        while let Ok((time, acknowledgement, reply)) = self.updates.try_recv() {
            self.refreshed = time;
            self.current = reply["data"].clone();
            if self.pending && !acknowledgement {
                continue;
            }
            self.pending = false;
            self.message = match reply["code"].as_str() {
                Some("personal_service_unavailable") => Some("Offline"),
                Some("service_revision_mismatch") => Some("Version mismatch"),
                Some(_) => Some("Check status"),
                None => None,
            };
        }
        if self.refreshed.elapsed() > Duration::from_secs(1) {
            self.current = Value::Null;
            return "Offline";
        }
        if self.pending {
            return "Pending";
        }
        if let Some(message) = self.message {
            return message;
        }
        let owner = self.current["control"]["owner"].as_str();
        if owner.is_none() {
            return "Offline";
        }
        if crate::health::revision_mismatch(
            &self.current["service_revision"],
            bdesk::package::service_revision(),
        ) {
            return match owner {
                Some("stopped") => "Stopped · mismatch",
                Some("agent") => "Agent · mismatch",
                Some("human") => "You · mismatch",
                _ => "Version mismatch",
            };
        }
        match owner {
            Some("stopped") => "Stopped",
            Some("human") => "You",
            Some("agent") => "Agent",
            _ if self.current["loss"].is_string() => "Needs attention",
            _ if !self.current["in_flight"].is_null() => "Busy",
            Some("paused") => "Available",
            _ => "Check status",
        }
    }
}

#[test]
fn status_does_not_acknowledge_an_operator_request() {
    let (command, rx) = mpsc::sync_channel(1);
    let (send, updates) = mpsc::sync_channel(1);
    let mut panel = Panel {
        command,
        updates,
        current: Value::Null,
        refreshed: Instant::now(),
        pending: false,
        message: None,
    };
    let foreign = |owner: &str| serde_json::json!({"data":{"service_revision":"other","control":{"owner":owner}}});
    send.send((Instant::now(), false, foreign("paused")))
        .unwrap();
    assert_eq!(panel.status(), "Version mismatch");
    panel.submit(true);
    assert_eq!(rx.try_recv().unwrap(), "stop");
    send.send((
        Instant::now(),
        false,
        serde_json::json!({"data":{"control":{"owner":"stopped"}}}),
    ))
    .unwrap();
    assert_eq!(panel.status(), "Pending");
    panel.submit(false);
    assert!(rx.try_recv().is_err());
    send.send((Instant::now(), true, foreign("stopped")))
        .unwrap();
    assert_eq!(panel.status(), "Stopped · mismatch");
    let mut current = foreign("paused");
    current["data"]["service_revision"] = serde_json::json!(bdesk::package::service_revision());
    if !bdesk::package::PACKAGED || bdesk::package::service_revision().is_some() {
        send.send((Instant::now(), false, current.clone())).unwrap();
        assert_eq!(panel.status(), "Available");
        current["data"]["loss"] = "disconnect".into();
        send.send((Instant::now(), false, current)).unwrap();
        assert_eq!(panel.status(), "Needs attention");
    }
    panel.refreshed = Instant::now() - Duration::from_secs(2);
    assert_eq!(panel.status(), "Offline");
}
