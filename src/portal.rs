//! One primary display only. Validate the portal geometry before opening PipeWire.
mod remember;
use remember::Permission;
mod remote;
pub use remote::Remote;
#[test]
fn combined_or_offset_stream_cannot_match_a_monitor() {
    let target = Monitor {
        size: (1280, 900),
        position: (1280, 0),
    };
    assert!(target.validate((1280, 900), (1280, 0), 1).is_ok());
    assert!(target.validate((2560, 900), (0, 0), 1).is_err());
    assert!(target.validate((1280, 900), (0, 0), 1).is_err());
    assert!(target.validate((1280, 900), (1280, 0), 2).is_err());
}
use std::collections::HashMap;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};
type Props = HashMap<String, OwnedValue>;
type Options<'a> = HashMap<&'a str, Value<'a>>;
type Check<T> = Result<T, &'static str>;
const SERVICE: &str = "org.freedesktop.portal.Desktop";
pub fn request(
    bus: &Connection,
    token: &str,
    issue: impl FnOnce(Options) -> zbus::Result<OwnedObjectPath>,
    pending: impl FnOnce(),
    authorize: &dyn Fn() -> Check<()>,
) -> Check<Props> {
    let sender = bus
        .unique_name()
        .ok_or("no_sender")?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    let reply = Proxy::new(bus, SERVICE, path.clone(), "org.freedesktop.portal.Request")
        .map_err(|_| "request")?;
    let mut iter = reply.receive_signal("Response").map_err(|_| "subscribe")?;
    let options = HashMap::from([("handle_token", Value::from(token))]);
    authorize()?;
    let handle = issue(options).map_err(|_| "issue")?;
    if handle.as_str() != path {
        return Err("request_changed");
    }
    pending();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(iter.next());
    });
    // A permission dialog can remain unanswered after Stop. Release it
    // while the caller still owns the in-flight operation.
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(30);
    let msg = loop {
        let reason = match rx.recv_timeout(Duration::from_millis(60)) {
            Ok(Some(msg)) => break msg,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => {
                match authorize() {
                    Ok(()) => continue,
                    Err(reason) => reason,
                }
            }
            _ => "response_timeout",
        };
        let _: zbus::Result<()> = reply.call("Close", &());
        return Err(reason);
    };
    let (code, props): (u32, Props) = msg.body().deserialize().map_err(|_| "response")?;

    match code {
        0 => Ok(props),
        1 => Err("cancelled"),
        _ => Err("denied"),
    }
}
fn cast(bus: &Connection) -> zbus::Result<Proxy<'_>> {
    Proxy::new(
        bus,
        SERVICE,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.ScreenCast",
    )
}
#[derive(Clone, Copy)]
pub struct Monitor {
    pub size: (i32, i32),
    pub position: (i32, i32),
}
struct Grant {
    bus: Connection,
    session: OwnedObjectPath,
}
pub struct Screen {
    grant: Grant,
    serial: u64,
    monitor: Monitor,
}
impl Monitor {
    fn validate(&self, size: (i32, i32), position: (i32, i32), source: u32) -> Check<()> {
        if source != 1
            || self.size != size
            || self.position != position
            || !(1..=8192).contains(&size.0)
            || !(1..=8192).contains(&size.1)
        {
            return Err("wrong_monitor");
        }
        Ok(())
    }
    pub fn connect(
        self,
        pending: impl FnOnce(),
        authorize: &dyn Fn() -> Check<()>,
    ) -> Check<Screen> {
        let bus = zbus::blocking::connection::Builder::session()
            .map_err(|_| "bus")?
            .method_timeout(std::time::Duration::from_secs(6))
            .build()
            .map_err(|_| "bus")?;
        let mut response = request(
            &bus,
            "cast",
            |mut opts| {
                opts.insert("session_handle_token", Value::from("capture"));
                cast(&bus)?.call("CreateSession", &(opts,))
            },
            || {},
            authorize,
        )
        .inspect_err(|_| {
            let _ = bus.clone().close();
        })?;
        let path = String::try_from(response.remove("session_handle").ok_or("handle")?)
            .map_err(|_| "session")?;
        let session = OwnedObjectPath::try_from(path).map_err(|_| "path")?;
        let grant = Grant { bus, session };
        let Grant { bus, session } = &grant;
        request(
            bus,
            "monitor",
            |mut opts| {
                Permission::Capture.request(&mut opts);
                opts.insert("types", Value::from(1u32));
                opts.insert("multiple", Value::from(false));
                cast(bus)?.call("SelectSources", &(session, opts))
            },
            || {},
            authorize,
        )?;
        let mut response = request(
            bus,
            "start",
            |opts| cast(bus)?.call("Start", &(session, "", opts)),
            pending,
            authorize,
        )?;
        let list = Vec::<(u32, Props)>::try_from(response.remove("streams").ok_or("streams")?)
            .map_err(|_| "format")?;
        if list.len() != 1 {
            return Err("ambiguous");
        }
        let (_, mut info) = list.into_iter().next().unwrap();
        let size =
            <(i32, i32)>::try_from(info.remove("size").ok_or("size")?).map_err(|_| "size")?;
        let position = <(i32, i32)>::try_from(info.remove("position").ok_or("missing_position")?)
            .map_err(|_| "position")?;
        let source = u32::try_from(info.remove("source_type").ok_or("source_type")?)
            .map_err(|_| "source")?;
        self.validate(size, position, source)?;
        let serial = u64::try_from(info.remove("pipewire-serial").ok_or("no_serial")?)
            .map_err(|_| "serial")?;
        Permission::Capture.save(&mut response);
        Ok(Screen {
            grant,
            serial,
            monitor: self,
        })
    }
}
impl Screen {
    pub fn frame(&self, authorize: &dyn Fn() -> Check<()>) -> Check<Vec<u8>> {
        let Self {
            grant,
            serial,
            monitor,
        } = self;
        let Grant { bus, session } = grant;
        let (width, height) = monitor.size;
        authorize()?;
        let fd: zbus::zvariant::OwnedFd = cast(bus)
            .map_err(|_| "cast")?
            .call("OpenPipeWireRemote", &(session, Options::new()))
            .map_err(|_| "open_pipe")?;
        use std::process::{Command, Stdio};
        let fd: std::os::fd::OwnedFd = fd.into();
        authorize()?;
        let capture = Command::new("/usr/bin/timeout")
            .args([
                "6",
                "/usr/bin/gst-launch-1.0",
                "-q",
                "pipewiresrc",
                "fd=0",
                &format!("target-object={serial}"),
                "num-buffers=1",
                "!",
                "videoconvert",
                "!",
                &format!("video/x-raw,format=BGRx,width={width},height={height}"),
                "!",
                "fdsink",
                "fd=1",
                "sync=false",
            ])
            .stderr(Stdio::null())
            .stdin(Stdio::from(fd))
            .output()
            .map_err(|_| "capture")?;
        if !capture.status.success() {
            return Err("read_failed");
        }
        if capture.stdout.len() != (width * height * 4) as usize {
            return Err("wrong_frame_size");
        }
        Ok(capture.stdout)
    }
}
impl Drop for Grant {
    fn drop(&mut self) {
        if let Ok(proxy) = Proxy::new(
            &self.bus,
            SERVICE,
            self.session.as_str(),
            "org.freedesktop.portal.Session",
        ) {
            let _: zbus::Result<()> = proxy.call("Close", &());
        }
        // The signal listener can still hold a clone after cancellation.
        let _ = self.bus.clone().close();
    }
}
