//! Exercise the same note workflow through CLI or a persistent MCP client.
use super::support;
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
pub struct Client<'a> {
    mcp: Option<RefCell<Mcp>>,
    id: &'a str,
    runtime: &'a Path,
    pub calls: Cell<usize>,
    pub bytes: Cell<usize>,
}
impl<'a> Client<'a> {
    pub fn new(id: &'a str, runtime: &'a Path) -> Self {
        Self {
            mcp: None,
            id,
            runtime,
            calls: Cell::new(0),
            bytes: Cell::new(0),
        }
    }
    pub fn run(&self, args: &[&str], input: &str) -> Value {
        if let Some(mcp) = &self.mcp
            && !matches!(args[1], "stop" | "handback")
        {
            self.calls.set(self.calls.get() + 1);
            return mcp.borrow_mut().invoke(args, input, &self.bytes);
        }
        let mut child = Command::new(support::BIN)
            .args(args)
            .env("XDG_RUNTIME_DIR", self.runtime)
            .env("HERMES_SESSION_ID", self.id)
            .env("HERMES_PROFILE_NAME", "fixture")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        self.calls.set(self.calls.get() + 1);
        self.bytes.set(self.bytes.get() + out.stdout.len());
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    }
    pub fn ok(&self, args: &[&str], input: &str) -> Value {
        let reply = self.run(args, input);
        assert_eq!(
            reply["status"], "verified",
            "{} failed {}",
            args[1], reply["code"]
        );
        reply["data"].clone()
    }
}
pub fn note(target: &str, file: &std::path::Path, fact: &str, ok: impl Fn(&[&str], &str) -> Value) {
    let ready = ok(&[target, "observe"], "");
    let typed = ok(&[target, "type", ready["ref"].as_str().unwrap()], fact);
    ok(&[target, "save", typed["ref"].as_str().unwrap()], "");
    let ready = ok(&[target, "observe"], "");
    ok(&[target, "close", ready["ref"].as_str().unwrap()], "");
    let fresh = ok(&[target, "reopen"], "");
    assert!(std::fs::read(file).unwrap() == "Example Domain — documentation\n".as_bytes());
    let edited = ok(
        &[target, "append", fresh["ref"].as_str().unwrap()],
        "Résumé ✓🚀",
    );
    ok(&[target, "save", edited["ref"].as_str().unwrap()], "");
    assert_eq!(
        std::fs::read_to_string(file).unwrap(),
        "Example Domain — documentation\nRésumé ✓🚀\n"
    );
    let fresh = ok(&[target, "observe"], "");
    ok(&[target, "close", fresh["ref"].as_str().unwrap()], "");
    ok(&[target, "release"], "");
}

use serde_json::json;
use std::{
    io::{BufRead, BufReader},
    process::{Child, ChildStdout},
};

impl<'a> Client<'a> {
    pub fn notes(id: &'a str, runtime: &'a Path) -> Self {
        let mut client = Self::new(id, runtime);
        match std::env::var("BDESK_NOTE_TRANSPORT").as_deref() {
            Ok("mcp") => client.mcp = Some(RefCell::new(Mcp::start(id, runtime))),
            Ok("cli") | Err(std::env::VarError::NotPresent) => {}
            _ => panic!("unknown note transport"),
        }
        client
    }
    // Operator commands stay outside MCP. A live adapter cannot retain its
    // earlier authority or observation after the operator hands control back.
    pub fn interrupt(&self, target: &str, first: &str) {
        let personal = target == "personal";
        if personal {
            assert_eq!(self.ok(&[target, "status"], "")["indicator"], "shown");
        }
        if personal {
            support::personal_stop(self.runtime);
        } else {
            self.ok(&[target, "stop"], "");
        }
        assert_eq!(
            self.run(&[target, "type", first], "wrong")["code"],
            "stopped"
        );
        if personal {
            std::thread::sleep(std::time::Duration::from_millis(70));
            assert_eq!(self.ok(&[target, "status"], "")["indicator"], "hidden");
        }
        self.ok(&[target, "handback"], "");
        self.ok(&[target, "checkout"], "");
        assert_eq!(
            self.run(&[target, "type", first], "wrong")["code"],
            "observe_again"
        );
    }
    pub fn transport(&self) -> &'static str {
        if self.mcp.is_some() { "mcp" } else { "cli" }
    }
}

struct Mcp {
    child: Child,
    reader: BufReader<ChildStdout>,
    next: u64,
    tools: Value,
}
impl Mcp {
    fn start(id: &str, runtime: &Path) -> Self {
        let mut child = Command::new(support::BIN)
            .arg("mcp")
            .env("XDG_RUNTIME_DIR", runtime)
            .env("HERMES_SESSION_ID", id)
            .env("HERMES_PROFILE_NAME", "fixture")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        let mut rpc = Self {
            child,
            reader,
            next: 0,
            tools: Value::Null,
        };
        let (init,_) = rpc.request("initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"notes","version":"1"}}));
        assert_eq!(init["serverInfo"]["name"], "bdesk");
        writeln!(
            rpc.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        rpc.tools = rpc.request("tools/list", json!({})).0["tools"].take();
        rpc
    }
    fn request(&mut self, method: &str, params: Value) -> (Value, usize) {
        self.next += 1;
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":self.next,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        let bytes = self.reader.read_line(&mut line).unwrap();
        let mut response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], self.next);
        assert!(response.get("error").is_none(), "{method} rejected");
        (response["result"].take(), bytes)
    }
    fn invoke(&mut self, args: &[&str], input: &str, bytes: &Cell<usize>) -> Value {
        let name = format!("{}_{}", args[0], args[1].replace('-', "_"));
        assert!(
            self.tools
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == name),
            "missing {name}"
        );
        let arguments = match args {
            ["browser", "open"] => json!({"url":input}),
            ["browser", "read", r, cursor] => json!({"ref":r,"cursor":cursor}),
            [_, "new" | "new-x11", path] => json!({"path":path}),
            [_, "type" | "append", r] => json!({"ref":r,"text":input}),
            ["personal", "key", r] => json!({"ref":r,"letter":input}),
            ["personal", "drag", r, range] => json!({"ref":r,"range":range}),
            ["personal", "click", r, offset] => json!({"ref":r,"offset":offset}),
            [_, _, r] => json!({"ref":r}),
            [_, _] => json!({}),
            _ => panic!("unexpected note operation"),
        };
        let (reply, n) = self.request("tools/call", json!({"name":name,"arguments":arguments}));
        bytes.set(bytes.get() + n);
        let content = reply["content"].as_array().unwrap();
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "text");
        let result: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(reply["isError"], result["status"] != "verified");
        result
    }
}
impl Drop for Mcp {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

// Exercise the foreground test client's exact MCP names and argument shapes
// without activating a desktop or opening a window on the host.
#[test]
fn foreground_note_tools_require_a_running_service() {
    let root = tempfile::tempdir().unwrap();
    let mut rpc = Mcp::start("fixture", root.path());
    let bytes = Cell::new(0);
    for (args, input) in [
        (vec!["personal", "new-x11", "/fixture.txt"], ""),
        (vec!["personal", "key", "ref"], "x"),
        (vec!["personal", "click", "ref", "10,8"], ""),
        (vec!["personal", "drag", "ref", "10,8:75,8"], ""),
    ] {
        let reply = rpc.invoke(&args, input, &bytes);
        assert_eq!(reply["code"], "personal_service_unavailable");
    }
}
