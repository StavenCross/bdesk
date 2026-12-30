//! Runs only inside an assigned disposable ATL X11 desktop.
use bdesk::accessibility::Desktop;
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::xproto::{AtomEnum, ConnectionExt},
};

fn isolated() -> bool {
    let Ok(id) = env::var("ATL_INSTANCE_ID") else {
        return false;
    };
    let root = format!("/tmp/atl-{id}");
    if id.is_empty()
        || env::var("HOME").ok().as_ref() != Some(&root)
        || env::var("DBUS_SESSION_BUS_ADDRESS").ok() != Some(format!("unix:path={root}/run/bus"))
        || env::var("XAUTHORITY").ok() != Some(format!("{root}/Xauthority"))
    {
        return false;
    }
    let Ok((x, index)) = x11rb::connect(None) else {
        return false;
    };
    let Ok(marker) = x.intern_atom(true, b"_ATL_INSTANCE").unwrap().reply() else {
        return false;
    };
    marker.atom != 0
        && x.get_property(
            false,
            x.setup().roots[index].root,
            marker.atom,
            AtomEnum::STRING,
            0,
            128,
        )
        .unwrap()
        .reply()
        .is_ok_and(|r| r.value == id.as_bytes())
}
fn main() {
    assert!(isolated(), "ATL guest required");
    let file = PathBuf::from(env::var_os("HOME").unwrap()).join("sample.txt");
    fs::write(&file, b"").unwrap();
    let desktop = Desktop::connect().expect("private accessibility");
    let launch = || {
        Command::new("/usr/bin/kwrite")
            .arg(&file)
            .env("QT_QPA_PLATFORM", "xcb")
            .env("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1")
            .stderr(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut app = launch();
    let begin = Instant::now();
    let editor = loop {
        assert!(app.try_wait().unwrap().is_none());
        match desktop.editable(app.id()) {
            Ok(target) => break target,
            Err(error) if begin.elapsed() > Duration::from_secs(10) => {
                panic!("editor unavailable: {error}")
            }
            _ => thread::sleep(Duration::from_millis(120)),
        }
    };
    let sample = "Bdesk sample 42";
    editor.replace("initial").unwrap();
    editor.replace(sample).expect("editable text");
    assert!(editor.text().is_ok_and(|v| v == sample));
    editor.activate("Save").expect("save button");
    let until = Instant::now() + Duration::from_secs(3);
    while fs::read_to_string(&file).unwrap_or_default().trim_end() != sample {
        assert!(Instant::now() < until, "save effect missing");
        thread::sleep(Duration::from_millis(30));
    }
    close_window(app.id());
    assert!(app.wait().unwrap().success());
    let mut reopened = launch();
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        assert!(reopened.try_wait().unwrap().is_none());
        if desktop
            .editable(reopened.id())
            .and_then(|e| e.text())
            .is_ok_and(|v| v.trim_end() == sample)
        {
            break;
        }
        assert!(Instant::now() < until, "reopen effect missing");
        thread::sleep(Duration::from_millis(80));
    }
    close_window(reopened.id());
    assert!(reopened.wait().unwrap().success());
    println!(
        "isolated editor readback passed in {} ms",
        begin.elapsed().as_millis()
    );
}

// ATL has no window manager. Send the normal close request to the single
// mapped top-level of our disposable child, never a desktop-wide shortcut.
fn close_window(pid: u32) {
    use x11rb::protocol::xproto::{ClientMessageEvent, EventMask, MapState};
    assert!(isolated());
    let (x, index) = x11rb::connect(None).unwrap();
    let atom = |name: &[u8]| x.intern_atom(true, name).unwrap().reply().unwrap().atom;
    let root = x.setup().roots[index].root;
    let property = atom(b"_NET_WM_PID");
    let windows: Vec<_> = x
        .query_tree(root)
        .unwrap()
        .reply()
        .unwrap()
        .children
        .into_iter()
        .filter(|w| {
            x.get_window_attributes(*w)
                .unwrap()
                .reply()
                .is_ok_and(|a| a.map_state == MapState::VIEWABLE && !a.override_redirect)
                && x.get_property(false, *w, property, AtomEnum::CARDINAL, 0, 1)
                    .unwrap()
                    .reply()
                    .is_ok_and(|v| v.value32().and_then(|mut i| i.next()) == Some(pid))
        })
        .collect();
    assert_eq!(windows.len(), 1);
    let win = windows[0];
    let close = ClientMessageEvent::new(
        32,
        win,
        atom(b"WM_PROTOCOLS"),
        [atom(b"WM_DELETE_WINDOW"), x11rb::CURRENT_TIME, 0, 0, 0],
    );
    x.send_event(false, win, EventMask::NO_EVENT, close)
        .unwrap()
        .check()
        .unwrap();
}
