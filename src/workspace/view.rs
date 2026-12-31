//! Only the authenticated connection to our own X server can receive input.
//! The viewer owns a single connection. A stalled or dead viewer loses control.
use super::{Result, XERR, seat::Seat, service};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    sync::Arc,
    thread,
    time::Duration,
};
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{ConnectionExt, ImageFormat},
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};

#[derive(Serialize, Deserialize)]
pub enum Request {
    Status,
    Frame,
    Take,
    Claim,
    Return,
    IdleReturn,
    Back,
    Stop,
    PasteTarget,
    Input(Vec<Input>),
}
#[derive(Serialize, Deserialize)]
pub enum Input {
    Copy(u8),
    Paste(u8, u32, String),
    Move(i16, i16),
    Key(u8, bool),
    Button(u8, bool),
}
const IO: (&str, &str) = ("unknown", "viewer_disconnected");
const BAD: (&str, &str) = ("refused", "invalid_viewer_input");
const OWNER: (&str, &str) = ("refused", "not_controlling_viewer");
pub const BYTES: usize = 1920 * 1080 * 4;

#[derive(Default)]
pub(super) struct Human {
    owner: Option<u64>,
    previous: Option<(bdesk::checkout::Session, std::time::Instant)>,
    display: Option<Arc<RustConnection>>,
    held: Vec<(u8, u8)>,
}
mod input;
pub(crate) mod paste;
struct Viewer {
    seat: Seat,
    id: u64,
    // Only the display this viewer last saw can receive a takeover. A weak
    // reference distinguishes replacements even when X reuses a display number.
    seen: std::sync::Mutex<std::sync::Weak<RustConnection>>,
}
impl Drop for Viewer {
    fn drop(&mut self) {
        if let Ok(mut s) = self.seat.get()
            && s.human.owner == Some(self.id)
        {
            self.seat.revoke(&mut s);
        }
    }
}
impl Viewer {
    fn status(&self, s: &mut super::seat::State) -> Value {
        let mut status = s.status();
        status["mine"] = (s.human.owner == Some(self.id)).into();
        status["returnable"] = (s.human.owner == Some(self.id)
            && s.human
                .previous
                .as_ref()
                .is_some_and(|(_, expires)| *expires > std::time::Instant::now())
            && !s.stopped
            && !s.registry_lost
            && !s.manager_lost
            && !s.display_lost)
            .into();
        status["held"] = s.human.held.len().into();
        status
    }
    fn request(&self, peer: &UnixStream, request: Request) -> Result<(Value, Vec<u8>)> {
        if matches!(request, Request::PasteTarget) {
            return self.paste_target().map(|v| (v, vec![]));
        }
        if matches!(request, Request::Stop) {
            return Ok((self.seat.operator("stop")?, vec![]));
        }
        let mut s = self.seat.get()?;
        match request {
            Request::Status => return Ok((self.status(&mut s), vec![])),
            // The launcher may precede the first checkout. A cold service
            // still has a real owner and usable operator controls.
            Request::Frame if s.display.is_none() => return Ok((self.status(&mut s), vec![])),
            Request::Frame => {
                let x = s.display.clone().ok_or(XERR)?;
                let pointer = s.pointer;
                let flight = s.flight;
                let activity = s.activity;
                drop(s);
                let root = &x.setup().roots[0];
                let frame = x
                    .get_image(ImageFormat::Z_PIXMAP, root.root, 0, 0, 1920, 1080, u32::MAX)
                    .map_err(|_| XERR)?
                    .reply()
                    .map_err(|_| XERR)?;
                if frame.data.len() != BYTES {
                    return Err(XERR);
                }
                let pos = pointer.and_then(|p| p.confirmed(&x));
                // Capture can block across Stop or a workspace replacement.
                // Finish all X requests before reacquiring the control lock.
                let mut current = self.seat.get()?;
                let mut status = self.status(&mut current);
                // A frame started during an action cannot arm takeover input,
                // even if that action finished while capture was blocked.
                if status["mine"] == true && current.flight.is_none() {
                    status["in_flight"] = flight.into();
                }
                if !current
                    .display
                    .as_ref()
                    .is_some_and(|now| Arc::ptr_eq(now, &x))
                {
                    return Ok((status, vec![]));
                }
                // Retire a mismatched cue permanently. A new point at the
                // same pixel can finish while this frame is in transit.
                if current.pointer == pointer
                    && current.activity == activity
                    && status["activity"] == "point"
                    && status["control"]["owner"] == "agent"
                {
                    if let Some(pos) = pos {
                        status["pointer"] = pos;
                    } else {
                        current.pointer = None;
                    }
                }
                status["bytes"] = BYTES.into();
                *self.seen.lock().map_err(|_| IO)? = Arc::downgrade(&x);
                return Ok((status, frame.data));
            }
            Request::Claim | Request::Take => {
                if s.stopped && matches!(request, Request::Claim) {
                    return Err(OWNER);
                }
                if s.manager_lost {
                    return Err(("refused", "private_manager_lost"));
                }
                if s.human.owner.is_some() {
                    return Err(OWNER);
                }
                let x = s.display.clone().ok_or(XERR)?;
                if matches!(
                    s.flight,
                    Some("viewer-input" | "viewer-release" | "viewer-release-unknown")
                ) {
                    return Err(("refused", "in_flight"));
                }
                if !self
                    .seen
                    .lock()
                    .map_err(|_| IO)?
                    .ptr_eq(&Arc::downgrade(&x))
                {
                    return Err(("refused", "viewer_frame_required"));
                }
                s.human.previous = match &s.control {
                    bdesk::checkout::Control::Agent { who, expires, .. }
                        if matches!(request, Request::Claim) =>
                    {
                        Some((who.clone(), *expires))
                    }
                    _ => None,
                };
                s.control.takeover();
                s.link_start = super::seat::link_time();
                s.stopped = false;
                s.human.owner = Some(self.id);
                s.human.display = Some(x);
            }
            Request::Return | Request::IdleReturn => {
                if matches!(request, Request::IdleReturn) {
                    let display = s.display.clone().ok_or(XERR)?;
                    drop(s);
                    let eligible = input::ordinary_window(&display);
                    let mut current = self.seat.get()?;
                    if !eligible
                        || current.human.owner != Some(self.id)
                        || current.flight.is_some()
                        || !current.human.held.is_empty()
                        || current
                            .human
                            .previous
                            .as_ref()
                            .is_none_or(|(_, expires)| *expires <= std::time::Instant::now())
                        || !current
                            .display
                            .as_ref()
                            .is_some_and(|x| Arc::ptr_eq(x, &display))
                    {
                        return Ok((self.status(&mut current), vec![]));
                    }
                } else {
                    drop(s);
                }
                self.return_control()?;
                let mut s = self.seat.get()?;
                return Ok((self.status(&mut s), vec![]));
            }
            Request::Back => {
                if !s.stopped && s.human.owner != Some(self.id) {
                    return Err(OWNER);
                }
                self.seat.handback(&mut s)?;
            }
            Request::Input(events) => {
                drop(s);
                return self.input(peer, events).map(|v| (v, vec![]));
            }
            Request::Stop | Request::PasteTarget => unreachable!(),
        }
        Ok((self.status(&mut s), vec![]))
    }
    fn serve(&self, stream: UnixStream) -> Result<()> {
        service::secure(&stream)?;
        let mut reader = BufReader::new(stream);
        loop {
            let line = read_line(&mut reader)?;
            let command = serde_json::from_slice(&line).map_err(|_| BAD)?;
            let (result, pixels) = match self.request(reader.get_ref(), command) {
                Ok((data, frame)) => (Ok(data), frame),
                Err(e) => (Err(e), vec![]),
            };
            writeln!(reader.get_mut(), "{}", crate::reply(result)).map_err(|_| IO)?;
            reader.get_mut().write_all(&pixels).map_err(|_| IO)?;
        }
    }
}
fn read_line(reader: &mut BufReader<UnixStream>) -> Result<Vec<u8>> {
    reader
        .get_mut()
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|_| IO)?;
    let mut line = vec![];
    reader
        .take(paste::WIRE_LIMIT)
        .read_until(b'\n', &mut line)
        .map_err(|_| IO)?;
    if line.last() != Some(&b'\n') {
        return Err(IO);
    }
    Ok(line)
}
pub(super) fn start(listener: UnixListener, seat: Seat) {
    thread::spawn(move || {
        for (id, stream) in (1..).zip(listener.incoming().flatten()) {
            if Arc::strong_count(&seat.0) > 10 {
                continue;
            }
            let viewer = Viewer {
                seat: seat.clone(),
                id,
                seen: Default::default(),
            };
            thread::spawn(move || {
                let _ = viewer.serve(stream);
            });
        }
    });
}

#[cfg(test)]
mod freeze;

#[cfg(test)]
mod control_test;
#[cfg(test)]
pub(super) use control_test::fixture_frame;
