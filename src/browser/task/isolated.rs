//! A disposable provider with no extension, keyring, existing profile or public pages.
#[path = "fork_test.rs"]
mod fork;
use super::*;

fn provider(init: Option<&str>) -> Client {
    let mut cmd = Command::new("/usr/bin/node");
    cmd.env_clear().env("PATH", "/usr/bin");
    launch(cmd, init)
}

fn launch(mut cmd: Command, init: Option<&str>) -> Client {
    let home = tempfile::tempdir().unwrap();
    let headless = !cmd.get_envs().any(|(k, _)| k == "DISPLAY");
    cmd.env("HOME", home.path())
        .arg(bdesk::package::provider().unwrap())
        .args([
            "--isolated",
            "--browser",
            "chromium",
            "--timeout-settle",
            "0",
            "--snapshot-mode",
            "none",
            "--codegen",
            "none",
            "--no-webmcp",
            "--executable-path",
        ])
        .arg(env::var_os("BDESK_CHROME_FOR_TESTING").unwrap());
    if headless {
        cmd.arg("--headless");
    }
    if let Some(source) = init {
        let hook = home.path().join("lifetime.cjs");
        std::fs::write(&hook, source).unwrap();
        cmd.arg("--init-page").arg(hook);
    }
    Client::spawn(cmd, home, None).unwrap()
}

pub(super) fn form() -> Task {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/?test=1#form", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        // Redirect before the form. The final address differs from the task input.
        let (mut first, _) = listener.accept().unwrap();
        let mut request = String::new();
        BufReader::new(&first).read_line(&mut request).unwrap();
        assert!(request.starts_with("GET /?test=1 "));
        write!(first,"HTTP/1.1 302 Found\r\nLocation: /form?next=1#ready\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        drop(first);
        let (mut conn, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&conn).read_line(&mut line).unwrap();
        assert!(line.starts_with("GET /form?next=1 "));
        write!(conn,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<input aria-label='Text input'>").unwrap();
    });
    let task = Task::open(url, || Ok(provider(None))).unwrap();
    server.join().unwrap();
    task
}

// Drive changes outside the MCP client just as a human can during handback.
const HUMAN: &str = r#"
let started = false;
exports.default = ({page}) => {
    if (started) return;
    started = true;
    const fs = require('node:fs');
    const poll = setInterval(async () => {
        const path = __dirname + '/replace';
        if (!fs.existsSync(path)) return;
        clearInterval(poll);
        const other = await page.context().newPage();
        await other.goto(page.url());
        if (fs.readFileSync(path, 'utf8') === 'navigate') {
            const third = await page.context().newPage();
            await third.goto(page.url());
            await page.goto("data:text/html,%3Ch1%3EReturned%3C/h1%3E%3Cinput%20aria-label=Edit%3E");
            await page.evaluate(() => {
                document.querySelector('input').addEventListener('input', e => {
                    document.querySelector('h1').textContent = e.target.value;
                });
            });
        } else {
            await page.close();
        }
        fs.writeFileSync(__dirname + '/done', '');
    }, 20);
};"#;

#[test]
#[ignore = "disposable local Chrome for Testing"]
fn isolated_replacement() {
    let mut task = synthetic();
    human(&task, "close");
    let result = task.observe("observe", &[]);
    assert_eq!(result.err(), Some(("refused", "browser_target_changed")));
}

pub(super) fn synthetic() -> Task {
    Task::open(
        "data:text/html,Identical%3Cinput%20aria-label=Edit%3E".into(),
        || Ok(provider(Some(HUMAN))),
    )
    .unwrap()
}

pub(super) fn human(task: &Task, action: &str) {
    let path = task.provider._private.path();
    std::fs::write(path.join("action"), action).unwrap();
    std::fs::rename(path.join("action"), path.join("replace")).unwrap();
    let start = Instant::now();
    while !path.join("done").exists() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "Chrome for Testing and staged Openbox in a new Xvfb"]
fn minimized_browser_edit() {
    let (command, _desktop) = crate::workspace::isolated_commands();
    let x = |args: &[&str]| {
        let result = command("/usr/bin/timeout")
            .args(["6", "/usr/bin/xdotool"])
            .args(args)
            .stdout(Stdio::piped())
            .output()
            .unwrap();
        assert!(result.status.success(), "{args:?}");
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    let mut task = Task::open(
        "data:text/html,%3Ctitle%3EBdeskTwin%3C/title%3E%3Cinput%20aria-label=Edit%3E".into(),
        || Ok(launch(command("/usr/bin/node"), None)),
    )
    .unwrap();
    let original = x(&["search", "--sync", "--onlyvisible", "--name", "^BdeskTwin"]);
    assert_eq!(original.lines().count(), 1);
    let evaluate = |task: &mut Task, function: &str| {
        let reply = task
            .provider
            .call(
                "browser_evaluate",
                json!({"function":function,"format":"json"}),
            )
            .unwrap();
        serde_json::from_str::<Value>(page::section(&reply, "Result").unwrap()).unwrap()
    };
    assert_eq!(
        evaluate(
            &mut task,
            r#"() => {
        window.twins = [0,1].map(i => {
            const w = window.open('about:blank','copy'+i,'popup,width=480,height=320');
            w.document.title = document.title;
            w.document.body.innerHTML = document.body.innerHTML;
            return w;
        });
        return twins.length;
    }"#
        ),
        2
    );
    let start = Instant::now();
    let ids = loop {
        let ids = x(&["search", "--onlyvisible", "--name", "^BdeskTwin"]);
        if ids.lines().count() == 3 {
            break ids;
        }
        assert!(
            start.elapsed() < Duration::from_secs(4),
            "expected three visible fixture windows"
        );
        thread::sleep(Duration::from_millis(30));
    };
    let other = ids.lines().find(|v| *v != original).unwrap();
    x(&["windowminimize", "--sync", &original]);
    x(&["windowactivate", "--sync", other]);
    assert_eq!(x(&["getactivewindow"]), other);
    let minimized = || {
        let state = command("/usr/bin/xprop")
            .args(["-id", &original, "_NET_WM_STATE"])
            .stdout(Stdio::piped())
            .output()
            .unwrap();
        assert!(state.status.success());
        assert!(
            String::from_utf8(state.stdout)
                .unwrap()
                .contains("_NET_WM_STATE_HIDDEN")
        );
    };
    minimized();
    let reference = task.reference.clone();
    let mut active = Some(task);
    let (reply, end) = execute(&mut active, "tabs", &[reference], || unreachable!()).unwrap();
    assert!(!end);
    let data = reply.unwrap();
    assert_eq!(data["tabs"].as_array().unwrap().len(), 3);
    assert_eq!(data["current"], 0);
    assert!(
        data["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["title"] == "BdeskTwin")
    );
    assert!(!data.to_string().contains("data:text"));
    assert!(data.to_string().len() < 1024);
    let mut task = active.unwrap();
    let fields = task.fields().unwrap();
    let field = fields["fields"][0]["field"].as_str().unwrap();
    task.fill(field, "Edited").unwrap();
    assert_eq!(
        evaluate(
            &mut task,
            r#"() => [window,...twins].map(w=>w.document.querySelector('input').value)"#
        ),
        json!(["Edited", "", ""])
    );
    assert_eq!(x(&["getactivewindow"]), other);
    minimized();
    let visible = x(&["search", "--onlyvisible", "--name", "^BdeskTwin"]);
    assert_eq!(visible.lines().count(), 2);
    assert!(!visible.lines().any(|v| v == original));
    task.provider.shutdown().unwrap();
}

#[path = "picker_test.rs"]
mod picker;
