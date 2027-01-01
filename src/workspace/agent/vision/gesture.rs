//! Image points and native coordinates share one foreground operation.
use super::*;
const UNKNOWN: (&str, &str) = ("unknown", "input_unverified");
type Point = [u32; 2];
#[derive(Debug, PartialEq)]
enum Action {
    Motion,
    Click(i32, u8),
    Drag(Point),
    Scroll(i32),
}
#[test]
fn drag_must_stay_inside_image() {
    let g = Geometry::new([10, 30, 2000, 1000], false).unwrap();
    assert_eq!(gesture(g, "drag:0,0:1280,2"), Err(BAD));
    assert_eq!(
        gesture(g, "drag:0,0:640,320"),
        Ok(([10, 30], Action::Drag([1010, 530])))
    );
    assert_eq!(gesture(g, "click:-1,0"), Err(BAD));
}

fn gesture(g: Geometry, command: &str) -> Result<(Point, Action)> {
    let (key, coords) = command.split_once(':').ok_or(BAD)?;
    let (xy, op) = match key {
        "hover" => (coords, Action::Motion),
        "click" => (coords, Action::Click(1, 1)),
        "double-click" => (coords, Action::Click(1, 2)),
        "right-click" => (coords, Action::Click(3, 1)),
        "scroll-up" => (coords, Action::Scroll(-1)),
        "scroll-down" => (coords, Action::Scroll(1)),
        "drag" => {
            let (start, end) = coords.split_once(':').ok_or(BAD)?;
            (start, Action::Drag(g.map(end).ok_or(BAD)?))
        }
        _ => return Err(BAD),
    };
    Ok((g.map(xy).ok_or(BAD)?, op))
}
enum Device<'a> {
    Private(&'a x11rb::rust_connection::RustConnection),
    Personal(&'a bdesk::portal::Remote),
}
impl Device<'_> {
    fn send(&self, kind: u8, button: i32, [x, y]: Point) -> Result<()> {
        use x11rb::{connection::Connection, protocol::xtest::ConnectionExt};
        match self {
            Self::Private(display) => display
                .xtest_fake_input(
                    kind,
                    button as u8,
                    0,
                    display.setup().roots[0].root,
                    x as i16,
                    y as i16,
                    0,
                )
                .map_err(|_| UNKNOWN)?
                .check()
                .map_err(|_| UNKNOWN),
            Self::Personal(input) => match kind {
                6 => input.motion([x, y]),
                _ => input.button(if button == 1 { 272 } else { 273 }, kind == 4),
            }
            .map_err(|_| UNKNOWN),
        }
    }
    fn act(&self, p: Point, action: Action, validate: impl Fn() -> Result<()>) -> Result<()> {
        validate()?;
        self.send(6, 0, p)?;
        let (button, count, end) = match action {
            Action::Motion => return Ok(()),
            Action::Scroll(step) => match self {
                Self::Personal(input) => {
                    validate().map_err(|_| UNKNOWN)?;
                    return input.scroll(step).map_err(|_| UNKNOWN);
                }
                Self::Private(_) => (if step < 0 { 4 } else { 5 }, 1, None),
            },
            Action::Click(b, n) => (b, n, None),
            Action::Drag(to) => (1, 1, Some(to)),
        };
        for _ in 0..count {
            validate().map_err(|_| UNKNOWN)?;
            let result = self.send(4, button, p).and_then(|_| {
                if let Some(to) = end {
                    validate().map_err(|_| UNKNOWN)?;
                    self.send(6, 0, to)?;
                }
                Ok(())
            });
            // Always attempt release after a dispatched press, including on Stop.
            result.and(self.send(5, button, end.unwrap_or(p)))?;
        }
        Ok(())
    }
}

impl DesktopState {
    pub(in crate::workspace::agent) fn foreground_input(
        &self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        reference: &str,
        (op, command): (&str, &str),
        live: impl Fn() -> bool,
    ) -> Result<Value> {
        self.checked_input(who, seat, proof, reference, (op, command), || {
            ensure_live(&live)
        })
    }

    pub(in crate::workspace::agent) fn checked_input(
        &self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        reference: &str,
        (op, command): (&str, &str),
        check: impl Fn() -> std::result::Result<(), &'static str>,
    ) -> Result<Value> {
        let auth = || {
            check()?;
            seat.get()
                .map_err(|e| e.1)?
                .control
                .validate(who, proof, Instant::now())
        };
        let validate = || auth().map_err(|e| ("refused", e));
        let keys = if op == "pointer" {
            command.strip_prefix("shortcut:").map(|v| ("shortcut", v))
        } else {
            Some((op, command))
        };
        let mut action = None;
        let mut symbols = vec![];
        if let Some((mode, keys)) = keys {
            let Backend::Personal { seat: display, .. } = &self.backend else {
                return Err(BAD);
            };
            if reference == "desktop" {
                return Err(("refused", "window_required"));
            }
            display
                .active(&self.desktop, reference)
                .map_err(|e| ("refused", e))?;
            symbols = apps::shortcut::batch(mode, keys)?;
        } else {
            let geometry = if reference == "desktop" {
                self.image_geometry(who, "desktop:full")?.0
            } else {
                let image = self
                    .image
                    .as_ref()
                    .filter(|i| i.reference == reference)
                    .ok_or(STALE)?;
                if self.image_geometry(who, &image.scope)?.0.rect != image.geometry.rect {
                    return Err(STALE);
                }
                image.geometry
            };
            action = Some(gesture(geometry, command)?);
        }
        // The active monitor must still be the chosen target after a prompt.
        let _flight = seat.begin(
            who,
            proof,
            if keys.is_some() { "shortcut" } else { "point" },
        )?;
        match &self.backend {
            Backend::Private(ws) => {
                let (p, act) = action.ok_or(BAD)?;
                let end = match act {
                    Action::Drag(to) => to,
                    _ => p,
                };
                Device::Private(&ws.x).act(p, act, validate)?;
                seat.desktop_point(end);
            }
            Backend::Personal { seat: display, .. } => {
                let monitor = display.monitor().map_err(|e| ("refused", e))?;
                let extent = display.extent().map_err(|e| ("refused", e))?;
                let remote = seat.remote(who, proof, || {
                    bdesk::portal::Remote::connect(monitor, extent, || {}, &auth)
                })?;
                display.monitor().map_err(|e| ("refused", e))?;
                if keys.is_none() && reference != "desktop" {
                    let image = self.image.as_ref().ok_or(STALE)?;
                    if self.image_geometry(who, &image.scope)?.0.rect != image.geometry.rect {
                        return Err(STALE);
                    }
                }
                // Pointer location alone cannot establish where the keyboard is focused.
                let primary = || {
                    validate()?;
                    display.primary_active().map_err(|e| ("refused", e))
                };
                let result =
                    if let Some((p, act)) = action {
                        Device::Personal(&remote).act(p, act, primary)
                    } else {
                        let active = display.active(&self.desktop, reference);
                        let marker = active.as_ref().ok().and_then(Option::as_ref).and_then(
                            |(pid, control)| {
                                let bounds = self.desktop.control_bounds(*pid, control).ok()?;
                                display.focus_marker(reference, true, bounds)
                            },
                        );
                        if let Ok(mut state) = seat.get() {
                            if let Some((output, bounds)) = marker {
                                state.note_focus(output, bounds)
                            } else {
                                state.clear_gesture()
                            }
                        }
                        active.map_err(|e| ("refused", e))?;
                        (|| {
                            if op == "paste" {
                                primary()?;
                                let mut cmd = std::process::Command::new("/usr/bin/wl-copy");
                                cmd.args(["--type", "text/plain;charset=utf-8"]);
                                clipboard::publish(&mut cmd, command, || auth().is_ok())?;
                            }
                            send_batch(
                                &symbols,
                                op == "paste",
                                || {
                                    primary()?;
                                    if op != "pointer" {
                                        display
                                            .recheck_keyboard(&self.desktop, reference)
                                            .map_err(|e| ("refused", e))?;
                                    }
                                    validate()
                                },
                                |key, down| remote.key(key, down).map_err(|_| UNKNOWN),
                            )
                        })()
                    };
                // Close the grant outside the mutex before relinquishing the flight.
                let retired = retire_on_failure(&mut seat.get()?.remote, &result);
                drop(retired);
                drop(remote);
                result?;
            }
        }
        Ok(json!({"dispatched":true,"foreground":true,"observation_required":true}))
    }
}

fn ensure_live(live: impl Fn() -> bool) -> std::result::Result<(), &'static str> {
    live().then_some(()).ok_or("caller_gone")
}

fn retire_on_failure<T>(cached: &mut Option<T>, result: &Result<()>) -> Option<T> {
    if result.is_err() { cached.take() } else { None }
}

fn chord(
    symbols: &[u32],
    validate: impl Fn() -> Result<()>,
    mut send: impl FnMut(i32, bool) -> Result<()>,
) -> Result<()> {
    let mut held = 0;
    let mut result = Ok(());
    for symbol in symbols {
        if let Err(error) = validate() {
            result = Err(if held == 0 { error } else { UNKNOWN });
            break;
        }
        held += 1;
        result = send(*symbol as i32, true);
        if result.is_err() {
            break;
        }
    }
    for symbol in symbols[..held].iter().rev() {
        result = result.and(send(*symbol as i32, false));
    }
    result
}

#[cfg(test)]
mod tests;

mod clipboard;
fn send_batch(
    symbols: &[Vec<u32>],
    published: bool,
    validate: impl Fn() -> Result<()>,
    mut send: impl FnMut(i32, bool) -> Result<()>,
) -> Result<()> {
    for (i, keys) in symbols.iter().enumerate() {
        chord(keys, &validate, &mut send)
            .map_err(|e| if i == 0 && !published { e } else { UNKNOWN })?;
    }
    Ok(())
}
