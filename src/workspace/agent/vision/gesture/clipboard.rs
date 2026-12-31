//! Pass clipboard text through anonymous memory. A stalled Wayland client
//! cannot block the controller writing stdin or waiting for selection ownership.
use super::*;
use std::{
    io::{Seek, Write},
    process::{Command, Stdio},
    time::Duration,
};
const FAILED: (&str, &str) = ("unknown", "clipboard_unavailable");

pub(super) fn publish(cmd: &mut Command, text: &str, live: impl Fn() -> bool) -> Result<()> {
    let mut input = std::fs::File::from(
        rustix::fs::memfd_create("clipboard", rustix::fs::MemfdFlags::CLOEXEC)
            .map_err(|_| FAILED)?,
    );
    input
        .write_all(text.as_bytes())
        .and_then(|_| input.rewind())
        .map_err(|_| FAILED)?;
    let mut child = cmd
        .stdin(input)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ("unavailable", "wl_copy_required"))?;
    let start = Instant::now();
    while live() && start.elapsed() < Duration::from_secs(2) {
        match child.try_wait() {
            Ok(Some(status)) => return status.success().then_some(()).ok_or(FAILED),
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(FAILED)
}
