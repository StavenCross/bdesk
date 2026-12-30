//! Suspend only this fixture's own Xvfb. The watchdog always resumes it.
use super::*;
use crate::workspace::Workspace;
use rustix::process::{Signal, kill_process};
use std::time::Instant;

#[test]
#[ignore = "disposable Xvfb and Openbox"]
fn frozen_private_input_must_not_delay_stop() {
    frozen(true);
}
#[test]
#[ignore = "disposable Xvfb and Openbox"]
fn frozen_private_release_must_not_delay_stop() {
    frozen(false);
}
fn frozen(batch: bool) {
    let prefix = std::env::var_os("BDESK_TEST_PREFIX").unwrap();
    let ws = Workspace::start(std::path::Path::new(&prefix)).unwrap();
    let seat = Seat::default();
    seat.get().unwrap().display = Some(ws.x.clone());
    let operator = Arc::new(Viewer {
        seat: seat.clone(),
        id: 1,
        seen: Default::default(),
    });
    let (_client, peer) = UnixStream::pair().unwrap();
    operator.request(&peer, Request::Frame).unwrap();
    operator.request(&peer, Request::Take).unwrap();
    let root = ws.x.setup().roots[0].root;
    let pointer = || {
        let pos = ws.x.query_pointer(root).unwrap().reply().unwrap();
        (pos.root_x, pos.root_y)
    };
    let initial = pointer();
    assert_ne!(initial, (43, 58));
    if !batch {
        operator
            .request(&peer, Request::Input(vec![Input::Key(50, true)]))
            .unwrap();
    }
    let pid = ws.server_pid;
    let (done, resume) = std::sync::mpsc::channel::<()>();
    let watchdog = thread::spawn(move || {
        let _ = resume.recv_timeout(Duration::from_millis(1100));
        kill_process(pid, Signal::CONT).unwrap();
    });
    kill_process(pid, Signal::STOP).unwrap();
    // A capture can outlast ownership. Its toolbar must reflect Stop when
    // the display wakes, even though the request began under human control.
    let frame = (!batch).then(|| {
        let operator = operator.clone();
        let peer = peer.try_clone().unwrap();
        thread::spawn(move || operator.request(&peer, Request::Frame).unwrap().0)
    });
    let input = batch.then(|| {
        let operator = operator.clone();
        let peer = peer.try_clone().unwrap();
        thread::spawn(move || {
            operator.request(
                &peer,
                Request::Input(vec![Input::Key(50, true), Input::Move(43, 58)]),
            )
        })
    });

    thread::sleep(Duration::from_millis(120));
    assert!(input.as_ref().is_none_or(|t| !t.is_finished()));
    assert!(frame.as_ref().is_none_or(|t| !t.is_finished()));
    let start = Instant::now();
    let status = seat.operator("stop").unwrap();
    let elapsed = start.elapsed();
    let pending = seat.operator("handback");
    let retake = operator.request(&peer, Request::Take);
    let _ = done.send(());
    watchdog.join().unwrap();
    if let Some(frame) = frame {
        let status = frame.join().unwrap();
        assert_eq!(status["mine"], false);
        assert_eq!(status["control"]["owner"], "stopped");
    }
    let outcome = input.map(|t| t.join().unwrap());
    eprintln!("stop_during_freeze_ms={}", elapsed.as_millis());
    assert!(elapsed < Duration::from_millis(400));
    assert_eq!(status["control"]["owner"], "stopped");
    assert!(status["in_flight"].is_string());
    assert_eq!(pending, Err(("refused", "in_flight")));
    assert_eq!(retake, Err(("refused", "in_flight")));
    assert!(outcome.is_none_or(|v| v.is_err()));
    for _ in 0..100 {
        if seat.get().unwrap().flight.is_none() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(pointer(), initial);
    assert_eq!(ws.x.query_keymap().unwrap().reply().unwrap().keys[6] & 4, 0);
    seat.operator("handback").unwrap();
}

#[test]
#[ignore = "disposable Xvfb and Openbox"]
fn frozen_private_disconnect_discards_remaining_events() {
    let prefix = std::env::var_os("BDESK_TEST_PREFIX").unwrap();
    let ws = Workspace::start(std::path::Path::new(&prefix)).unwrap();
    let seat = Seat::default();
    seat.get().unwrap().display = Some(ws.x.clone());
    let viewer = Viewer {
        seat: seat.clone(),
        id: 2,
        seen: Default::default(),
    };
    let (mut client, server) = UnixStream::pair().unwrap();
    viewer.request(&server, Request::Frame).unwrap();
    viewer.request(&server, Request::Take).unwrap();
    let handler = thread::spawn(move || viewer.serve(server));
    let root = ws.x.setup().roots[0].root;
    let position = || {
        let p = ws.x.query_pointer(root).unwrap().reply().unwrap();
        (p.root_x, p.root_y)
    };
    let initial = position();
    assert_ne!(initial, (42, 31));
    let pid = ws.server_pid;
    let (done, resume) = std::sync::mpsc::channel::<()>();
    let watchdog = thread::spawn(move || {
        let _ = resume.recv_timeout(Duration::from_millis(1500));
        kill_process(pid, Signal::CONT).unwrap();
    });
    kill_process(pid, Signal::STOP).unwrap();
    let batch = Request::Input(vec![Input::Key(50, true), Input::Move(42, 31)]);
    writeln!(client, "{}", serde_json::to_string(&batch).unwrap()).unwrap();
    let start = Instant::now();
    while seat.get().unwrap().flight != Some("viewer-input") {
        assert!(start.elapsed() < Duration::from_millis(500));
        thread::sleep(Duration::from_millis(5));
    }
    drop(client);
    done.send(()).unwrap();
    watchdog.join().unwrap();
    assert!(handler.join().unwrap().is_err());
    while seat.get().unwrap().flight.is_some() {
        assert!(start.elapsed() < Duration::from_secs(2));
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        seat.operator("status").unwrap()["control"]["owner"],
        "stopped"
    );
    assert_eq!(ws.x.query_keymap().unwrap().reply().unwrap().keys[6] & 4, 0);
    assert_eq!(position(), initial);
}

#[test]
#[ignore = "disposable Xvfb and Openbox"]
fn frozen_private_capture_overlapping_launch_cannot_arm_input() {
    let prefix = std::env::var_os("BDESK_TEST_PREFIX").unwrap();
    let ws = Workspace::start(std::path::Path::new(&prefix)).unwrap();
    let seat = Seat::default();
    seat.get().unwrap().display = Some(ws.x.clone());
    let viewer = Arc::new(Viewer {
        seat: seat.clone(),
        id: 1,
        seen: Default::default(),
    });
    let (_client, peer) = UnixStream::pair().unwrap();
    viewer.request(&peer, Request::Frame).unwrap();
    seat.get().unwrap().flight = Some("new");
    viewer.request(&peer, Request::Take).unwrap();
    let pid = ws.server_pid;
    let (done, resume) = std::sync::mpsc::channel::<()>();
    let watchdog = thread::spawn(move || {
        let _ = resume.recv_timeout(Duration::from_millis(1100));
        kill_process(pid, Signal::CONT).unwrap();
    });
    kill_process(pid, Signal::STOP).unwrap();
    let reader = viewer.clone();
    let copy = peer.try_clone().unwrap();
    let frame = thread::spawn(move || reader.request(&copy, Request::Frame).unwrap().0);
    thread::sleep(Duration::from_millis(120));
    assert!(!frame.is_finished());
    seat.get().unwrap().flight = None;
    done.send(()).unwrap();
    watchdog.join().unwrap();
    let status = frame.join().unwrap();
    assert_eq!(status["mine"], true);
    assert_eq!(status["in_flight"], "new");
    let fresh = viewer.request(&peer, Request::Frame).unwrap().0;
    assert_eq!(fresh["mine"], true);
    assert!(fresh["in_flight"].is_null());
}

#[test]
#[ignore = "kill only the disposable Xvfb while a held key is being released"]
fn lost_display_during_return() {
    let prefix = std::env::var_os("BDESK_TEST_PREFIX").unwrap();
    let ws = Workspace::start(std::path::Path::new(&prefix)).unwrap();
    let seat = Seat::default();
    seat.get().unwrap().display = Some(ws.x.clone());
    seat.get().unwrap().server_pid = Some(ws.server_pid);
    let viewer = Viewer {
        seat: seat.clone(),
        id: 1,
        seen: Default::default(),
    };
    let (_client, peer) = UnixStream::pair().unwrap();
    viewer.request(&peer, Request::Frame).unwrap();
    viewer.request(&peer, Request::Claim).unwrap();
    viewer
        .request(&peer, Request::Input(vec![Input::Key(50, true)]))
        .unwrap();
    kill_process(ws.server_pid, Signal::STOP).unwrap();
    let release = thread::spawn(move || viewer.request(&peer, Request::Return));
    thread::sleep(Duration::from_millis(100));
    let guard = seat.get().unwrap();
    kill_process(ws.server_pid, Signal::KILL).unwrap();
    assert_eq!(guard.flight, Some("viewer-release"));
    thread::sleep(Duration::from_millis(120));
    drop(guard);
    assert!(release.join().unwrap().is_err());
    assert!(seat.get().unwrap().display_lost);
    seat.operator("handback").unwrap();
}

#[test]
#[ignore = "disposable KWrite and suspended fixture server"]
fn frozen_private_cut_must_not_run_after_stop() {
    let ws = crate::workspace::compatibility::start("Preserve this");
    let seat = Seat::default();
    seat.get().unwrap().display = Some(ws.x.clone());
    let viewer = Arc::new(Viewer {
        seat: seat.clone(),
        id: 1,
        seen: Default::default(),
    });
    let (_client, peer) = UnixStream::pair().unwrap();
    viewer.request(&peer, Request::Frame).unwrap();
    viewer.request(&peer, Request::Claim).unwrap();
    viewer
        .request(&peer, Request::Input(vec![Input::Key(37, true)]))
        .unwrap();
    let pid = ws.server_pid;
    let (done, resume) = std::sync::mpsc::channel::<()>();
    let watchdog = thread::spawn(move || {
        let _ = resume.recv_timeout(Duration::from_secs(2));
        kill_process(pid, Signal::CONT).unwrap();
    });
    kill_process(pid, Signal::STOP).unwrap();
    let cut = thread::spawn(move || viewer.request(&peer, Request::Input(vec![Input::Copy(53)])));
    thread::sleep(Duration::from_millis(120));
    assert!(!cut.is_finished());
    assert_eq!(
        seat.operator("stop").unwrap()["control"]["owner"],
        "stopped"
    );
    done.send(()).unwrap();
    watchdog.join().unwrap();
    assert!(cut.join().unwrap().is_err());
    for _ in 0..100 {
        if seat.get().unwrap().flight.is_none() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    crate::workspace::compatibility::chord(&ws, &[37, 39]);
    thread::sleep(Duration::from_millis(350));
    assert_eq!(
        std::fs::read_to_string(ws.dir.path().join("fixture.txt"))
            .unwrap()
            .trim_end(),
        "Preserve this"
    );
}
