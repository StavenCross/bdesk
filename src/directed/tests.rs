
use super::*;
#[test]
fn qt_fractional_coordinates() {
    let window = Window {
        pid: 1,
        id: 2,
        root: 3,
        left: 3360,
        top: 719,
        width: 960,
        height: 720,
    };
    let frame = (2240, 479, 640, 480);
    let point = (2300, 559);
    let mapped = window.qt_point(frame, point).unwrap();
    assert_eq!(mapped, (3450, 839));
    let motion = window.hover_event(mapped).unwrap();
    assert_eq!(motion.response_type, MOTION_NOTIFY_EVENT);
    assert_eq!(motion.event, window.id);
    assert_eq!((motion.event_x, motion.event_y), (90, 120));
    assert_eq!((motion.detail, u16::from(motion.state)), (0, 0));
    assert!(window.hover_event((3359, 839)).is_err());
    assert!(window.event(BUTTON_PRESS_EVENT, 1, 0, mapped).is_ok());
    assert!(window.qt_point((2240, 479, 640, 400), point).is_err());
    assert!(window.qt_point((2200, 479, 640, 480), point).is_err());
    assert!(window.qt_point(frame, (2880, 559)).is_err());
    assert!(window.qt_point(frame, (i32::MIN, 559)).is_err());
}
