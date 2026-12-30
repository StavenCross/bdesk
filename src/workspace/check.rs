use super::*;
use bdesk::accessibility::Desktop;
use serde_json::{Value, json};
impl Workspace {
    pub(super) fn accessibility(&mut self) -> Result<Desktop> {
        let desktop = wait(
            || Desktop::on_address(&self.bus).ok(),
            "private_accessibility_timeout",
        )?;
        self.registry(&desktop)?;
        Ok(desktop)
    }
    pub(super) fn registry(&mut self, desktop: &Desktop) -> Result<()> {
        use rustix::process::Pid;
        let failed = ("unavailable", "private_atspi_registry_unavailable");
        // A previous attempt may still be starting. Only replace a child
        // known to have exited, and stay on the original accessibility bus.
        if let Some(pid) = self.registry_pid {
            let children = &mut self.children.0;
            let index = children
                .iter()
                .position(|c| Pid::from_child(c) == pid)
                .ok_or(failed)?;
            if children[index].try_wait().map_err(|_| failed)?.is_some() {
                drop(children.remove(index));
                self.registry_pid = None;
            }
        }
        if self.registry_pid.is_none() {
            let pid = self
                .spawn(self.command("/usr/libexec/at-spi2-registryd"))
                .map_err(|_| failed)?;
            self.registry_pid = Pid::from_raw(pid as i32);
        }
        // A successful spawn alone does not mean the service owns the
        // registry or can answer the first operation used to find an app.
        let child = self
            .children
            .0
            .iter_mut()
            .find(|c| Some(Pid::from_child(c)) == self.registry_pid)
            .ok_or(failed)?;
        wait(
            || {
                if !matches!(child.try_wait(), Ok(None)) {
                    return Some(Err(failed));
                }
                desktop
                    .registry_owned_by(child.id())
                    .then(|| desktop.check_registry().map_err(|_| failed))
            },
            failed.1,
        )??;
        Ok(())
    }
}
pub fn check() -> Result<Value> {
    let prefix = bdesk::package::native().ok_or(MISSING)?;
    backend::require_editor()?;
    let start = Instant::now();
    let mut ws = Workspace::start(&prefix)?;
    let a11y = ws.accessibility()?;
    let before = ws.frame()?;
    let doc = ws.dir.path().join("sample.txt");
    fs::write(&doc, b"").map_err(|_| FAILED)?;
    let mut kwrite = ws.command(backend::KWRITE);
    kwrite.arg(&doc);
    let pid = ws.spawn(kwrite)?;
    let mut reason = "private_editor_timeout";
    let editor = wait(
        || match a11y.editable(pid) {
            Ok(e) => Some(e),
            Err(e) => {
                reason = e;
                None
            }
        },
        "private_editor_timeout",
    )
    .map_err(|_| ("unavailable", reason))?;
    if ws.frame()? == before {
        return Err(("unavailable", "unchanged_capture"));
    }
    let text = "Independent editor sample";
    editor.replace(text).map_err(|code| ("unknown", code))?;
    editor.activate("Save").map_err(|code| ("unknown", code))?;
    wait(
        || {
            fs::read_to_string(&doc)
                .ok()
                .filter(|v| v.trim_end() == text)
        },
        "save_unverified",
    )?;
    Ok(json!({"saved":true,"changing_capture":true,"elapsed_ms":start.elapsed().as_millis()}))
}

// Verify the actual selected executable and mapped libraries after WM readiness.
// Only inspect the child we just spawned. Never emit its memory map or paths.
pub(super) fn loaded(pid: u32, prefix: &Path) -> Result<()> {
    let mismatch = ("unavailable", "private_library_origin");
    let exe = fs::read_link(format!("/proc/{pid}/exe")).map_err(|_| mismatch)?;
    if fs::canonicalize(prefix.join("usr/bin/openbox")).map_err(|_| mismatch)? != exe {
        return Err(mismatch);
    }
    let maps = fs::read_to_string(format!("/proc/{pid}/maps")).map_err(|_| mismatch)?;
    for lib in bdesk::package::NATIVE
        .iter()
        .filter_map(|p| p.strip_prefix("native/usr/lib64/"))
    {
        let real = fs::canonicalize(prefix.join("usr/lib64").join(lib)).map_err(|_| mismatch)?;
        let file = real.to_str().ok_or(mismatch)?;
        if !maps.lines().any(|l| {
            l.split_once('/')
                .is_some_and(|(_, tail)| Some(tail) == file.strip_prefix('/'))
        }) {
            return Err(mismatch);
        }
    }
    Ok(())
}
