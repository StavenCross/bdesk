//! Explicit XWayland child only. A semantic observation must still match
//! before dispatch. All coordinates are relative to the focused editor.
use super::*;
use crate::workspace::seat::Seat;
use bdesk::directed::Window;
const CHANGED: (&str, &str) = ("refused", "foreground_changed");
const UNKNOWN: (&str, &str) = ("unknown", "foreground_unverified");
const BAD: (&str, &str) = ("refused", "outside_editor");

#[derive(PartialEq)]
pub(super) struct Target {
    window: Window,
    frame: (i32, i32, i32, i32),
    pub caret: Option<i32>,
    pub selection: Option<(i32, i32)>,
}
fn selection(editor: &Editor) -> Result<Option<(i32, i32)>> {
    match editor.selection() {
        Ok(range) => Ok(Some(range)),
        Err("selection_empty") => Ok(None),
        Err(_) => Err(CHANGED),
    }
}
impl Target {
    pub fn read(draft: &Draft, editor: &Editor) -> Result<Self> {
        let (x, _) = x11rb::connect(None).map_err(|_| CHANGED)?;
        Ok(Self {
            window: Window::focused(&x, draft.pid).map_err(|_| CHANGED)?,
            frame: editor.frame_bounds().map_err(|_| CHANGED)?,
            caret: editor.caret().ok(),
            selection: selection(editor)?,
        })
    }
}
fn pixel(bounds: (i32, i32, i32, i32), input: &str) -> Result<(i32, i32)> {
    let (x, y) = input.split_once(',').ok_or(BAD)?;
    let coord = |start: i32, span: i32, offset: &str| {
        offset
            .parse::<i32>()
            .ok()
            .filter(|v| (0..span).contains(v))
            .and_then(|v| v.checked_add(start))
            .ok_or(BAD)
    };
    Ok((coord(bounds.0, bounds.2, x)?, coord(bounds.1, bounds.3, y)?))
}
impl DesktopState {
    pub(super) fn direct(
        &mut self,
        client: &Session,
        seat: &Seat,
        proof: &str,
        op: &str,
        arg: &str,
        body: &str,
    ) -> Result<Value> {
        let obs = self
            .observation
            .take()
            .ok_or(("refused", "observe_again"))?;
        if obs.reference != arg {
            return Err(("refused", "stale_observation"));
        }
        let target = obs
            .foreground
            .ok_or(("refused", "requires_xwayland_editor"))?;
        let bounds = obs.bounds.ok_or(BAD)?;
        let (draft, editor) = self.draft(client)?;
        if !draft.directed || editor.identity() != obs.node {
            return Err(CHANGED);
        }
        let pid = draft.pid;
        let mut letter = None;
        let mut points = None;
        let mut hover = None;
        let action = match op {
            "hover" if !body.is_empty() => {
                let controls = self.desktop.controls(pid).map_err(|e| ("refused", e))?;
                let mut matches = controls
                    .into_iter()
                    .filter(|c| c.role == "button" && c.name == body);
                let control = matches.next().ok_or(("refused", "button_missing"))?;
                if matches.next().is_some() {
                    return Err(("refused", "ambiguous_button"));
                }
                let rect = self
                    .desktop
                    .control_bounds(pid, &control)
                    .map_err(|e| ("refused", e))?;
                let center = (
                    rect.0.checked_add(rect.2 / 2).ok_or(CHANGED)?,
                    rect.1.checked_add(rect.3 / 2).ok_or(CHANGED)?,
                );
                points = Some((center, None));
                hover = Some((control, rect));
                "hover"
            }
            "key" if body.len() == 1 && body.as_bytes()[0].is_ascii_lowercase() => {
                Draft::check_insertion(&obs.previous, body)?;
                letter = Some(body.as_bytes()[0]);
                "key"
            }
            "click" => {
                points = Some((pixel(bounds, body)?, None));
                "click"
            }
            "drag" => {
                let (start, end) = body.split_once(':').ok_or(BAD)?;
                points = Some((pixel(bounds, start)?, Some(pixel(bounds, end)?)));
                "drag"
            }
            _ => return Err(("refused", "invalid_gesture")),
        };
        let (x, _) = x11rb::connect(None).map_err(|_| CHANGED)?;
        let _flight = seat.begin(client, proof, action)?;
        self.backend.require_visible_primary()?;
        let authorize = || seat.directed_ready(client, proof);
        wait(
            || match authorize() {
                Err("indicator_unavailable") => None,
                result => Some(result),
            },
            "indicator_unavailable",
        )?
        .map_err(|e| ("refused", e))?;
        let monitor = self.backend.require_visible_primary()?;
        self.backend.confirm(draft)?;
        draft.window(&self.bus)?;
        if editor.bounds() != Ok(bounds)
            || editor.frame_bounds() != Ok(target.frame)
            || editor.text() != Ok(obs.previous.clone())
            || selection(&editor)? != target.selection
        {
            return Err(CHANGED);
        }
        if letter.is_some() && editor.caret().ok() != target.caret {
            return Err(CHANGED);
        }
        let sent = if let Some(key) = letter {
            target.window.key(&x, key, authorize)
        } else if let Some((start, end)) = points {
            let convert = |point| {
                target
                    .window
                    .qt_point(target.frame, point)
                    .map_err(|_| CHANGED)
            };
            if let Some((control, rect)) = &hover {
                if self.desktop.control_bounds(pid, control) != Ok(*rect) {
                    return Err(CHANGED);
                }
                target.window.hover(&x, convert(start)?, authorize)
            } else {
                target.window.gesture(
                    &x,
                    convert(start)?,
                    end.map(convert).transpose()?,
                    authorize,
                )
            }
        } else {
            return Err(CHANGED);
        };
        sent.map_err(|e| {
            if e == "event_unverified" {
                UNKNOWN
            } else {
                ("refused", e)
            }
        })?;
        wait(
            || {
                let text = editor.text().ok()?;
                let range = selection(&editor).ok()?;
                match action {
                    "hover" => (range == target.selection && text == obs.previous).then_some(()),
                    "key" => (range.is_none()
                        && (target.selection.is_some() || text != obs.previous))
                        .then_some(()),
                    "click" => (range.is_none() && text == obs.previous).then_some(()),
                    _ => (range.is_some_and(|(a, b)| a < b) && text == obs.previous).then_some(()),
                }
            },
            "effect",
        )
        .map_err(|_| UNKNOWN)?;
        if let Some((control, rect)) = &hover
            && self.desktop.control_bounds(pid, control) != Ok(*rect)
        {
            return Err(UNKNOWN);
        }
        let reply = self.observe(client).map_err(|_| UNKNOWN)?;
        if let Some((start, end)) = points
            && let Some(obs) = &self.observation
            && obs.bounds == Some(bounds)
            && obs
                .foreground
                .as_ref()
                .is_some_and(|t| t.window == target.window && t.frame == target.frame)
            && let Some(tip) = bdesk::indicator::Endpoint::new(monitor, end.unwrap_or(start))
        {
            seat.confirm_gesture(x, pid, target.window, tip);
        }
        Ok(reply)
    }
}
