//! Playwright Extension stdio only. Never relay provider diagnostics or auth pages.
mod links;
mod page;
mod profile;
pub(crate) use profile::{enroll, enrollment};
pub mod task;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::ffi::OsStringExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, sync_channel},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, (&'static str, &'static str)>;
const LOST: (&str, &str) = ("unknown", "provider_interrupted");
const UNPAIRED: (&str, &str) = ("unavailable", "pairing_unavailable");
const MISSING: (&str, &str) = ("unavailable", "chrome_unavailable");
const SETUP: (&str, &str) = ("unavailable", "provider_unavailable");

pub(crate) type Guard = Box<dyn Fn() -> Result<()> + Send>;
struct Client {
    catalog: Option<Vec<Value>>,
    guard: Option<Guard>,
    read_deadline: Option<Instant>,
    child: Child,
    replies: Receiver<Value>,
    sequence: u64,
    _private: tempfile::TempDir,
}

impl Client {
    fn connect(disposable: bool) -> Result<Self> {
        Self::personal(disposable, profile::personal_command(false)?, false)
    }
    fn start(
        disposable: bool,
        cmd: Command,
        private_target: Option<(PathBuf, Guard)>,
    ) -> Result<Self> {
        Self::launch(disposable, Self::provider(cmd)?, private_target, false)
    }
    fn picker() -> Result<Self> {
        Self::personal(false, profile::personal_command(true)?, true)
    }
    fn personal(disposable: bool, (cmd, lifetime): (Command, Guard), picker: bool) -> Result<Self> {
        let mut client = Self::launch(disposable, cmd, None, picker)?;
        client.guard = Some(lifetime);
        Ok(client)
    }
    fn provider(mut cmd: Command) -> Result<Command> {
        let cli = bdesk::package::provider().map_err(|e| ("unavailable", e))?;
        cmd.arg(cli);
        Ok(cmd)
    }
    fn launch(
        disposable: bool,
        mut cmd: Command,
        private_target: Option<(PathBuf, Guard)>,
        picker: bool,
    ) -> Result<Self> {
        let private = tempfile::tempdir_in(env::var_os("XDG_RUNTIME_DIR").ok_or(SETUP)?)
            .map_err(|_| SETUP)?;
        // Even error-only console output may contain page data. Set an
        // explicit read-only output directory so the provider cannot choose
        // a writable fallback when its working directory is read-only.
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir(private.path().join("files")).map_err(|_| SETUP)?;
        fs::set_permissions(private.path(), fs::Permissions::from_mode(0o500))
            .map_err(|_| SETUP)?;
        if rustix::fs::access(private.path(), rustix::fs::Access::WRITE_OK).is_ok() {
            return Err(SETUP);
        }
        crate::require_executable(cmd.get_program(), "node_unavailable")?;
        let guard = match private_target {
            Some((root, guard)) => {
                guard()?;
                cmd.arg("--user-data-dir").arg(root);
                Some(guard)
            }
            None => {
                // The chooser itself can take focus. Leave the selected
                // personal tab in place after the user chooses it.
                cmd.arg("--background");
                None
            }
        };
        if !picker {
            let bytes = profile::pairing(guard.is_some())?;
            cmd.env(
                "PLAYWRIGHT_MCP_EXTENSION_TOKEN",
                std::ffi::OsString::from_vec(bytes),
            );
        }
        if let Some(check) = &guard {
            check()?;
        }
        cmd.args([
            "--extension",
            "--caps",
            "vision,pdf,devtools",
            "--browser",
            "chrome",
            "--profile-dir-name",
            "Default",
            // The provider treats even read-only DOM queries as actions.
            // Navigation waits separately. Recheck state instead of sleeping.
            "--timeout-settle",
            "0",
            "--codegen",
            "none",
            "--no-webmcp",
            // Keep explicit browser_snapshot replies inline. Automatic action
            // snapshots are written as YAML by the pinned provider.
            // The provider logs page console output by default. Use its
            // narrowest supported level inside the transient task directory.
            "--console-level",
            "error",
            "--snapshot-mode",
            "none",
            "--image-responses",
            "omit",
            "--session-name",
            &format!("Bdesk-{}", bdesk::checkout::nonce().map_err(|_| SETUP)?),
        ]);
        cmd.arg("--output-dir").arg(private.path());
        // Only disposable test groups may be closed implicitly on disconnect.
        if cfg!(test) && disposable {
            cmd.arg("--close-tabs-on-disconnect");
        }
        Self::spawn(cmd, private, guard)
    }

    fn spawn(mut cmd: Command, private: tempfile::TempDir, guard: Option<Guard>) -> Result<Self> {
        let mut child = cmd
            .current_dir(private.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| SETUP)?;
        let mut input = BufReader::new(child.stdout.take().unwrap());
        let (tx, replies) = sync_channel(4);
        thread::spawn(move || {
            loop {
                let mut line = Vec::new();
                if input
                    .by_ref()
                    .take(4 * 1024 * 1024)
                    .read_until(b'\n', &mut line)
                    .is_err()
                    || line.last() != Some(&b'\n')
                {
                    break;
                }
                let Ok(v) = serde_json::from_slice(&line) else {
                    break;
                };
                if tx.send(v).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            catalog: None,
            guard,
            read_deadline: None,
            child,
            replies,
            sequence: 0,
            _private: private,
        };
        client.request("initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"bdesk","version":env!("CARGO_PKG_VERSION")}}))?;
        client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        Ok(client)
    }
    fn send(&mut self, msg: Value) -> Result<()> {
        let pipe = self.child.stdin.as_mut().ok_or(LOST)?;
        writeln!(pipe, "{msg}").map_err(|_| LOST)
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let deadline = self
            .read_deadline
            .unwrap_or_else(|| Instant::now() + Duration::from_secs(40));
        if Instant::now() >= deadline {
            return Err(("unavailable", "observation_timeout"));
        }
        self.sequence += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.sequence,"method":method,"params":params}))?;

        loop {
            let reply = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| LOST)?;
            if reply.get("id").is_none() {
                continue;
            }
            if reply["id"] != self.sequence
                || reply.get("error").is_some()
                || !reply["result"].is_object()
                || (method == "initialize" && reply["result"]["isError"] == true)
            {
                return Err(LOST);
            }
            return Ok(reply["result"].clone());
        }
    }
    fn check_after_dispatch(&self) -> Result<()> {
        // Stop or takeover can happen while Playwright is busy. Discard
        // the late result without implying that the action was cancelled.
        if let Some(check) = &self.guard {
            check().map_err(|(_, code)| match code {
                "browser_target_changed" => ("unknown", code),
                _ => ("unknown", "private_browser_interrupted"),
            })?;
        }
        Ok(())
    }
    fn call(&mut self, name: &str, arguments: Value) -> Result<Value> {
        // A viewer takeover can interrupt a multi-request operation.
        if let Some(check) = &self.guard {
            check()?;
        }
        #[cfg(feature = "diagnostics")]
        let start = Instant::now();
        let result = self.request("tools/call", json!({"name":name,"arguments":arguments}));
        #[cfg(feature = "diagnostics")]
        crate::diagnostics::browser(name, start, &result);
        let reply = result?;
        self.check_after_dispatch()?;
        // Playwright can silently select another tab after the user closes
        // the current one. Its closure event is delivered only once.
        if page::closed(&reply)
            || (name == "browser_wait_for"
                && reply["isError"] == true
                && page::section(&reply, "Error") == Some("Error: No open pages available."))
        {
            let status = if !task::native::reading(name)
                && !(name == "browser_tabs" && arguments["action"] == "list")
            {
                "unknown"
            } else {
                "refused"
            };
            return Err((status, "browser_target_changed"));
        }
        if reply["isError"] == true {
            return Err(task::native::failure(name, &reply));
        }
        Ok(reply)
    }
    fn shutdown(&mut self) -> Result<()> {
        self.child.stdin.take();
        for _ in 0..100 {
            if let Some(status) = self.child.try_wait().map_err(|_| LOST)? {
                return if status.success() { Ok(()) } else { Err(LOST) };
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        Err(LOST)
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        if self.child.stdin.is_some() {
            let _ = self.shutdown();
        }
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(self._private.path(), fs::Permissions::from_mode(0o700));
    }
}

pub fn check() -> Result<Value> {
    task::probe(Client::connect(false)?)
}

#[test]
#[ignore = "disposable paired test tab, interrupted before navigation"]
fn paired_probe_lost_authority_is_unknown_after_initial_tab() {
    let mut client = Client::connect(true).unwrap();
    let allowed = std::cell::Cell::new(true);
    client.guard = Some(Box::new(move || {
        if allowed.replace(false) {
            Ok(())
        } else {
            Err(("refused", "stale_checkout"))
        }
    }));
    let result = task::probe(client);
    assert_eq!(result.unwrap_err().0, "unknown");
}
mod cold;
