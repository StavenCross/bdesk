//! Keyboard input on the private display. Resolve all keys before the first press.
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
        self.bound_shortcut(who, seat, proof, (id, "shortcut", keys), None, &|| true)
    }
    pub(in crate::workspace::agent) fn bound_shortcut(
        &self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        (id, op, keys): (&str, &str, &str),
        expected: Option<(u32, u32)>,
        live: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let Backend::Private(ws) = &self.backend else {
            return Err(("refused", "private_only"));
        };
        let pid = self.app_pid(who, id)?;
        let chords = batch(op, keys)?;
        let mut codes =
            bdesk::directed::keycodes(&ws.x, &chords.concat()).map_err(|e| ("refused", e))?;
        let window = Surface::current(ws, pid).ok_or(("refused", "application_not_focused"))?;
        if expected.is_some_and(|v| v != window.identity()) {
            return Err(("refused", "window_changed"));
        }
        if id == "editor" {
            window.editor(self, who, pid)?;
        }
        let _flight = seat.begin(who, proof, "shortcut")?;
        let valid = || {
            live()
                && Surface::current(ws, pid) == Some(window)
                && seat
                    .get()
                    .is_ok_and(|mut s| s.control.validate(who, proof, Instant::now()).is_ok())
        };
        if op == "paste" {
            use crate::workspace::view::paste;
            let focus = paste::target(&ws.x).ok_or(STALE)?;
            if !paste::prepare(
                &ws.x,
                focus,
                keys.to_owned(),
                ws.open_display.clone(),
                valid,
            )? {
                return Err(("unknown", "clipboard_unavailable"));
            }
        }
        let send = |kind, code| {
            ws.x.xtest_fake_input(kind, code, 0, 0, 0, 0, 0)
                .map_err(|_| LOST)?
                .check()
                .map_err(|_| LOST)
        };
        let mut codes = codes.as_mut_slice();
        for (i, chord) in chords.iter().enumerate() {
            let (chunk, rest) = codes.split_at_mut(chord.len());
            codes = rest;
            let mut held = 0;
            let mut result = Ok(());
            for &code in chunk.iter() {
                if !valid() {
                    result = Err(if op != "paste" && i == 0 && held == 0 {
                        STALE
                    } else {
                        LOST
                    });
                    break;
                }
                held += 1;
                result = send(2, code);
                if result.is_err() {
                    break;
                }
            }
            // Always release even when focus changed or a press was uncertain.
            for &code in chunk[..held].iter().rev() {
                result = result.and(send(3, code));
            }
            result?;
        }
        // A successful text batch can extend an observed focus. Arbitrary
        // shortcuts may change focus, so do not renew it on those.
        if matches!(op, "keys" | "paste")
            && let Ok(mut state) = seat.get()
            && let Some(cue) = state.pointer.as_mut()
        {
            cue.renew_focus(pid);
        }
        Ok(json!({"dispatched":true,"observation_required":true}))
    }
}

#[test]
fn bulk_input_prevalidates_before_dispatch() {
    assert_eq!(
        batch("keys", "aB! ").unwrap(),
        vec![vec![97], vec![0xffe1, 98], vec![0xffe1, 49], vec![32]]
    );
    for text in ["a\n", "a\r", "\t", "☀", "", &"a".repeat(1025)] {
        assert!(batch("keys", text).is_err());
    }
    assert_eq!(
        batch("paste", "☀\nabc").unwrap(),
        vec![symbols("ctrl+v").unwrap()]
    );
    assert!(batch("paste", "a\0").is_err());
}

pub(in crate::workspace::agent) fn batch(op: &str, text: &str) -> Result<Vec<Vec<u32>>> {
    match op {
        "shortcut" => Ok(vec![symbols(text)?]),
        "paste" if !text.is_empty() && text.len() <= 65536 && !text.contains('\0') => {
            Ok(vec![symbols("ctrl+v")?])
        }
        "keys"
            if (1..=1024).contains(&text.len())
                && text.bytes().all(|c| (32..=126).contains(&c)) =>
        {
            let shifted = b"~!@#$%^&*()_+{}|:\"<>?";
            let base = b"`1234567890-=[]\\;',./";
            Ok(text
                .bytes()
                .map(|c| {
                    if let Some(i) = shifted.iter().position(|&v| v == c) {
                        vec![0xffe1, base[i].into()]
                    } else if c.is_ascii_uppercase() {
                        vec![0xffe1, c.to_ascii_lowercase().into()]
                    } else {
                        vec![c.into()]
                    }
                })
                .collect())
        }
        "keys" => Err(("refused", "printable_us_ascii_1_to_1024_or_use_paste")),
        _ => Err(("refused", "invalid_paste_text")),
    }
}
