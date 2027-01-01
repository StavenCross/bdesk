#[test]
fn start_only_on_explicit_use_of_a_missing_service() {
    use std::io::ErrorKind::*;
    for op in [
        "status", "stop", "handback", "observe", "type", "save", "close", "release",
    ] {
        assert!(!eligible(true, op, NotFound));
    }
    assert!(eligible(true, "checkout", NotFound));
    assert!(eligible(true, "view", ConnectionRefused));
    assert!(!eligible(false, "checkout", NotFound));
    assert!(!eligible(true, "checkout", PermissionDenied));
    assert!(!eligible(true, "checkout", TimedOut));
}

use super::{Result, Target};
use std::{
    io::ErrorKind,
    os::unix::net::UnixStream,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn eligible(packaged: bool, op: &str, err: ErrorKind) -> bool {
    packaged
        && matches!(op, "checkout" | "view")
        && matches!(err, ErrorKind::NotFound | ErrorKind::ConnectionRefused)
}

pub(crate) fn connect(target: Target, op: &str, path: &Path) -> Result<UnixStream> {
    if !matches!(op, "stop" | "status") && bdesk::package::superseded() {
        return Err(super::MISMATCH);
    }
    let unavailable = match target {
        Target::Personal => ("unavailable", "personal_service_unavailable"),
        Target::Private => super::IO,
    };
    let connection = if op == "handback" {
        None
    } else {
        Some(UnixStream::connect(path))
    };
    // On a missing versioned endpoint, distinguish an older active service
    // from a cold start. Never launch over a different revision.
    if bdesk::package::REVISION.is_some()
        && !matches!(op, "status" | "stop")
        && !matches!(connection, Some(Ok(_)))
        && let Ok(status) = super::invoke(target, &["status"], String::new())
        && status["status"] == "verified"
        && status["data"]["service_revision"].as_str() != bdesk::package::service_revision()
    {
        return Err(super::MISMATCH);
    }
    match connection.unwrap_or_else(|| UnixStream::connect(path)) {
        Ok(socket) => return Ok(socket),
        Err(e) if eligible(bdesk::package::PACKAGED, op, e.kind()) => {}
        Err(_) => return Err(unavailable),
    }
    // A transient unit belongs to the graphical login, not a test directory,
    // CLI process or SSH session. Never relay the invoking agent's environment.
    let runtime = format!("/run/user/{}", rustix::process::getuid().as_raw());
    if path.parent().and_then(Path::parent) != Some(Path::new(&runtime)) {
        return Err(("unavailable", "login_runtime_required"));
    }
    let exe = std::env::current_exe().map_err(|_| unavailable)?;
    if exe.parent().and_then(Path::file_name) != Some(std::ffi::OsStr::new("bin"))
        || option_env!("BDESK_REVISION").is_none()
    {
        return Err(("unavailable", "staged_binary_required"));
    }
    let name = if target == Target::Personal {
        "personal"
    } else {
        "private"
    };
    let start = Instant::now();
    let _result = Command::new("/usr/bin/timeout")
        .args([
            "4",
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
            &format!("--unit=bdesk-v2-{name}"),
            &format!("--setenv=BDESK_SERVICE={name}"),
        ])
        .arg(exe)
        .args([name, "serve"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| unavailable)?;
    // A simultaneous first caller can win unit creation. Only the actual
    // endpoint proves readiness. No application request has been sent yet.
    loop {
        if let Ok(stream) = UnixStream::connect(path) {
            return Ok(stream);
        }
        if start.elapsed() > Duration::from_secs(5) {
            return Err(("unavailable", "service_start_failed"));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}
