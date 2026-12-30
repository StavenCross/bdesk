use super::*;
#[test]
fn cold_viewer_shows_the_live_seat_before_first_checkout() {
    let viewer = Viewer {
        seat: Seat::default(),
        id: 1,
        seen: Default::default(),
    };
    let (_client, peer) = UnixStream::pair().unwrap();
    for (op, owner) in [
        (Request::Status, "paused"),
        (Request::Stop, "stopped"),
        (Request::Back, "paused"),
    ] {
        viewer.request(&peer, op).unwrap();
        let (status, frame) = viewer.request(&peer, Request::Frame).unwrap();
        assert!(frame.is_empty());
        assert_eq!(status["control"]["owner"], owner);
        assert_eq!(status["running"], false);
        assert_eq!(status["mine"], false);
        assert!(viewer.request(&peer, Request::Take).is_err());
    }
}

#[cfg(test)]
pub(in crate::workspace) fn fixture_frame(seat: &Seat) -> Value {
    let viewer = Viewer {
        seat: seat.clone(),
        id: 1,
        seen: Default::default(),
    };
    let (_client, peer) = UnixStream::pair().unwrap();
    let (status, pixels) = viewer.request(&peer, Request::Frame).unwrap();
    assert_eq!(pixels.len(), BYTES);
    status
}

#[test]
fn automatic_return_never_clears_stop() {
    let viewer = Viewer {
        seat: Seat::default(),
        id: 8,
        seen: Default::default(),
    };
    let (_, peer) = UnixStream::pair().unwrap();
    viewer.seat.operator("stop").unwrap();
    assert!(viewer.request(&peer, Request::Return).is_err());
    assert!(viewer.request(&peer, Request::Claim).is_err());
    assert_eq!(
        viewer.seat.operator("status").unwrap()["control"]["owner"],
        "stopped"
    );
}
