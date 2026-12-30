//! Loopback pages for the human navigation fixture.
use super::*;
pub(in crate::browser::task::isolated) fn pages(handoff: bool) -> (String, thread::JoinHandle<()>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let target = format!("http://{}/", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let mut placed = false;
        for stream in listener.incoming() {
            let mut conn = stream.unwrap();
            // An idle preconnection must not block the real navigation behind it.
            conn.set_read_timeout(Some(Duration::from_millis(500)))
                .unwrap();
            let mut line = String::new();
            match BufReader::new(&conn).read_line(&mut line) {
                Ok(0) => continue,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                result => result.unwrap(),
            };
            if !placed && line.starts_with("GET / ") {
                write!(conn,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>BdeskPlaced</title>").unwrap();
                if !handoff {
                    break;
                }
                placed = true;
            } else if placed && line.starts_with("GET /returned ") {
                write!(conn, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>BdeskReturned</title><h1>Resumed</h1>").unwrap();
                break;
            } else {
                let _ = write!(conn, "HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n");
            }
        }
    });
    (target, server)
}

// Quit the disposable browser normally while attached. A new browser using the
// same directory and URL still needs a new chooser selection.
pub(super) fn restart(
    launch: &mut Command,
    pick: impl Fn(u32) -> Task,
    x: impl Fn(&[&str]) -> String,
) -> String {
    let mut child = launch.spawn().unwrap();
    let window = x(&[
        "search",
        "--onlyvisible",
        "--sync",
        "--name",
        "^BdeskChoice",
    ]);
    let mut task = pick(child.id());
    let reference = task.reference.clone();
    assert_eq!(task.fields().unwrap()["fields"][0]["label"], "Original");
    x(&["windowactivate", "--sync", &window, "key", "ctrl+shift+w"]);
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "Chrome did not quit"
        );
        thread::sleep(Duration::from_millis(50));
    }
    let before = task.provider.sequence;
    let mut task = Some(task);
    let (result, end) = execute(
        &mut task,
        "observe",
        std::slice::from_ref(&reference),
        || unreachable!(),
    )
    .unwrap();
    assert_eq!(task.unwrap().provider.sequence, before);
    assert_eq!(result.unwrap_err(), ("refused", "browser_target_changed"));
    assert!(end);
    reference
}

pub(super) fn enable_accessibility(command: impl Fn(&str) -> Command) {
    let property = "IsEnabled";
    assert!(
        command("/usr/bin/busctl")
            .args([
                "--user",
                "set-property",
                "org.a11y.Bus",
                "/org/a11y/bus",
                "org.a11y.Status",
                property,
                "b",
                "true"
            ])
            .status()
            .unwrap()
            .success(),
        "{property}"
    );
}

// Both providers remain attached while the first opens its sibling.
pub(super) fn edit_both(task: &mut Task, mut peer: Option<Task>) -> Option<Task> {
    let edit = |client: &mut Task, labels: &[&str], value: &str| {
        let fields = client.fields().unwrap();
        let label = fields["fields"][0]["label"].as_str().unwrap();
        assert!(labels.contains(&label));
        client
            .fill(fields["fields"][0]["field"].as_str().unwrap(), value)
            .unwrap();
    };
    edit(task, &["Original"], "Edited");
    if let Some(other) = peer.as_mut() {
        assert_ne!(other.reference, task.reference);
        edit(other, &["CopyA", "CopyB"], "Separate");
    }
    let result = task.provider.call("browser_evaluate",json!({"function":"() => document.querySelector('input').value === 'Edited'","format":"json"})).unwrap();
    assert_eq!(page::section(&result, "Result"), Some("true"));
    peer
}

pub(super) fn verify_peer(mut peer: Task) {
    let result = peer.provider.call("browser_evaluate",json!({"function":"() => document.querySelector('input').value === 'Separate'","format":"json"})).unwrap();
    assert_eq!(page::section(&result, "Result"), Some("true"));
    let reference = peer.reference.clone();
    let (reply, end) = execute(&mut Some(peer), "close", &[reference], || unreachable!()).unwrap();
    assert!(end);
    assert_eq!(reply.unwrap()["detached"], true);
}
