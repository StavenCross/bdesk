//! A private process tree is disposable. Personal windows outlive service loss.
use super::{
    FAILED, MISSING, Result, Workspace,
    draft::{Draft, WindowId},
    wait,
};
use crate::personal::window::Seat;
use bdesk::accessibility::Desktop;
use std::{
    env,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};
use zbus::blocking::{Connection, connection::Builder};

pub(super) const KWRITE: &str = "/usr/bin/kwrite";

// A host update may remove the editor while the service is running. Check
// before creating a document. Launch can still fail after this check.
pub(super) fn require_editor() -> Result<()> {
    crate::require_executable(KWRITE, "kwrite_unavailable")
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Target {
    #[default]
    Private,
    Personal,
}

pub(super) enum Backend {
    Private(Box<Workspace>),
    Personal { seat: Seat, children: Vec<Child> },
}
fn refuse(e: &'static str) -> (&'static str, &'static str) {
    ("refused", e)
}
impl Backend {
    pub fn start(target: Target) -> Result<(Self, Connection, Desktop)> {
        if target == Target::Personal {
            let bus = Builder::session()
                .map_err(|_| refuse("session"))?
                .method_timeout(Duration::from_secs(2))
                .build()
                .map_err(|_| refuse("session"))?;
            let seat = Seat::connect(bus.clone()).map_err(refuse)?;
            let desktop = Desktop::connect().map_err(refuse)?;
            return Ok((
                Self::Personal {
                    seat,
                    children: vec![],
                },
                bus,
                desktop,
            ));
        }
        let prefix = bdesk::package::native().ok_or(MISSING)?;
        let mut workspace = Workspace::start(&prefix)?;
        let desktop = workspace.accessibility()?;
        let bus = Builder::address(workspace.bus.as_str())
            .map_err(|_| FAILED)?
            .method_timeout(Duration::from_secs(2))
            .build()
            .map_err(|_| FAILED)?;
        Ok((Self::Private(Box::new(workspace)), bus, desktop))
    }
    pub fn refresh(&mut self, bus: &Connection) -> Result<()> {
        if let Self::Personal { seat, .. } = self {
            *seat = Seat::connect(bus.clone()).map_err(refuse)?
        }
        Ok(())
    }
    pub fn check(&self) -> Result<()> {
        if let Self::Personal { seat, .. } = self {
            seat.check().map_err(refuse)?
        }
        Ok(())
    }
    pub fn window(&self, draft: &Draft) -> Result<WindowId> {
        match self {
            Self::Private(ws) => bdesk::directed::Window::focused(&ws.x, draft.pid)
                .map(|w| WindowId::Private(w.id()))
                .map_err(|_| refuse("focus_changed")),
            Self::Personal { seat, .. } => {
                let marker = draft
                    .file
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or(refuse("filename"))?;
                seat.window(draft.pid, marker)
                    .map(WindowId::Personal)
                    .map_err(refuse)
            }
        }
    }
    pub fn confirm(&self, draft: &Draft) -> Result<()> {
        if Some(&self.window(draft)?) != draft.window_id.as_ref() {
            return Err(refuse(match self {
                Self::Private(_) => "focus_changed",
                Self::Personal { .. } => "window_changed",
            }));
        }
        Ok(())
    }
    pub fn launch(
        &mut self,
        file: &Path,
        directed: bool,
        authorize: impl FnOnce() -> Result<()>,
    ) -> Result<u32> {
        self.check()?;
        let mut cmd = match self {
            Self::Private(ws) => ws.app_command(KWRITE)?,
            Self::Personal { .. } => {
                let root = super::service::directory(Target::Personal)?.join("editor");
                let mut cmd = personal_command(KWRITE, true)?;
                for key in [
                    "DBUS_SESSION_BUS_ADDRESS",
                    "WAYLAND_DISPLAY",
                    "XDG_CURRENT_DESKTOP",
                    "XDG_SESSION_TYPE",
                    "KDE_SESSION_VERSION",
                ] {
                    if let Some(value) = env::var_os(key) {
                        cmd.env(key, value);
                    }
                }
                if directed {
                    for key in ["DISPLAY", "XAUTHORITY"] {
                        if let Some(value) = env::var_os(key) {
                            cmd.env(key, value);
                        }
                    }
                }
                cmd.env("HOME", &root)
                    .env("XDG_CONFIG_HOME", root.join("config"))
                    .env("XDG_DATA_HOME", root.join("data"))
                    .env("XDG_CACHE_HOME", root.join("cache"))
                    .env("XDG_STATE_HOME", root.join("state"))
                    .env("LANG", "C.UTF-8")
                    .env("PATH", "/usr/bin:/bin")
                    .env("QT_QPA_PLATFORM", if directed { "xcb" } else { "wayland" })
                    .env("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                cmd
            }
        };
        cmd.arg(file);
        authorize()?;
        let child = cmd.spawn().map_err(|_| refuse("editor_launch"))?;
        let id = child.id();
        self.editors().push(child);
        Ok(id)
    }
    pub fn editors(&mut self) -> &mut Vec<Child> {
        match self {
            Self::Private(ws) => &mut ws.editors.0,
            Self::Personal { children, .. } => children,
        }
    }
    pub fn wait_closed(&mut self, pid: u32) -> Result<()> {
        let children = self.editors();
        let index = children
            .iter()
            .rposition(|c| c.id() == pid)
            .ok_or(("unknown", "child_lost"))?;
        wait(
            || children[index].try_wait().ok().flatten(),
            "close_pending",
        )
        .map_err(|_| ("unknown", "close_pending"))?;
        let mut child = children.swap_remove(index);
        let _ = child.wait();
        Ok(())
    }
}

impl Backend {
    pub fn require_visible_primary(&self) -> Result<bdesk::portal::Monitor> {
        let Self::Personal { seat, .. } = self else {
            return Err(refuse("personal_only"));
        };
        seat.monitor().map_err(refuse)
    }
    pub fn screen_check(
        &self,
        who: &bdesk::checkout::Session,
        control: &super::seat::Seat,
        proof: &str,
    ) -> Result<serde_json::Value> {
        let Self::Personal { seat, .. } = self else {
            return Err(refuse("not_personal"));
        };
        // Keep handback blocked across permission prompts, frames and grant teardown.
        let flight = control.begin(who, proof, "screen-check")?;
        let authorize = || {
            let mut state = control.get().map_err(|(_, reason)| reason)?;
            if state.stopped {
                return Err("stopped");
            }
            state
                .control
                .validate(who, proof, std::time::Instant::now())
        };
        let monitor = seat.monitor().map_err(refuse)?;
        let screen = monitor.connect(|| {}, &authorize).map_err(refuse)?;
        let check = || {
            seat.monitor().map_err(refuse)?;
            authorize().map_err(refuse)
        };
        let capture = || {
            check()?;
            let frame = screen.frame(&authorize).map_err(|e| ("unavailable", e))?;
            check()?;
            Ok::<bool, (&str, &str)>(bdesk::indicator::visible(
                &frame,
                monitor.size.0 as usize,
                &who.label,
                "screen-check",
            ))
        };
        if capture()? {
            return Err(refuse("unexpected_indicator"));
        }
        flight.probe_visible(true)?;
        wait(
            || {
                (authorize().is_err() || control.get().ok()?.indicator() == Some("shown"))
                    .then_some(())
            },
            "indicator_unavailable",
        )?;
        authorize().map_err(refuse)?;
        // This probe measures the composed image after the desktop has presented it.
        std::thread::sleep(Duration::from_millis(300));
        if !capture()? {
            return Err(refuse("indicator_not_visible"));
        }
        flight.probe_visible(false)?;
        wait(
            || (control.get().ok()?.indicator() == Some("hidden")).then_some(()),
            "indicator_not_hidden",
        )?;
        std::thread::sleep(Duration::from_millis(300));
        if capture()? {
            return Err(refuse("indicator_remains"));
        }
        Ok(
            serde_json::json!({"verified_primary":true,"changing_capture":true,"indicator":true,"model_images":0}),
        )
    }
}

// A managed controller can disappear while the person is editing. Scope mode
// moves the child before exec and preserves the PID used to bind the window.
pub(super) fn personal_command(program: &str, isolated: bool) -> Result<Command> {
    let runtime = env::var("XDG_RUNTIME_DIR").map_err(|_| refuse("login_runtime_required"))?;
    if env::var("BDESK_SERVICE").as_deref() != Ok("personal") {
        let mut cmd = Command::new(program);
        if isolated {
            cmd.env_clear().env("XDG_RUNTIME_DIR", runtime);
        }
        return Ok(cmd);
    }
    // Connect to the login manager, then restore the selected desktop runtime.
    let mut cmd = Command::new("/usr/bin/systemd-run");
    if isolated {
        cmd.env_clear();
    }
    cmd.env(
        "XDG_RUNTIME_DIR",
        format!("/run/user/{}", rustix::process::getuid().as_raw()),
    );
    cmd.args([
        "--user",
        "--scope",
        "--description=Bdesk personal application",
        "--quiet",
        "--collect",
        "--expand-environment=no",
        "--property=PartOf=graphical-session.target",
        &format!("--setenv=XDG_RUNTIME_DIR={runtime}"),
        "--",
        program,
    ]);
    Ok(cmd)
}
