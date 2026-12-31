//! One chord on the private display. Resolve all keys before the first press.
use super::*;
use x11rb::protocol::xtest::ConnectionExt;

const BAD: (&str, &str) = ("refused", "invalid_shortcut");
const LOST: (&str, &str) = ("unknown", "shortcut_unverified");

// X11 keysyms, independent of the keycodes assigned by this server.
pub(in crate::workspace::agent) fn symbols(keys: &str) -> Result<Vec<u32>> {
    if keys.len() > 48 {
        return Err(BAD);
    }
    let keys = keys.to_ascii_lowercase();
    let mut fields = keys.split('+');
    let key = fields.next_back().ok_or(BAD)?;
    let mut chord = Vec::new();
    for field in fields {
        let modifier = match field {
            "ctrl" => 0xffe3,
            "shift" => 0xffe1,
            "alt" => 0xffe9,
            "super" => 0xffeb,
            _ => return Err(BAD),
        };
        if chord.contains(&modifier) {
            return Err(BAD);
        }
        chord.push(modifier);
    }
    chord.push(match key {
        "backspace" => 0xff08,
        "tab" => 0xff09,
        "enter" => 0xff0d,
        "escape" => 0xff1b,
        "space" => 0x20,
        "home" => 0xff50,
        "left" => 0xff51,
        "up" => 0xff52,
        "right" => 0xff53,
        "down" => 0xff54,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "end" => 0xff57,
        "insert" => 0xff63,
        "menu" => 0xff67,
        "delete" => 0xffff,
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_graphic() => key.as_bytes()[0].into(),
        _ => match key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
            Some(n @ 1..=12) => 0xffbd + n,
            _ => return Err(BAD),
        },
    });
    Ok(chord)
}

impl DesktopState {
    pub(super) fn shortcut(
        &self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        id: &str,
        keys: &str,
    ) -> Result<Value> {
        self.bound_shortcut(who, seat, proof, (id, keys), None, &|| true)
    }
    pub(in crate::workspace::agent) fn bound_shortcut(
        &self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        (id, keys): (&str, &str),
        expected: Option<(u32, u32)>,
        live: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let Backend::Private(ws) = &self.backend else {
            return Err(("refused", "private_only"));
        };
        let pid = self.app_pid(who, id)?;
        let codes =
            bdesk::directed::keycodes(&ws.x, &symbols(keys)?).map_err(|e| ("refused", e))?;
        let window = Surface::current(ws, pid).ok_or(("refused", "application_not_focused"))?;
        if expected.is_some_and(|v| v != window.identity()) {
            return Err(("refused", "window_changed"));
        }
        if id == "editor" {
            window.editor(self, who, pid)?;
        }
        let _flight = seat.begin(who, proof, "shortcut")?;
        let send = |kind, code| {
            ws.x.xtest_fake_input(kind, code, 0, 0, 0, 0, 0)
                .map_err(|_| LOST)?
                .check()
                .map_err(|_| LOST)
        };
        let mut held = 0;
        let mut result = Ok(());
        for &code in &codes {
            if !live()
                || Surface::current(ws, pid) != Some(window)
                || !seat
                    .get()
                    .is_ok_and(|mut s| s.control.validate(who, proof, Instant::now()).is_ok())
            {
                result = Err(if held == 0 { STALE } else { LOST });
                break;
            }
            held += 1;
            result = send(2, code);
            if result.is_err() {
                break;
            }
        }
        // Always release even when focus changed or a press was uncertain.
        for &code in codes[..held].iter().rev() {
            result = result.and(send(3, code));
        }
        result?;
        Ok(json!({"dispatched":true,"observation_required":true}))
    }
}
