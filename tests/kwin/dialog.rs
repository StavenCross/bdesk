//! Inspect only the disposable guest portal's visible controls.
use zbus::{
    blocking::{Connection, Proxy, connection::Builder},
    zvariant::{OwnedObjectPath, OwnedValue},
};
type Object = (String, OwnedObjectPath);
const API: &str = "org.a11y.atspi.Accessible";
pub fn dialog(kde: u32, allow: bool) {
    button(kde, allow, false)
}
pub fn select(kde: u32) {
    button(kde, true, true)
}
fn button(kde: u32, allow: bool, screen: bool) {
    let session = Connection::session().unwrap();
    let addr: String = Proxy::new(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus")
        .unwrap()
        .call("GetAddress", &())
        .unwrap();
    let bus = Builder::address(addr.as_str()).unwrap().build().unwrap();
    let apps: Vec<Object> = Proxy::new(
        &bus,
        "org.a11y.atspi.Registry",
        "/org/a11y/atspi/accessible/root",
        API,
    )
    .unwrap()
    .call("GetChildren", &())
    .unwrap();
    let mut todo: Vec<_> = apps
        .into_iter()
        .filter(|a| super::pid(&bus, &a.0) == Some(kde))
        .collect();
    assert_eq!(todo.len(), 1);
    let mut target = None;
    let mut frames = 0;
    let mut description = false;
    for _ in 0..96 {
        let Some((peer, path)) = todo.pop() else {
            break;
        };
        assert_eq!(super::pid(&bus, &peer), Some(kde));
        let proxy = Proxy::new(&bus, peer.as_str(), path.as_str(), API).unwrap();
        let role: String = proxy.call("GetRoleName", &()).unwrap();
        let v: OwnedValue = Proxy::new(
            &bus,
            peer.as_str(),
            path.as_str(),
            "org.freedesktop.DBus.Properties",
        )
        .unwrap()
        .call("Get", &(API, "Name"))
        .unwrap();
        let name = String::try_from(v).unwrap();
        if screen && role == "frame" {
            assert_eq!(name, "Screen Sharing Requested");
            frames += 1;
        }
        if screen && role == "heading" && name.contains("Choose a screen") {
            description = true
        }
        if role == "frame" && !screen {
            assert_eq!(name, "Remote Control Requested");
            frames += 1;
        }
        if !screen && role == "label" && name.contains("type keystrokes") {
            description = true
        }
        if role == "push button"
            && name
                == if screen {
                    "Virtual-1"
                } else if allow {
                    "Allow"
                } else {
                    "Deny"
                }
        {
            assert!(target.replace((peer.clone(), path.clone())).is_none());
        }
        let children: Vec<Object> = proxy.call("GetChildren", &()).unwrap();
        todo.extend(children);
    }
    assert!(todo.is_empty() && frames == 1 && description);
    let (peer, path) = target.unwrap();
    let button = Proxy::new(&bus, peer.as_str(), path.as_str(), API).unwrap();
    super::wait(|| {
        let flags: Vec<u32> = button.call("GetState", &()).ok()?;
        let ready = (1 << 8) | (1 << 25) | (1 << 30);
        (flags[0] & ready == ready).then_some(())
    });
    eprintln!("guest permission button enabled allow={allow}");
    let act = Proxy::new(&bus, peer.as_str(), path.as_str(), "org.a11y.atspi.Action").unwrap();
    let actions: Vec<(String, String, String)> = act.call("GetActions", &()).unwrap();
    let index = actions
        .iter()
        .position(|a| matches!(a.0.as_str(), "Press" | "press" | "click"))
        .unwrap();
    assert!(
        act.call::<_, _, bool>("DoAction", &(index as i32,))
            .unwrap()
    );
}
