//! Open independent connections to the same private X server.
use super::*;
use std::os::unix::net::UnixStream;
use x11rb::rust_connection::DefaultStream;

pub(super) fn authorize(root: &Path, display: &str, cookie: &[u8]) -> Result<()> {
    let failed = ("unavailable", "private_xauth_unavailable");
    let mut tool = Command::new("/usr/bin/xauth")
        .env_clear()
        .env("HOME", root)
        .arg("-f")
        .arg(root.join("Xauthority"))
        .arg("-q")
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failed)?;
    let mut line = format!("add {display} . ");
    for b in cookie {
        line.push_str(&format!("{b:02x}"))
    }
    writeln!(tool.stdin.take().unwrap(), "{line}").map_err(|_| failed)?;
    if !tool.wait().is_ok_and(|s| s.success()) {
        return Err(failed);
    }
    Ok(())
}
// A selection owner needs its own event queue on this exact Xvfb instance.
pub(super) type DisplayOpener = std::sync::Arc<dyn Fn() -> Result<RustConnection> + Send + Sync>;

pub(super) fn opener(number: u16, cookie: [u8; 16]) -> Result<DisplayOpener> {
    let socket = format!("/tmp/.X11-unix/X{number}");
    let stream = move || {
        UnixStream::connect(&socket)
            .ok()
            .and_then(|s| DefaultStream::from_unix_stream(s).ok())
            .map(|p| p.0)
            .ok_or(XERR)
    };
    if RustConnection::connect_to_stream(stream()?, 0).is_ok() {
        return Err(("refused", "unauthenticated_display"));
    }
    let open_display: DisplayOpener = std::sync::Arc::new(move || {
        RustConnection::connect_to_stream_with_auth_info(
            stream()?,
            0,
            b"MIT-MAGIC-COOKIE-1".to_vec(),
            cookie.to_vec(),
        )
        .map_err(|_| XERR)
    });
    Ok(open_display)
}
