//! Cross displays only during a viewer copy or paste gesture.
mod export;
use super::*;
pub(super) use export::copy;
pub(crate) use export::publish;
use std::time::Instant;
use x11rb::{
    protocol::{Event, xproto::*},
    wrapper::ConnectionExt as _,
};
const LIMIT: usize = 128 * 1024;
pub(crate) const WIRE_LIMIT: u64 = (LIMIT * 6 + 8192) as u64;
fn valid(text: &str) -> bool {
    !text.is_empty() && text.len() <= LIMIT && !text.contains('\0')
}
struct Selection<'a> {
    x: &'a RustConnection,
    win: u32,
    clip: u32,
    utf: u32,
    targets: u32,
}
impl Drop for Selection<'_> {
    fn drop(&mut self) {
        let _ = self.x.destroy_window(self.win);
        let _ = self.x.flush();
    }
}
impl<'a> Selection<'a> {
    fn new(x: &'a RustConnection) -> Option<Self> {
        let atom = |s: &[u8]| Some(x.intern_atom(false, s).ok()?.reply().ok()?.atom);
        let s = Self {
            x,
            win: x.generate_id().ok()?,
            clip: atom(b"CLIPBOARD")?,
            utf: atom(b"UTF8_STRING")?,
            targets: atom(b"TARGETS")?,
        };
        x.create_window(
            0,
            s.win,
            x.setup().roots[0].root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new(),
        )
        .ok()?
        .check()
        .ok()?;
        Some(s)
    }
    fn focused(&self) -> Option<u32> {
        Some(self.x.get_input_focus().ok()?.reply().ok()?.focus)
    }
    fn owner(&self) -> Option<u32> {
        Some(
            self.x
                .get_selection_owner(self.clip)
                .ok()?
                .reply()
                .ok()?
                .owner,
        )
    }
    fn event(&self, start: Instant) -> Option<Event> {
        self.x.flush().ok()?;
        while start.elapsed() < Duration::from_millis(280) {
            if let Some(e) = self.x.poll_for_event().ok()? {
                return Some(e);
            }
            thread::sleep(Duration::from_millis(3));
        }
        None
    }
}
pub(crate) fn read(viewer: u32) -> Option<String> {
    // A temporary connection keeps selection events separate from input.
    let (x, _) = x11rb::connect(None).ok()?;
    let s = Selection::new(&x)?;
    if s.focused()? != viewer {
        return None;
    }
    receive(&s, viewer, Instant::now())
}
fn receive(s: &Selection<'_>, viewer: u32, start: Instant) -> Option<String> {
    let x = s.x;
    let owner = s.owner()?;
    if owner == 0 {
        return None;
    }
    x.convert_selection(s.win, s.clip, s.utf, s.utf, 0u32)
        .ok()?;
    loop {
        if let Event::SelectionNotify(e) = s.event(start)?
            && e.requestor == s.win
            && e.selection == s.clip
        {
            if e.property != s.utf || s.focused()? != viewer || owner != s.owner()? {
                return None;
            }
            let reply = x
                .get_property(true, s.win, s.utf, s.utf, 0, (LIMIT / 4) as u32)
                .ok()?
                .reply()
                .ok()?;
            if reply.bytes_after != 0 || reply.format != 8 {
                return None;
            }
            let text = String::from_utf8(reply.value).ok()?;
            return valid(&text).then_some(text);
        }
    }
}

pub(crate) fn target(x: &RustConnection) -> Option<u32> {
    let focus = x.get_input_focus().ok()?.reply().ok()?.focus;
    (focus >= 2).then_some(focus)
}
pub(super) fn paste(
    h: &mut Human,
    key: u8,
    expected: u32,
    text: String,
    open: crate::workspace::DisplayOpener,
    mut allowed: impl FnMut() -> bool,
) -> Result<bool> {
    if !h.held.iter().any(|item| matches!(item, (2, 37 | 105))) || !allowed() {
        return Ok(false);
    }
    let x = h.display.clone().ok_or(XERR)?;
    if !prepare(&x, expected, text, open, allowed)? {
        return Ok(false);
    }
    h.send(Input::Key(key, true))?;
    h.send(Input::Key(key, false))?;
    Ok(true)
}
pub(crate) fn prepare(
    x: &RustConnection,
    expected: u32,
    text: String,
    open: crate::workspace::DisplayOpener,
    mut allowed: impl FnMut() -> bool,
) -> Result<bool> {
    let Some((clip, owner)) = export::offer(expected, text, &mut allowed, move || open().ok())
    else {
        return Ok(false);
    };
    if x.get_selection_owner(clip)
        .map_err(|_| IO)?
        .reply()
        .map_err(|_| IO)?
        .owner
        != owner
        || target(x) != Some(expected)
        || !allowed()
    {
        return Ok(false);
    }
    Ok(true)
}
impl Selection<'_> {
    fn respond(&self, e: SelectionRequestEvent, text: &str) -> Option<()> {
        let x = self.x;
        if e.owner != self.win || e.selection != self.clip {
            return Some(());
        }
        let prop = if e.property == 0 {
            e.target
        } else {
            e.property
        };
        let mut response = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: 0,
        };
        if e.target == self.targets {
            x.change_property32(
                PropMode::REPLACE,
                e.requestor,
                prop,
                AtomEnum::ATOM,
                &[self.targets, self.utf],
            )
            .ok()?;
            response.property = prop;
        } else if e.target == self.utf && self.owner()? == self.win {
            x.change_property8(
                PropMode::REPLACE,
                e.requestor,
                prop,
                self.utf,
                text.as_bytes(),
            )
            .ok()?;
            response.property = prop;
        }
        x.send_event(false, e.requestor, EventMask::NO_EVENT, response)
            .ok()?
            .check()
            .ok()?;
        Some(())
    }
}
#[test]
fn empty_oversize_or_binary_clipboards_are_ignored() {
    assert!(valid(&"a".repeat(LIMIT)));
    assert!(valid("hello\n世界"));
    assert!(!valid("") && !valid("a\0b") && !valid(&"a".repeat(LIMIT + 1)));
}
