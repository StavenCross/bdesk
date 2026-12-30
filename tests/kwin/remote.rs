//! D-Bus frontend requests on the guest bus only. Subscribe before calling.
use std::collections::HashMap;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};
type Props = HashMap<String, OwnedValue>;
type Options<'a> = HashMap<&'a str, Value<'a>>;
type Check<T> = Result<T, &'static str>;
const SERVICE: &str = "org.freedesktop.portal.Desktop";
pub struct Keyboard {
    bus: Connection,
    session: OwnedObjectPath,
}
fn portal(bus: &Connection) -> Check<Proxy<'_>> {
    Proxy::new(
        bus,
        SERVICE,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.RemoteDesktop",
    )
    .map_err(|_| "portal")
}
fn request(
    bus: &Connection,
    token: &str,
    issue: impl FnOnce(Proxy, Options) -> zbus::Result<OwnedObjectPath>,
    pending: impl FnOnce(),
) -> Check<Props> {
    let proxy = portal(bus)?;
    bdesk::portal::request(bus, token, |opts| issue(proxy, opts), pending, &|| Ok(()))
}
impl Keyboard {
    pub fn create() -> Check<Self> {
        Self::devices(1)
    }
    fn devices(types: u32) -> Check<Self> {
        let bus = Connection::session().map_err(|_| "session_bus")?;
        let mut response = request(
            &bus,
            "create",
            |p, mut opts| {
                opts.insert("session_handle_token", Value::from("lab"));
                p.call("CreateSession", &(opts,))
            },
            || {},
        )?;
        let path = String::try_from(response.remove("session_handle").ok_or("no_handle")?)
            .map_err(|_| "handle")?;
        let session = OwnedObjectPath::try_from(path).map_err(|_| "session")?;
        request(
            &bus,
            "devices",
            |p, mut opts| {
                opts.insert("types", Value::from(types));
                p.call("SelectDevices", &(&session, opts))
            },
            || {},
        )?;
        Ok(Self { bus, session })
    }
    pub fn start(&self, pending: impl FnOnce()) -> Check<()> {
        let mut result = request(
            &self.bus,
            "start",
            |p, opts| p.call("Start", &(&self.session, "", opts)),
            pending,
        )?;
        if result.remove("devices").and_then(|v| u32::try_from(v).ok()) != Some(1) {
            return Err("unexpected_devices");
        }
        Ok(())
    }
}
impl Keyboard {
    pub fn key(&self, code: i32, down: bool) -> Check<()> {
        portal(&self.bus)?
            .call(
                "NotifyKeyboardKeycode",
                &(&self.session, Options::new(), code, u32::from(down)),
            )
            .map_err(|_| "key_unknown")
    }
}

pub fn wallet() {
    // Only the disposable bus and home get an unlocked test wallet.
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut daemon = Command::new("/usr/bin/gnome-keyring-daemon");
    daemon.arg("--components=secrets").stdout(Stdio::null());
    let mut unlock = daemon
        .arg("--unlock")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    unlock
        .stdin
        .take()
        .unwrap()
        .write_all(b"disposable fixture")
        .unwrap();
    assert!(unlock.wait().unwrap().success());
    assert!(
        Command::new("/usr/bin/gnome-keyring-daemon")
            .args(["--start", "--components=secrets"])
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
}

pub fn displays(kde: u32) -> Check<()> {
    // Exercise the production mapping on both possible primary positions.
    // Each independent grant accepts only its selected display's local pixels.
    let bus = Connection::session().map_err(|_| "bus")?;
    let compositor = Proxy::new(&bus, "org.kde.KWin", "/KWin", "org.kde.KWin").unwrap();
    for (left, name) in [(0, "Virtual-0"), (1280, "Virtual-1")] {
        let display = bdesk::portal::Monitor {
            position: (left, 0),
            size: (1280, 900),
        };
        let input = bdesk::portal::Remote::connect(
            display,
            (2560, 900),
            || {
                if left != 0 {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(700));
                super::dialog(kde, true)
            },
            &|| Ok(()),
        )?;
        input.motion([100, 300])?;
        super::wait(|| {
            compositor
                .call::<_, _, String>("activeOutputName", &())
                .ok()
                .filter(|s| s == name)
        });
        assert_eq!(input.motion([1280, 300]), Err("outside_primary"));
        assert_eq!(input.motion([100, 900]), Err("outside_primary"));
        input.key(0xffe1, true)?;
        input.key(0xffe1, false)?;
        eprintln!("verified primary at offset {left} and rejected secondary input");
    }
    independent(kde)
}
fn independent(kde: u32) -> Check<()> {
    let target = bdesk::portal::Monitor {
        size: (1280, 900),
        position: (1280, 0),
    };
    let screen = target.connect(
        || {
            std::thread::sleep(std::time::Duration::from_millis(750));
            super::prompt::select(kde)
        },
        &|| Ok(()),
    )?;
    assert_eq!(screen.frame(&|| Err("stopped")).err(), Some("stopped"));
    let calls = std::cell::Cell::new(0);
    assert_eq!(
        screen
            .frame(&|| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    Ok(())
                } else {
                    Err("stopped")
                }
            })
            .err(),
        Some("stopped")
    );
    assert_eq!(calls.get(), 2);
    let capture = || screen.frame(&|| Ok(()));
    eprintln!("first frame");
    let before = capture()?;
    let badge = bdesk::indicator::Badge::show("Virtual-1", "Fixture", "save")?;
    std::thread::sleep(std::time::Duration::from_millis(250));
    eprintln!("second frame");
    let during = capture()?;
    assert!(bdesk::indicator::visible(&during, 1280, "Fixture", "save"));
    assert!(!bdesk::indicator::visible(&before, 1280, "Fixture", "save"));
    drop(badge);
    std::thread::sleep(std::time::Duration::from_millis(250));
    eprintln!("third frame");
    let after = capture()?;
    let mut inside = 0;
    let mut outside = 0;
    let mut remains = 0;
    for (n, (a, b)) in before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(during.as_chunks::<4>().0)
        .enumerate()
    {
        let area = (940..1264).contains(&(n % 1280)) && (16..64).contains(&(n / 1280));
        if a[..3] != b[..3] {
            if area { inside += 1 } else { outside += 1 }
        }
        if area && a[..3] != after[n * 4..n * 4 + 3] {
            remains += 1
        }
    }
    eprintln!("indicator changed inside={inside} outside={outside} remaining={remains}");
    assert!(inside > 9000 && outside < 100 && remains < 100);
    // Check the actual composed tip at a nonzero primary origin and at
    // the lower right where the label must reverse both axes.
    for (x, y) in [(120usize, 210usize), (1260, 884)] {
        let mark = bdesk::indicator::Endpoint::new(target, (1280 + x as i32, y as i32)).unwrap();
        let layer = bdesk::indicator::Badge::at("Virtual-1", "Fixture", "click", Some(mark))?;
        std::thread::sleep(std::time::Duration::from_millis(250));
        let pixels = capture()?;
        let i = (1280 * y + x) * 4;
        assert_ne!(pixels[i..i + 3], before[i..i + 3]);
        let (sx, sy) = if x < 500 { (1isize, 1isize) } else { (-1, -1) };
        let sample = |dx: isize, dy: isize| {
            let start = (i as isize + 4 * (dx * sx + 1280 * dy * sy)) as usize;
            pixels[start..start + 3] != before[start..start + 3]
        };
        assert!(sample(4, 7) && !sample(14, 0) && !sample(-1, 0));
        drop(layer);
        std::thread::sleep(std::time::Duration::from_millis(250));
        assert_eq!(capture()?[i..i + 3], before[i..i + 3]);
        eprintln!("confirmed endpoint {x},{y} and removal");
    }
    drop(screen);
    // Neither new connection has a dialog handler. Restoration must work twice.
    for _ in 0..2 {
        let restored = target.connect(|| {}, &|| Ok(()))?;
        assert!(!restored.frame(&|| Ok(()))?.is_empty());
    }
    let mut active = bdesk::indicator::Badge::show("Virtual-1", "Fixture", "key")?;
    assert!(active.current());
    assert!(
        std::process::Command::new("/usr/bin/kscreen-doctor")
            .arg("output.Virtual-1.disable")
            .output()
            .unwrap()
            .status
            .success()
    );
    super::wait(|| (!active.current()).then_some(()));
    assert!(!active.current());
    Ok(())
}
