//! Serialized desktop control over an owner-only local Unix socket.
//! Same-UID clients are trusted, but different sessions never share checkouts.
mod links;
pub(crate) use links::open_web;
mod checkout;
pub(super) use checkout::publish_ticket;
#[cfg(test)]
mod disconnect;
use super::agent::DesktopState;
use bdesk::package::{REVISION, endpoint};
const MISMATCH: (&str, &str) = ("refused", "service_revision_mismatch");
use super::backend::Backend;
pub use super::backend::Target;
use super::seat::Seat;
use bdesk::checkout::Session;
use rustix::{net::sockopt::socket_peercred, process::getuid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    time::{Duration, Instant},
};

const IO: (&str, &str) = ("unavailable", "workspace_unavailable");
const BAD: (&str, &str) = ("refused", "invalid_command");
const LOST: (&str, &str) = ("unknown", "connection_lost");
type Result<T> = super::Result<T>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    session: Option<Session>,
    proof: String,
    op: String,
    arg: String,
    body: String,
}

pub(crate) fn runtime() -> Result<PathBuf> {
    directory(Target::Private)
}
pub(super) fn directory(target: Target) -> Result<PathBuf> {
    // A stale launcher may outlive its login. Never recreate the login directory.
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute() && dir.is_dir())
        .ok_or(("unavailable", "login_runtime_required"))?;
    let path = runtime.join(match target {
        Target::Private => bdesk::package::PRIVATE,
        Target::Personal => bdesk::package::PERSONAL,
    });
    if !path.exists() {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .or_else(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    Ok(())
                } else {
                    Err(e)
                }
            })
            .map_err(|_| IO)?;
    }
    let m = path.symlink_metadata().map_err(|_| IO)?;
    if !m.is_dir() || m.mode() & 0o077 != 0 || m.uid() != getuid().as_raw() {
        return Err(IO);
    }
    Ok(path)
}
pub(crate) fn secure(socket: &UnixStream) -> Result<()> {
    if socket_peercred(socket).map_err(|_| IO)?.uid != getuid() {
        return Err(IO);
    }
    socket
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|_| IO)
}
// A queued caller may have timed out. A write half-close alone still
// permits delivery, so only check for hangup or error before dispatch.
pub(crate) fn caller_present(socket: &UnixStream) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let mut fds = [PollFd::new(socket, PollFlags::empty())];
    matches!(poll(&mut fds, Some(&Timespec::default())), Ok(0))
}
fn read_line(socket: &UnixStream) -> Result<Vec<u8>> {
    let mut line = Vec::new();
    BufReader::new(socket)
        .take(1024 * 1024)
        .read_until(b'\n', &mut line)
        .map_err(|_| LOST)?;
    if line.last() != Some(&b'\n') {
        return Err(LOST);
    }
    Ok(line)
}

mod activation;
pub(crate) use activation::connect;
mod client;
pub(crate) use client::plugin_context;
pub use client::{call, invoke};
#[derive(Default)]
struct Server {
    target: Target,
    seat: Seat,
    desktop: Option<DesktopState>,
}
impl Server {
    #[cfg(test)]
    fn handle(&mut self, r: &mut Request) -> Result<Value> {
        self.handle_live(r, || true)
    }
    fn handle_live(&mut self, r: &mut Request, live: impl Fn() -> bool) -> Result<Value> {
        let who = r.session.as_ref().ok_or(BAD)?;
        let refused = |e| ("refused", e);
        let seat = self.seat.clone();
        let mut state = seat.get()?;
        if let Some(reason) = state.monitor_loss {
            return Err(("unavailable", reason));
        }
        if state.display_lost && state.stopped {
            return Err(refused("private_display_lost"));
        }
        if state.stopped {
            return Err(refused("stopped"));
        }
        if state.flight == Some("viewer-release") {
            return Err(refused("in_flight"));
        }
        if r.op == "checkout" {
            let (status, proof) = self.checkout(who.clone(), state)?;
            r.proof = proof;
            return Ok(status);
        }
        if r.op == "release" {
            drop(state);
            return self.release(who, &r.proof);
        }
        let now = Instant::now();
        state
            .control
            .validate(who, &r.proof, now)
            .map_err(refused)?;
        if r.op == "plugin-context" {
            return match &self.desktop.as_ref().ok_or(IO)?.backend {
                Backend::Private(ws) => Ok(
                    json!({"BDESK_DESKTOP":"agent","DISPLAY":ws.display,"DBUS_SESSION_BUS_ADDRESS":ws.bus,"XAUTHORITY":ws.dir.path().join("Xauthority")}),
                ),
                Backend::Personal { .. } => {
                    let mut context = json!({"BDESK_DESKTOP":"human"});
                    for key in [
                        "DISPLAY",
                        "WAYLAND_DISPLAY",
                        "DBUS_SESSION_BUS_ADDRESS",
                        "XAUTHORITY",
                    ] {
                        if let Ok(value) = env::var(key) {
                            context[key] = json!(value);
                        }
                    }
                    Ok(context)
                }
            };
        }
        let refresh = std::mem::take(&mut state.refresh);
        drop(state);
        let desktop = self.desktop.as_mut().ok_or(IO)?;
        if refresh {
            desktop.handoff_pending = true;
            desktop.browser.suspend();
            desktop.invalidate();
        }
        let mut result =
            desktop.dispatch_live(who, &self.seat, &r.proof, (&r.op, &r.arg, &r.body), live);
        // A stale request can be the first call after takeover. Keep the
        // advisory until we can attach it to a fresh successful response.
        if desktop.handoff_pending
            && let Ok(serde_json::Value::Object(data)) = &mut result
        {
            data.insert(
                "handoff".into(),
                serde_json::json!({
                    "change":"unknown",
                    "next":"Review and reconcile possible human edits. Ask the user if ambiguous."
                }),
            );
            desktop.handoff_pending = false;
        }
        if self.target == Target::Personal
            && matches!(
                result,
                Err((
                    _,
                    "locked" | "lock" | "primary_changed" | "screen" | "layout" | "primary"
                ))
            )
        {
            self.seat.session_changed();
        }
        result
    }
    fn respond(&mut self, mut stream: UnixStream) -> Result<()> {
        secure(&stream)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .map_err(|_| IO)?;
        let mut r: Request = serde_json::from_slice(&read_line(&stream)?).map_err(|_| BAD)?;
        if !caller_present(&stream) {
            return Err(LOST);
        }
        if r.op == "open-web" {
            return self.respond_link(&r, stream);
        }
        let response = crate::reply(self.handle_live(&mut r, || caller_present(&stream)));
        if writeln!(stream, "{response}").is_err() {
            // A validated plan can lose its caller after partial input.
            // A lost busy response must never revoke a different checkout.
            if (response["status"] == "verified"
                || (r.op == "plan" && response["status"] == "interrupted"))
                && let Some(who) = &r.session
            {
                let _ = self.release(who, &r.proof);
            }
            return Err(LOST);
        }
        Ok(())
    }
}

pub fn serve(target: Target) -> Result<Value> {
    let dir = directory(target)?;
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("lock"))
        .map_err(|_| IO)?;
    lock.try_lock()
        .map_err(|_| ("refused", "already_running"))?;
    // The previous controller's expiry threads ended with it. Only reap
    // our own temporary PNG naming pattern inside this locked target directory.
    for entry in fs::read_dir(&dir).map_err(|_| IO)?.flatten() {
        let name = entry.file_name();
        if let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_prefix("bdesk-shot-"))
            .and_then(|s| s.strip_suffix(".png"))
            && id.len() == 6
            && id.bytes().all(|b| b.is_ascii_alphanumeric())
            && entry.file_type().is_ok_and(|t| t.is_file())
            && let Err(e) = fs::remove_file(entry.path())
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(IO);
        }
    }
    let listen = |name: &str| -> Result<UnixListener> {
        let path = dir.join(name);
        if path.exists() {
            fs::remove_file(&path).map_err(|_| IO)?
        }
        UnixListener::bind(path).map_err(|_| IO)
    };
    let listener = listen(&endpoint("control"))?;

    let operator = listen("operator")?;
    let mut state = Server {
        target,
        ..Default::default()
    };
    let seat = state.seat.clone();
    if target == Target::Personal {
        seat.monitor_lock()?;
        seat.monitor_outputs()?;
        seat.monitor_actions()?
    }
    if target == Target::Private {
        super::view::start(listen(&endpoint("view"))?, seat.clone());
        if std::env::var("BDESK_SERVICE").as_deref() == Ok("private") {
            crate::viewer::automatic();
        }
    }
    std::thread::spawn(move || {
        for mut connection in operator.incoming().flatten() {
            let _ = operator_request(&mut connection, &seat);
        }
    });
    for connection in listener.incoming() {
        let _ = state.respond(connection.map_err(|_| IO)?);
    }
    Err(IO)
}

pub(super) fn operator_request(stream: &mut UnixStream, seat: &Seat) -> Result<()> {
    secure(stream)?;
    stream
        .set_read_timeout(Some(Duration::from_millis(150)))
        .map_err(|_| IO)?;
    let r: Request = serde_json::from_slice(&read_line(stream)?).map_err(|_| BAD)?;
    // Status and emergency stop must remain usable even during rollback.
    let result = match r.op.as_str() {
        "status" | "stop" => seat.operator(&r.op),
        op if op == endpoint("play") => seat.operator("play"),
        op if op == endpoint("handback") => seat.operator("handback"),
        _ => Err(MISMATCH),
    };
    let response = crate::reply(result.map(|mut data| {
        data["service_revision"] = json!(REVISION);
        data
    }));
    writeln!(stream, "{response}").map_err(|_| LOST)
}
