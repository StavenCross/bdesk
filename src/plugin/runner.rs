//! One foreground invocation. No shell, inherited stdin, ambient credentials or retries.
use super::{Failure, Result, Value, json};
use rustix::{
    fs::{OFlags, fcntl_setfl},
    process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid},
};
use std::{
    io::{ErrorKind, Read, Write},
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const START: Failure = ("unavailable", "plugin_start_failed");
const FAILED: Failure = ("unknown", "plugin_failed");
const INVALID: Failure = ("unknown", "plugin_invalid_response");
const MAX: usize = 256 * 1024;
pub(super) fn run(
    dir: &Path,
    exe: &str,
    mut request: String,
    context: Option<&Value>,
    timeout: u64,
    mcp: bool,
    recipe: bool,
) -> Result<Value> {
    let mut cmd = Command::new(dir.join(exe));
    let nested = std::env::var("BDESK_RECIPE").ok();
    let guard = (recipe || nested.is_some())
        .then(|| super::cancellation::Guard::start(nested.is_some()))
        .transpose()?;
    cmd.process_group(0);
    cmd.current_dir(dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("BDESK_BIN", std::env::current_exe().map_err(|_| START)?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if recipe {
        cmd.env(
            "BDESK_RECIPE",
            context
                .and_then(|v| v["BDESK_DESKTOP"].as_str())
                .unwrap_or("none"),
        );
        if let Some(stamp) = context.and_then(|v| v["generation"].as_str()) {
            cmd.env("BDESK_GENERATION", stamp);
        }
    } else if let Some(parent) = nested {
        cmd.env("BDESK_RECIPE", parent);
        if let Some(stamp) = std::env::var_os("BDESK_GENERATION") {
            cmd.env("BDESK_GENERATION", stamp);
        }
    }
    for key in [
        // A plugin invoking Bdesk must use the caller's checkout, never a new
        // session or a forwarded credential. Keep this list aligned with Session::current.
        "BDESK_SESSION_ID",
        "CODEX_THREAD_ID",
        "CODEX_SESSION_ID",
        "HERMES_SESSION_ID",
        "HERMES_SESSION_PROFILE",
        "HERMES_PROFILE_NAME",
        "HERMES_PROFILE",
        "HOME",
        "LANG",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "DISPLAY",
        "XAUTHORITY",
        "WAYLAND_DISPLAY",
    ] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    if let Some(context) = context {
        for key in [
            "BDESK_DESKTOP",
            "DBUS_SESSION_BUS_ADDRESS",
            "DISPLAY",
            "XAUTHORITY",
            "WAYLAND_DISPLAY",
        ] {
            cmd.env_remove(key);
            if let Some(value) = context[key].as_str() {
                cmd.env(key, value);
            }
        }
    }
    let connected = || {
        guard.as_ref().is_none_or(|g| g.live())
            && ((!recipe && context.is_none()) || caller_connected(mcp))
    };
    if !connected() {
        return Err(("refused", "caller_gone"));
    }
    let mut child = cmd.spawn().map_err(|_| START)?;
    request.push('\n');
    let pid = Pid::from_raw(child.id() as i32).ok_or(FAILED)?;
    let result = exchange(
        &mut child,
        pid,
        request.as_bytes(),
        Duration::from_secs(timeout),
        connected,
    );
    // Keep the leader unreaped until group cleanup so its PID cannot be reused.
    // A successful response must not leave helpers performing delayed actions.
    let _ = kill_process_group(pid, Signal::KILL);
    child.wait().map_err(|_| FAILED)?;
    result
}

// MCP uses a persistent request stream. CLI stdin normally closes after one payload.
fn caller_connected(mcp: bool) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let input = std::io::stdin();
    let output = std::io::stdout();
    let mut fds = [
        PollFd::new(&output, PollFlags::empty()),
        PollFd::new(&input, PollFlags::empty()),
    ];
    matches!(
        poll(
            &mut fds[..if mcp { 2 } else { 1 }],
            Some(&Timespec::default())
        ),
        Ok(0)
    )
}

fn exchange(
    child: &mut Child,
    pid: Pid,
    mut input: &[u8],
    timeout: Duration,
    connected: impl Fn() -> bool,
) -> Result<Value> {
    let mut writer = child.stdin.take();
    let mut reader = child.stdout.take().ok_or(FAILED)?;
    fcntl_setfl(&reader, OFlags::NONBLOCK).map_err(|_| FAILED)?;
    fcntl_setfl(writer.as_ref().ok_or(FAILED)?, OFlags::NONBLOCK).map_err(|_| FAILED)?;
    let mut bytes = Vec::new();
    let mut buf = [0; 8192];
    let start = Instant::now();
    loop {
        if !connected() {
            return Err(("unknown", "plugin_interrupted"));
        }
        if start.elapsed() >= timeout {
            return Err(("unknown", "plugin_timeout"));
        }
        if let Some(w) = writer.as_mut() {
            match w.write(input) {
                Ok(0) => return Err(FAILED),
                Ok(n) => {
                    input = &input[n..];
                    if input.is_empty() {
                        writer = None;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => return Err(FAILED),
            }
        }
        match reader.read(&mut buf) {
            Ok(0) => {
                let flags = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
                if let Some(exit) = waitid(WaitId::Pid(pid), flags).map_err(|_| FAILED)? {
                    if exit.exit_status() != Some(0) || writer.is_some() {
                        return Err(FAILED);
                    }
                    return parse(&bytes);
                }
            }
            Ok(n) => {
                if bytes.len() + n > MAX {
                    return Err(("unknown", "plugin_output_limit"));
                }
                bytes.extend_from_slice(&buf[..n]);
                continue;
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(_) => return Err(FAILED),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn parse(bytes: &[u8]) -> Result<Value> {
    let mut v: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    match v["status"].as_str() {
        Some("ok") if v.get("data").is_some() => {
            Ok(json!({"status":"verified","data":v["data"].take()}))
        }
        Some("error") if v["code"].as_str().is_some_and(super::id_ok) => {
            let mut out = json!({"status":"unknown","code":"plugin_error","plugin_code":v["code"]});
            for k in ["message", "next", "data"] {
                if let Some(value) = v.get(k)
                    && (k == "data" || value.is_string())
                {
                    out[k] = value.clone();
                }
            }
            Ok(out)
        }
        _ => Err(INVALID),
    }
}
