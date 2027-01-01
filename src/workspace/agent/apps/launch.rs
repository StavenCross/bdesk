//! Keep dispatch receipts separate from observations of an owned window.
use super::*;
// A %k expansion needs the installed path. Leave that launcher to GIO unchanged.
fn workspace_entry(contents: &str) -> Option<String> {
    let mut main = false;
    let mut lines = Vec::new();
    let mut changed = false;
    for line in contents.lines() {
        if line.trim_start().starts_with('[') {
            main = line.trim() == "[Desktop Entry]";
        }
        if main && let Some((key, value)) = line.split_once('=') {
            match key.trim() {
                "Exec" if value.contains("%k") => return None,
                "DBusActivatable" if value.trim() == "true" => {
                    changed = true;
                    continue;
                }
                _ => {}
            }
        }
        lines.push(line);
    }
    changed.then(|| lines.join("\n"))
}

impl DesktopState {
    pub(in crate::workspace::agent) fn app_pid(&self, who: &Session, id: &str) -> Result<u32> {
        if id == "editor" {
            return Ok(self.latest(who)?.pid);
        }
        self.apps
            .iter()
            .find(|a| &a.owner == who && a.id == id)
            .map(|a| a.pid)
            .ok_or(GONE)
    }
    pub(super) fn launch_app(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        arg: &str,
        electron: bool,
    ) -> Result<Value> {
        if let Backend::Personal { seat: display, .. } = &self.backend {
            use crate::workspace::backend::personal_command;
            let (mut cmd, receipt) = match catalog::resolve(arg, true)? {
                Launch::Direct(program) => (
                    personal_command(&program, false)?,
                    json!({"state":"started","next":"find"}),
                ),
                Launch::Desktop(path) if electron => {
                    let mut cmd = personal_command("/usr/bin/flatpak", false)?;
                    cmd.args([
                        "run",
                        "--env=ACCESSIBILITY_ENABLED=1",
                        &flatpak_ref(&path, arg)?,
                    ]);
                    (
                        cmd,
                        json!({"state":"dispatched","observation_required":true,"next":"find"}),
                    )
                }
                Launch::Desktop(path) => {
                    let mut cmd = personal_command("/usr/bin/gio", false)?;
                    cmd.arg("launch").arg(path);
                    (
                        cmd,
                        json!({"state":"dispatched","observation_required":true,"next":"find"}),
                    )
                }
            };
            if electron {
                super::super::electron(&mut cmd);
            }
            display.monitor().map_err(|e| ("refused", e))?;
            let _flight = seat.begin(who, proof, "launch")?;
            let child = cmd
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|_| ("unavailable", "application_launch"))?;
            self.backend.editors().push(child);
            return Ok(receipt);
        }
        let launch = catalog::resolve(arg, false)?;
        let Backend::Private(ws) = &self.backend else {
            return Err(GONE);
        };
        let registered = matches!(launch, Launch::Desktop(_));
        let mut entry = None;
        let mut cmd = match launch {
            Launch::Direct(program) => ws.app_command(program)?,
            Launch::Desktop(path) => {
                let mut cmd = ws.app_command("/usr/bin/setsid")?;
                if electron {
                    let reference = flatpak_ref(&path, arg)?;
                    cmd.args([
                        "/usr/bin/flatpak",
                        "run",
                        "--env=ACCESSIBILITY_ENABLED=1",
                        &reference,
                    ]);
                } else {
                    // A workspace bus cannot activate host desktop services.
                    // Let GIO expand the original Exec line on this display.
                    let contents = std::fs::read_to_string(&path).map_err(|_| GONE)?;
                    if let Some(body) = workspace_entry(&contents) {
                        let copy = tempfile::Builder::new()
                            .suffix(".desktop")
                            .tempfile_in(ws.dir.path())
                            .map_err(|_| GONE)?;
                        std::fs::write(copy.path(), body).map_err(|_| GONE)?;
                        entry = Some(copy);
                    }
                    cmd.args(["/usr/bin/gio", "launch"])
                        .arg(entry.as_ref().map_or(path.as_path(), |f| f.path()));
                }
                // Discover user installations without inheriting the desktop home.
                if let Some(home) = std::env::var_os("HOME") {
                    cmd.env(
                        "FLATPAK_USER_DIR",
                        std::path::PathBuf::from(home).join(".local/share/flatpak"),
                    );
                }
                cmd.env("APPIMAGE_EXTRACT_AND_RUN", "1")
                    .env("GTK_A11Y", "atspi");
                cmd
            }
        };
        if electron {
            super::super::electron(&mut cmd);
        }
        let id = nonce().map_err(|e| ("unavailable", e))?;
        let _flight = seat.begin(who, proof, "launch")?;
        let child = cmd
            .spawn()
            .map_err(|_| ("unavailable", "application_launch"))?;
        let launcher = child.id();
        let session = registered.then_some(launcher);
        let pid = if registered {
            // Observe the X server's client, never the short-lived GIO launcher.
            let mut splash = false;
            let observed = wait(
                || {
                    if let Err(e) = seat.get().and_then(|mut s| {
                        s.control
                            .validate(who, proof, Instant::now())
                            .map_err(|e| ("refused", e))
                    }) {
                        return Some(Err(e));
                    }
                    let active = ws
                        .root_windows(b"_NET_ACTIVE_WINDOW", 1)?
                        .value32()?
                        .next()?;
                    let pid = Window::client_pid(&ws.x, active)?;
                    if !bdesk::accessibility::in_session(pid, launcher) {
                        return None;
                    }
                    if ws.is_splash(active)? {
                        splash = true;
                        return None;
                    }
                    Some(Ok(pid))
                },
                "window_not_observed",
            );
            self.backend.editors().push(child);
            match observed {
                Ok(Ok(pid)) => pid,
                Ok(Err((_, reason))) | Err((_, reason)) => {
                    return Ok(launch_timeout(splash, reason));
                }
            }
        } else {
            self.backend.editors().push(child);
            launcher
        };
        self.apps.push(App {
            owner: who.clone(),
            id: id.clone(),
            name: arg.to_owned(),
            session,
            pid,
        });
        Ok(json!({"app":id,"state":"started","next":if electron {"web"} else {"controls"}}))
    }
    pub(super) fn app_peer(
        &self,
        who: &Session,
        pid: u32,
    ) -> std::result::Result<u32, &'static str> {
        let app = self
            .apps
            .iter()
            .find(|a| &a.owner == who && a.pid == pid)
            .ok_or("application_unavailable")?;
        match app.session {
            Some(session) => self.desktop.registered_peer(pid, session),
            None => Ok(pid),
        }
    }
}

fn launch_timeout(splash: bool, reason: &str) -> Value {
    dispatched(if splash && reason == "window_not_observed" {
        "splash_only"
    } else {
        reason
    })
}

// The launcher already ran. Losing control interrupts observation only.
fn dispatched(reason: &str) -> Value {
    json!({"state":"dispatched","observation_required":true,"code":reason})
}

// Use a unique exported Flatpak for explicit Electron flags on either desktop.
fn flatpak_ref(path: &std::path::Path, id: &str) -> Result<String> {
    let file = std::fs::read_to_string(path).map_err(|_| GONE)?;
    if !file
        .lines()
        .any(|line| line.strip_prefix("X-Flatpak=") == Some(id))
    {
        return Err(("refused", "electron_launcher_unsupported"));
    }
    let list = std::process::Command::new("/usr/bin/flatpak")
        .args(["list", "--app", "--columns=ref"])
        .output()
        .map_err(|_| GONE)?;
    if !list.status.success() {
        return Err(GONE);
    }
    let refs = std::str::from_utf8(&list.stdout).map_err(|_| GONE)?;
    unique_ref(id, refs).map(str::to_owned)
}

fn unique_ref<'a>(id: &str, refs: &'a str) -> Result<&'a str> {
    let mut matches = refs
        .lines()
        .filter(|line| line.split_once('/').is_some_and(|(name, _)| name == id));
    let first = matches.next().ok_or(GONE)?;
    if matches.next().is_some() {
        return Err(("refused", "ambiguous_flatpak"));
    }
    Ok(first)
}

#[cfg(test)]
mod tests;
