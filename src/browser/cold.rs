//! Open only an existing, paired personal Default profile. Never let a
//! private workspace supply the display for the personal browser.
use super::*;
use std::path::Path;
#[cfg(test)]
mod test;

const BLOCKED: (&str, &str) = ("unavailable", "chrome_start_not_ready");
const UNKNOWN: (&str, &str) = ("unknown", "chrome_start_unverified");
pub(super) fn running(root: &Path) -> Result<Option<u32>> {
    let lock = match fs::read_link(root.join("SingletonLock")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(MISSING),
        Ok(p) => p,
    };
    let (host, suffix) = lock
        .to_str()
        .and_then(|s| s.rsplit_once('-'))
        .ok_or(MISSING)?;
    let pid = suffix
        .parse::<u32>()
        .ok()
        .filter(|p| *p > 0 && p.to_string() == suffix)
        .ok_or(MISSING)?;
    match fs::read_to_string(format!("/proc/{pid}/comm")) {
        Ok(name) if name == "chrome\n" => Ok(Some(pid)),
        // Only Chrome may resolve its stale profile lock. A picker still needs a live PID.
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && fs::read_to_string("/proc/sys/kernel/hostname")
                    .is_ok_and(|local| local.trim_end() == host && !host.is_empty()) =>
        {
            Ok(None)
        }
        _ => Err(MISSING),
    }
}

const PROFILE_ARGUMENT: &str = "--profile-directory=Default";

pub(super) fn ready(root: &Path) -> Result<u32> {
    if !bdesk::package::PACKAGED {
        return running(root)?.ok_or(MISSING);
    }
    ensure(root, || prerequisites(root), launch)
}
fn prerequisites(root: &Path) -> Result<()> {
    crate::require_executable(bdesk::package::node(), "node_unavailable")?;
    if !root.join("Default").is_dir()
        || !root.join("Local State").is_file()
        || env::var("XDG_CURRENT_DESKTOP").as_deref() != Ok("KDE")
        || env::var("XDG_SESSION_TYPE").as_deref() != Ok("wayland")
        || env::var("XDG_RUNTIME_DIR").ok()
            != Some(format!("/run/user/{}", rustix::process::getuid().as_raw()))
        || env::var_os("CHROME_USER_DATA_DIR").is_some()
    {
        return Err(MISSING);
    }
    crate::require_executable("/usr/bin/google-chrome-stable", "chrome_unavailable")?;
    bdesk::package::provider().map_err(|_| SETUP)?;
    // Pairing is a prerequisite. No credential is passed to the launcher.
    drop(profile::pairing(false)?);
    Ok(())
}
fn launcher() -> Command {
    let mut command = Command::new("/usr/bin/timeout");
    command
        .args([
            "5",
            "/usr/bin/systemd-run",
            "--user",
            "--quiet",
            "--collect",
            "--service-type=exec",
            "--working-directory=/",
            "--property=PartOf=graphical-session.target",
            "--property=LimitCORE=0",
            "--property=StandardOutput=null",
            "--property=StandardError=null",
            "--unit=bdesk-v2-personal-chrome",
            "/usr/bin/google-chrome-stable",
        ])
        .args([PROFILE_ARGUMENT, "about:blank"]);
    command
}

fn launch() -> Result<()> {
    let status = launcher()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| BLOCKED)?;
    if !status.success() {
        return Err(UNKNOWN);
    }
    Ok(())
}

fn ensure(
    root: &Path,
    check: impl FnOnce() -> Result<()>,
    launch: impl FnOnce() -> Result<()>,
) -> Result<u32> {
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(crate::workspace::service::runtime()?.join("chrome-start.lock"))
        .map_err(|_| BLOCKED)?;
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) if start.elapsed() < Duration::from_secs(12) => {
                thread::sleep(Duration::from_millis(60))
            }
            Err(_) => return Err(BLOCKED),
        }
    }
    if let Some(pid) = running(root)? {
        return Ok(pid);
    }
    check()?;
    if let Some(pid) = running(root)? {
        return Ok(pid);
    }
    launch()?;
    let deadline = Instant::now() + Duration::from_secs(9);
    while Instant::now() < deadline {
        if let Ok(Some(pid)) = running(root) {
            return Ok(pid);
        }
        thread::sleep(Duration::from_millis(65));
    }
    Err(UNKNOWN)
}
