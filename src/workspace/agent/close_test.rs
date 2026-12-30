//! Trigger Stop during the editor's final property read on a disposable bus.
use super::*;
use crate::workspace::seat::Seat;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
struct Window {
    path: String,
    seat: Seat,
    called: Arc<AtomicBool>,
}
#[zbus::interface(name = "org.qtproject.Qt.QWidget")]
impl Window {
    #[zbus(property, name = "windowFilePath")]
    fn path(&self) -> String {
        self.path.clone()
    }
    #[zbus(property, name = "isActiveWindow")]
    fn active(&self) -> bool {
        true
    }
    #[zbus(property, name = "windowModified")]
    fn modified(&self) -> bool {
        self.seat.operator("stop").unwrap();
        false
    }
    #[zbus(name = "close")]
    fn close(&self) -> bool {
        self.called.store(true, Ordering::SeqCst);
        false
    }
}
#[test]
#[ignore = "requires disposable staged workspace"]
fn stop_before_close() {
    let seat = Seat::default();
    let who = Session::new("codex", "Test", "close").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let mut state = DesktopState::start(Target::Private).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("note.txt");
    let path = file.to_str().unwrap();
    let run = |s: &mut DesktopState, op: &str, arg: &str, text: &str| {
        s.dispatch(&who, &seat, &proof, op, arg, text)
    };
    let open = run(&mut state, "new", path, "").unwrap();
    let written = run(&mut state, "type", open["ref"].as_str().unwrap(), "Fixture").unwrap();
    run(&mut state, "save", written["ref"].as_str().unwrap(), "").unwrap();
    let view = run(&mut state, "observe", "", "").unwrap();
    let Backend::Private(ws) = &state.backend else {
        panic!()
    };
    let called = Arc::new(AtomicBool::new(false));
    let window = Window {
        path: path.into(),
        seat: seat.clone(),
        called: called.clone(),
    };
    let bus = zbus::blocking::connection::Builder::address(ws.bus.as_str())
        .unwrap()
        .serve_at("/kwrite/MainWindow_1", window)
        .unwrap()
        .build()
        .unwrap();
    state.drafts[0].peer = Some(bus.unique_name().unwrap().to_string());
    let outcome = run(&mut state, "close", view["ref"].as_str().unwrap(), "");
    assert_eq!(
        seat.operator("status").unwrap()["control"]["owner"],
        "stopped"
    );
    assert!(!called.load(Ordering::SeqCst), "close sent after Stop");
    assert_eq!(outcome, Err(("refused", "stale_checkout")));
}
