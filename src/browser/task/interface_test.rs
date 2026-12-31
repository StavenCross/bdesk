//! Use the real CLI / MCP transport against the disposable selected task.
//! No production sockets, paired profiles or user session variables.
use super::*;
pub(super) fn interfaces(task: Task) -> Task {
    let Some(bin) = env::var_os("BDESK_FIXTURE_CLI") else {
        return task;
    };
    let dir = tempfile::tempdir().unwrap();
    let session = Session::new("client", "Agent", "fixture").unwrap();
    let mut name = format!("chrome-{}", &session.binding[..32]);
    let root = if let Ok(id) = env::var("BDESK_FIXTURE_REVISION") {
        name.push_str(&format!(".{}", &id[..12]));
        "bdesk-release"
    } else {
        "bdesk-dev"
    };
    let folder = dir.path().join(root);
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(&folder).unwrap();
    let socket = UnixListener::bind(folder.join(name)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let reference = task.reference.clone();
    let mut holder = Some(task);
    for mode in ["cli", "compact", "expanded"] {
        let mut cmd = Command::new(&bin);
        cmd.env_clear()
            .env("HOME", dir.path())
            .env("XDG_RUNTIME_DIR", dir.path())
            .env("BDESK_SESSION_ID", "fixture")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let tool = "browser_run_code_unsafe";
        let code = json!({"code":"async page => page.title()"});
        let text = if mode == "cli" {
            cmd.args(["browser", "call", &reference, tool]);
            code.to_string()
        } else {
            cmd.arg("mcp");
            let mut args = json!({"ref":reference,"tool":tool,"arguments":code});
            let name = if mode == "compact" {
                cmd.arg("--compact");
                args["action"] = json!("call");
                "personal_browser"
            } else {
                "browser_call"
            };
            [json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":args}})].map(|v|v.to_string()).join("\n")
        };
        let mut child = cmd.spawn().unwrap();
        writeln!(child.stdin.take().unwrap(), "{text}").unwrap();
        let start = Instant::now();
        let mut stream = loop {
            if let Ok((s, _)) = socket.accept() {
                break s;
            }
            assert!(
                child.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(5),
                "missing {mode} request"
            );
            thread::sleep(Duration::from_millis(10));
        };
        assert!(!handle(&mut stream, &mut holder).unwrap());
        drop(stream);
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("BdeskChoice"),
            "{mode}"
        );
    }
    holder.unwrap()
}
