//! One provider per task. Reuse the same client for every action on a selected tab.
mod delivery;
pub(crate) use delivery::discard_artifact;
mod commands;
mod discovery;
pub(super) mod native;
mod summary;
mod tabs;
mod worker;
pub use commands::cli;
use commands::{path, validate};
pub use worker::serve;
#[cfg(test)]
mod disconnect;
#[cfg(test)]
mod document;
#[cfg(test)]
mod isolated;
mod private;
#[cfg(test)]
mod shared_test;
pub(crate) use private::{Private, invoke_private};
mod fields;
mod probe;
use super::{Client, LOST, Result, page};
use crate::workspace::service::{caller_present, runtime, secure};
use bdesk::checkout::{Session, nonce};
pub(super) use probe::probe;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const BAD: (&str, &str) = ("refused", "invalid_command");
const OFF: (&str, &str) = ("unavailable", "browser_task_unavailable");
const STALE: (&str, &str) = ("refused", "stale_browser_task");
struct Task {
    provider: Client,
    shared: bool,
    reference: String,
    fields: Vec<fields::Field>,
}
impl Task {
    fn open(url: String, connect: impl FnOnce() -> Result<Client>) -> Result<Self> {
        page::validate(&url)?;
        let provider = connect()?;
        let mut task = Self {
            provider,
            shared: false,
            reference: String::new(),
            fields: vec![],
        };
        // Listing the initial tab can create it. Preserve a refusal only
        // when no provider request was issued on behalf of this task.
        let before = task.provider.sequence;
        task.initial(Some("about:blank"))
            .and_then(|_| task.dispatch_navigation(&url))
            .map_err(|e| {
                if e.0 != "unknown" && task.provider.sequence != before {
                    ("unknown", "browser_open_interrupted")
                } else {
                    e
                }
            })?;
        Ok(task)
    }
    fn attach(url: Option<&str>, connect: impl FnOnce() -> Result<Client>) -> Result<Self> {
        let mut task = Self {
            provider: connect()?,
            shared: true,
            reference: nonce().map_err(|_| OFF)?,
            fields: vec![],
        };
        // Check the picker result once. Subsequent navigation stays in this task.
        task.initial(url)?;
        Ok(task)
    }
    fn tabs(&mut self) -> Result<Value> {
        self.provider.call("browser_tabs", json!({"action":"list"}))
    }
    fn initial(&mut self, expected: Option<&str>) -> Result<()> {
        if !page::single(&self.tabs()?, expected) {
            return Err(("refused", "browser_target_changed"));
        }
        Ok(())
    }
    fn navigate(&mut self, url: &str) -> Result<Value> {
        self.verify()?;
        self.dispatch_navigation(url)
    }
    fn dispatch_navigation(&mut self, url: &str) -> Result<Value> {
        let reference = nonce().map_err(|_| OFF)?;
        self.reference.clear();
        self.fields.clear();
        self.provider.call("browser_navigate", json!({"url":url}))?;
        self.reference = reference;
        Ok(json!({"ref":self.reference,"observation_required":true}))
    }
    fn observe(&mut self, op: &str, args: &[String]) -> Result<Value> {
        self.verify()?;
        let mut data = if op == "links" {
            let cursor = args.get(1).map_or("start", String::as_str);
            super::links::inspect(&mut self.provider, &self.reference, cursor)?
        } else {
            let page = self.provider.call("browser_snapshot", json!({"depth":8}))?;
            match op {
                "read" => page::read(&page, &self.reference, &args[1])?,
                "observe" => page::summary(&page)?,
                _ => return Err(BAD),
            }
        };
        data["ref"] = json!(self.reference);
        Ok(data)
    }
    fn close(&mut self) -> Result<Value> {
        self.verify()?;
        self.provider
            .call("browser_tabs", json!({"action":"close"}))?;
        self.provider.shutdown()?;
        Ok(json!({"close_acknowledged":true}))
    }
}
fn line(socket: &UnixStream) -> Result<Value> {
    // A bounded summary can accompany an existing 12 KiB action result.
    read_message(socket, 32768)
}
fn read_message(socket: &UnixStream, limit: u64) -> Result<Value> {
    let mut line = Vec::new();
    BufReader::new(socket)
        .take(limit)
        .read_until(b'\n', &mut line)
        .map_err(|_| LOST)?;
    if line.last() != Some(&b'\n') {
        return Err(LOST);
    }
    serde_json::from_slice(&line).map_err(|_| LOST)
}
pub fn invoke(op: &str, args: &[&str]) -> Result<Value> {
    let path = path()?;
    validate(op, args)?;
    let mut socket = match UnixStream::connect(&path) {
        Ok(s) => s,
        Err(_) if commands::starts_connection(op) => {
            let mut process = worker::launch(&path)?
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| OFF)?;
            // A persistent MCP caller can outlive many workers. Collect this
            // child even when the client disconnects or startup times out.
            let worker = thread::spawn(move || process.wait());
            let start = Instant::now();
            loop {
                if let Ok(socket) = UnixStream::connect(&path) {
                    break socket;
                }
                if start.elapsed() > Duration::from_secs(2) || worker.is_finished() {
                    return Err(OFF);
                }
                thread::sleep(Duration::from_millis(15))
            }
        }
        Err(_) => return Err(STALE),
    };
    secure(&socket)?;
    socket
        .set_read_timeout(Some(Duration::from_secs(100)))
        .map_err(|_| OFF)?;
    let message = json!([op, args]).to_string();
    if message.len() >= 16384 {
        return Err(BAD);
    }
    writeln!(socket, "{message}").map_err(|_| LOST)?;
    line(&socket)
}
fn handle(socket: &mut UnixStream, task: &mut Option<Task>) -> Result<bool> {
    secure(socket)?;
    socket
        .set_read_timeout(Some(Duration::from_secs(1)))
        .map_err(|_| OFF)?;
    let (op, args): (String, Vec<String>) =
        serde_json::from_value(read_message(socket, 16384)?).map_err(|_| BAD)?;
    if !caller_present(socket) {
        return Err(LOST);
    }
    let (result, end) = execute(task, &op, &args, || {
        if op == "attach" {
            Client::picker()
        } else {
            discovery::personal(&op, &args)
        }
    })?;
    // Losing a local reader is independent of losing the provider. Preserve
    // terminal results and retire any effect whose success went unheard.
    let read_only = matches!(
        op.as_str(),
        "observe" | "read" | "links" | "fields" | "tabs" | "tools" | "describe"
    ) || (op == "call" && args.get(1).is_some_and(|name| native::reading(name)));
    let effect = result.is_ok() && !read_only;
    let response = crate::reply(result);
    let lost = writeln!(socket, "{response}").is_err();
    if lost && op == "call" {
        discard_artifact(&response);
    }
    Ok(end || (lost && effect))
}
fn execute(
    task: &mut Option<Task>,
    op: &str,
    args: &[String],
    connect: impl FnOnce() -> Result<Client>,
) -> Result<(Result<Value>, bool)> {
    validate(op, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
    let arg = args.first().map_or("", String::as_str);
    let mut end = false;
    let start = Instant::now();
    let mut result = match task {
        None if matches!(op, "windows" | "reload_extension") => {
            end = true;
            connect().and_then(|client| discovery::request(client, op))
        }
        None if matches!(op, "open" | "attach" | "select") => match if op == "select" {
            Task::attach(None, connect)
        } else if op == "attach" {
            Task::attach(args.first().map(String::as_str), connect)
        } else {
            Task::open(arg.to_owned(), connect)
        } {
            Ok(t) => {
                let reference = t.reference.clone();
                *task = Some(t);
                Ok(
                    json!({"ref":reference,"observation_required":true,"guide_search":crate::guide::SEARCH}),
                )
            }
            Err(e) => {
                end = true;
                Err(e)
            }
        },
        Some(_) if commands::starts_connection(op) => Err(("refused", "browser_busy")),
        Some(t) if t.reference == arg && op == "tabs" => t
            .verify()
            .and_then(|_| t.tabs())
            .and_then(|reply| tabs::list(&reply, arg, args.get(1).map_or("start", String::as_str))),
        Some(t) if t.reference == arg && matches!(op, "tools" | "describe" | "call") => {
            t.native(op, &args[1..])
        }
        Some(t) if t.reference == arg && op == "fields" => t.fields(),
        Some(t) if t.reference == arg && op == "fill" => t.fill(&args[1], &args[2]),
        Some(t) if t.reference == arg && op == "new_tab" => t.new_tab(&args[1]),
        Some(t) if t.reference == arg && op == "navigate" => t.navigate(&args[1]),
        Some(t) if t.reference == arg && matches!(op, "observe" | "read" | "links") => {
            t.observe(op, args)
        }
        Some(t) if t.reference == arg && op == "close" && t.shared => {
            end = true;
            t.provider.shutdown().map(|_| json!({"detached":true}))
        }
        Some(t) if t.reference == arg && op == "close" => {
            end = true;
            t.close()
        }
        _ => Err(STALE),
    };
    if let (Ok(data), Some(t)) = (&mut result, task.as_mut()) {
        end |= t.attach_summary(op, args, data, start);
    }
    // A tool error can have an uncertain effect without losing the connection.
    // Retain staged files and let the caller inspect the same page, never replay.
    if matches!(
        result,
        Err(("unknown", _) | (_, "browser_target_changed" | "browser_tab_crashed"))
    ) && !matches!(result, Err(("unknown", "browser_action_unconfirmed")))
    {
        end = true;
    }
    Ok((result, end))
}
