//! Self-owned Xvfb and bus. Only Chrome uses a filtered Secret Service connection.
mod agent;
pub(crate) use agent::valid_guide_plan;
mod backend;
mod check;
mod chrome;
mod display;
mod draft;
use display::{DisplayOpener, authorize};
mod manager;
mod pointer;
mod profiles;
mod seat;
pub mod service;
pub mod view;
pub use check::check;
#[cfg(test)]
mod compatibility;
#[cfg(test)]
mod retarget;
#[cfg(test)]
mod view_test;
mod wallpaper;

#[cfg(test)]
use std::path::PathBuf;
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConnectionExt, ImageFormat},
    rust_connection::RustConnection,
};
type Result<T> = std::result::Result<T, (&'static str, &'static str)>;
const MISSING: (&str, &str) = ("unavailable", "private_runtime_missing");
const FAILED: (&str, &str) = ("unavailable", "private_start_failed");
const XERR: (&str, &str) = ("unavailable", "private_display_failed");

struct Children(Vec<Child>);
impl Drop for Children {
    fn drop(&mut self) {
        for c in self.0.iter_mut().rev() {
            use rustix::process::{Pid, Signal, kill_process};
            if !matches!(c.try_wait(), Ok(None)) {
                continue;
            }
            // Xvfb unlinks its own display socket on normal termination.
            let _ = kill_process(Pid::from_child(c), Signal::TERM);
            for _ in 0..40 {
                if !matches!(c.try_wait(), Ok(None)) {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

struct Workspace {
    open_display: DisplayOpener,
    chrome: Option<u32>,
    forwards: Children,
    secret_proxy: Option<u32>,
    registry_pid: Option<rustix::process::Pid>,
    manager_pid: Option<rustix::process::Pid>,
    server_pid: rustix::process::Pid,
    editors: Children,
    children: Children,
    x: std::sync::Arc<RustConnection>,
    display: String,
    bus: String,
    dir: tempfile::TempDir,
}
impl Workspace {
    fn command(&self, exe: impl AsRef<std::ffi::OsStr>) -> Command {
        let root = self.dir.path();
        let mut c = Command::new(exe);
        c.env_clear()
            .current_dir(root)
            .env("HOME", root)
            .env("XDG_RUNTIME_DIR", root)
            .env("PATH", "/usr/bin:/bin")
            .env("LANG", "C.UTF-8")
            .env("DISPLAY", &self.display)
            .env("XAUTHORITY", root.join("Xauthority"))
            .env("DBUS_SESSION_BUS_ADDRESS", &self.bus)
            .env("QT_QPA_PLATFORM", "xcb")
            .env("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1")
            .env("GDK_BACKEND", "x11")
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c
    }
    fn start(prefix: &Path) -> Result<Self> {
        Self::at_size(prefix, "1920x1080x24")
    }
    fn at_size(prefix: &Path, size: &str) -> Result<Self> {
        if !prefix.join("usr/bin/openbox").is_file() {
            return Err(MISSING);
        }
        bdesk::package::verify_native(prefix)
            .map_err(|_| ("unavailable", "private_runtime_integrity"))?;
        let dir = tempfile::tempdir_in(env::var_os("XDG_RUNTIME_DIR").ok_or(FAILED)?)
            .map_err(|_| FAILED)?;
        let root = dir.path();
        let mut children = Children(vec![]);
        let mut cookie = [0; 16];
        fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut cookie))
            .map_err(|_| FAILED)?;
        // Xvfb reads the initial server cookie before choosing a free display.
        // Bind the actual display number in the private client file once known.
        authorize(root, ":0", &cookie)?;
        let mut server = Command::new(bdesk::package::xvfb(prefix))
            .env_clear()
            .env("HOME", root)
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                size,
                "-nolisten",
                "tcp",
                "-noreset",
                // Only the viewer knows when the person actually repeats a key.
                // Never synthesize more input while its connection stalls.
                "-r",
                "-auth",
            ])
            .arg(root.join("Xauthority"))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| ("unavailable", "private_xvfb_unavailable"))?;
        let pipe = server.stdout.take().unwrap();
        let server_pid = rustix::process::Pid::from_child(&server);
        children.0.push(server);
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            let mut line = String::new();
            if BufReader::new(pipe).read_line(&mut line).is_ok() {
                let _ = send.send(line);
            }
        });
        let number: u16 = receive
            .recv_timeout(Duration::from_secs(4))
            .map_err(|_| XERR)?
            .trim()
            .parse()
            .map_err(|_| XERR)?;
        let display = format!(":{number}");
        let open_display = display::opener(number, cookie)?;
        let x = open_display()?;
        authorize(root, &display, &cookie)?;
        let bus = format!("unix:path={}", root.join("bus").display());
        let mut ws = Self {
            open_display,
            chrome: None,
            forwards: Children(vec![]),
            secret_proxy: None,
            registry_pid: None,
            manager_pid: None,
            server_pid,
            editors: Children(vec![]),
            children,
            x: x.into(),
            display,
            bus,
            dir,
        };
        profiles::install_handler(ws.dir.path()).map_err(|_| FAILED)?;
        let mut daemon = ws.command("/usr/bin/dbus-daemon");
        daemon
            .args(["--session", "--nofork", "--nopidfile"])
            .arg(format!("--address={}", ws.bus));
        ws.spawn(daemon)
            .map_err(|_| ("unavailable", "private_dbus_unavailable"))?;
        wait(
            || ws.dir.path().join("bus").exists().then_some(()),
            "private_bus_timeout",
        )?;
        let mut accessibility = ws.command("/usr/libexec/at-spi-bus-launcher");
        accessibility.arg("--launch-immediately");
        ws.spawn(accessibility)
            .map_err(|_| ("unavailable", "private_atspi_launcher_unavailable"))?;
        ws.start_manager(prefix)?;
        // The workspace remains usable even if decoration is unavailable.
        let _ = wallpaper::install(&ws.x);
        Ok(ws)
    }
    fn spawn(&mut self, mut cmd: Command) -> Result<u32> {
        let child = cmd.spawn().map_err(|_| FAILED)?;
        let pid = child.id();
        self.children.0.push(child);
        Ok(pid)
    }
    fn frame(&self) -> Result<Vec<u8>> {
        let r = &self.x.setup().roots[0];
        self.x
            .get_image(
                ImageFormat::Z_PIXMAP,
                r.root,
                0,
                0,
                r.width_in_pixels,
                r.height_in_pixels,
                u32::MAX,
            )
            .map_err(|_| XERR)?
            .reply()
            .map(|p| p.data)
            .map_err(|_| XERR)
    }
}
fn wait<T>(mut check: impl FnMut() -> Option<T>, reason: &'static str) -> Result<T> {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        if let Some(ok) = check() {
            return Ok(ok);
        }
        if Instant::now() >= deadline {
            return Err(("unavailable", reason));
        }
        thread::sleep(Duration::from_millis(60));
    }
}

// The process leader can be a zombie while other threads are still exiting.
// Wait for the whole fixture to exit without collecting the service's child.
#[cfg(test)]
fn wait_for_exit(pid: u32) {
    use rustix::{
        event::{PollFd, PollFlags, Timespec, poll},
        process::{Pid, PidfdFlags, pidfd_open},
    };
    let fd = pidfd_open(Pid::from_raw(pid as i32).unwrap(), PidfdFlags::empty()).unwrap();
    let mut fds = [PollFd::new(&fd, PollFlags::IN)];
    let timeout = Timespec {
        tv_sec: 3,
        tv_nsec: 0,
    };
    assert_eq!(poll(&mut fds, Some(&timeout)).unwrap(), 1);
    assert!(fds[0].revents().contains(PollFlags::IN));
}

// Keep test-only UI probes and their children on one disposable display and bus.
#[cfg(test)]
pub(crate) fn isolated_commands() -> (impl Fn(&str) -> Command, bdesk::accessibility::Desktop) {
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let mut ws = Workspace::start(&prefix).unwrap();
    let desktop = ws.accessibility().unwrap();
    (move |exe| ws.command(exe), desktop)
}
