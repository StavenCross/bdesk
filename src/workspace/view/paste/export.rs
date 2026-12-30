//! Snapshot only a new selection produced during an explicit copy gesture.
use super::*;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};

pub(in crate::workspace::view) fn copy(
    h: &mut Human,
    key: u8,
    allowed: impl Fn() -> bool,
) -> Result<Option<String>> {
    if !h.held.iter().any(|item| matches!(item, (2, 37 | 105))) {
        return Err(BAD);
    }
    let x = h.display.clone().ok_or(XERR)?;
    let watch = (|| {
        let focus = target(&x)?;
        let s = Selection::new(&x)?;
        x.xfixes_query_version(5, 0).ok()?.reply().ok()?;
        x.xfixes_select_selection_input(s.win, s.clip, SelectionEventMask::SET_SELECTION_OWNER)
            .ok()?
            .check()
            .ok()?;
        Some((s, focus))
    })();
    let (s, focus) = watch.ok_or(IO)?;
    // Preparing XFixes can stall. Stop, disconnect or a focus switch wins.
    if !allowed() || s.focused() != Some(focus) || !allowed() {
        return Err(IO);
    }
    h.send(Input::Key(key, true))?;
    h.send(Input::Key(key, false))?;
    Ok((|| {
        let start = Instant::now();
        loop {
            if let Event::XfixesSelectionNotify(e) = s.event(start)?
                && e.window == s.win
                && e.selection == s.clip
                && e.owner != 0
                && s.focused()? == focus
                && s.owner()? == e.owner
            {
                return receive(&s, focus, start);
            }
        }
    })())
}

// Keep serving the last explicit copy until another application replaces it.
// A separate connection lets the viewer paste its own copy without deadlock.
pub(crate) fn publish(viewer: u32, text: String) -> bool {
    offer(
        viewer,
        text,
        || true,
        || x11rb::connect(None).ok().map(|p| p.0),
    )
    .is_some()
}

// Only the startup handshake is bounded. Clipboard ownership outlives the
// initiating gesture and ends on replacement or display disconnect.
pub(super) fn offer(
    focus: u32,
    text: String,
    allowed: impl FnOnce() -> bool,
    open: impl FnOnce() -> Option<RustConnection> + Send + 'static,
) -> Option<(u32, u32)> {
    let (ready, wait) = std::sync::mpsc::sync_channel(0);
    let deadline = Instant::now() + Duration::from_millis(280);
    let (commit, permission) = std::sync::mpsc::sync_channel(0);
    thread::Builder::new()
        .name("viewer-clipboard".into())
        .spawn(move || {
            if let Some(x) = open() {
                let _ = serve(&x, focus, &text, ready, permission, deadline);
            }
        })
        .ok()?;
    let receive = || {
        wait.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()
    };
    receive()?;
    if !allowed() {
        return None;
    }
    commit.send(()).ok()?;
    receive()
}
fn serve(
    x: &RustConnection,
    viewer: u32,
    text: &str,
    ready: std::sync::mpsc::SyncSender<(u32, u32)>,
    permission: std::sync::mpsc::Receiver<()>,
    deadline: Instant,
) -> Option<()> {
    let s = Selection::new(x)?;
    if s.focused()? != viewer || !valid(text) {
        return None;
    }
    // The caller may have timed out or lost input during display setup.
    ready.send((s.clip, s.win)).ok()?;
    permission.recv().ok()?;
    if s.focused()? != viewer || Instant::now() >= deadline {
        return None;
    }
    x.set_selection_owner(s.win, s.clip, 0u32)
        .ok()?
        .check()
        .ok()?;
    if s.owner()? != s.win {
        return None;
    }
    let _ = ready.send((s.clip, s.win));
    loop {
        match x.wait_for_event().ok()? {
            Event::SelectionRequest(e) => {
                s.respond(e, text)?;
            }
            Event::SelectionClear(_) => return Some(()),
            _ => {}
        }
    }
}

#[test]
#[ignore = "disposable editor and focus change while preparing a cut"]
fn cut_cancels_when_the_selection_loses_focus() {
    use crate::workspace::compatibility;
    let ws = compatibility::start("Visible selection");
    let mut human = Human {
        display: Some(ws.x.clone()),
        ..Default::default()
    };
    human.send(Input::Key(37, true)).unwrap();
    let result = copy(&mut human, 53, || {
        ws.x.set_input_focus(InputFocus::POINTER_ROOT, ws.x.setup().roots[0].root, 0u32)
            .unwrap()
            .check()
            .unwrap();
        true
    });
    human.clear().unwrap();
    assert!(result.is_err());
}

#[test]
#[ignore = "disposable destination with a sentinel selection"]
fn cancelled_paste_keeps_destination_owner() {
    use crate::workspace::compatibility;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let ws = compatibility::start("Unchanged");
    let sentinel = Selection::new(&ws.x).unwrap();
    let focus = target(&ws.x).unwrap();
    let mut human = Human {
        display: Some(ws.x.clone()),
        ..Default::default()
    };
    human.send(Input::Key(37, true)).unwrap();
    let mut owners = vec![];
    for late in [false, true] {
        ws.x.set_selection_owner(sentinel.win, sentinel.clip, 0u32)
            .unwrap()
            .check()
            .unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        let open = ws.open_display.clone();
        let delayed = Arc::new(move || {
            if late {
                thread::sleep(Duration::from_millis(380));
            } else {
                worker.store(true, Ordering::SeqCst);
            }
            open()
        });
        assert!(
            paste(&mut human, 55, focus, "Cancelled".into(), delayed, || !stop
                .load(Ordering::SeqCst))
                == Ok(false)
        );
        thread::sleep(Duration::from_millis(180));
        owners.push(sentinel.owner());
    }
    human.clear().unwrap();
    assert_eq!(owners, vec![Some(sentinel.win); 2]);
    // Focus may change while the caller checks for a concurrent Stop.
    let open = ws.open_display.clone();
    let offer_result = offer(
        focus,
        "Cancelled".into(),
        || {
            ws.x.set_input_focus(InputFocus::POINTER_ROOT, 1u32, 0u32)
                .unwrap()
                .check()
                .unwrap();
            assert_ne!(sentinel.focused(), Some(focus));
            true
        },
        move || open().ok(),
    );
    assert_eq!(sentinel.owner(), Some(sentinel.win));
    assert!(offer_result.is_none());
}
