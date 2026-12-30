//! Drop just the local caller. The provider and its paired tab stay connected.
use super::*;

pub(super) fn abandon(task: &mut Option<Task>, op: &str, args: &[&str]) -> Result<bool> {
    let (mut client, mut worker) = UnixStream::pair().unwrap();
    writeln!(client, "{}", json!([op, args])).unwrap();
    client.shutdown(std::net::Shutdown::Read).unwrap();
    handle(&mut worker, task)
}

#[test]
#[ignore = "paired disposable public pages only"]
fn paired_lost_observation_does_not_retire_the_worker() {
    let mut task =
        Some(Task::open("https://example.com/".into(), || Client::connect(true)).unwrap());
    let reference = task.as_ref().unwrap().reference.clone();
    let read = abandon(&mut task, "observe", &[&reference]);
    let (mut client, mut worker) = UnixStream::pair().unwrap();
    writeln!(client, "{}", json!(["observe", [reference]])).unwrap();
    let end = handle(&mut worker, &mut task).unwrap();
    let fresh = line(&client).unwrap();
    let navigation = abandon(&mut task, "navigate", &[&reference, "https://example.org/"]);
    // Retire the disposable fixture through the test-only connection.
    let mut fixture = task.unwrap();
    let changed = fixture.reference != reference;
    fixture.close().unwrap();
    assert_eq!(read, Ok(false));
    assert!(!end);
    assert_eq!(fresh["data"]["title"], "Example Domain");
    assert_eq!(navigation, Ok(true));
    assert!(changed);
}

// A complete command can still be waiting on a busy worker when the caller exits.
#[test]
#[ignore = "paired disposable public pages only"]
fn paired_lost_observation_abandoned_navigation() {
    let mut task =
        Some(Task::open("https://example.com/".into(), || Client::connect(true)).unwrap());
    let active = task.as_ref().unwrap();
    let reference = active.reference.clone();
    let sequence = active.provider.sequence;
    let (mut client, mut worker) = UnixStream::pair().unwrap();
    writeln!(
        client,
        "{}",
        json!(["navigate", [reference, "https://example.org/"]])
    )
    .unwrap();
    drop(client);
    let result = handle(&mut worker, &mut task);
    let active = task.as_ref().unwrap();
    let untouched = active.provider.sequence == sequence && active.reference == reference;
    // A half-close still permits ordinary observation and a response.
    let (mut reader, mut worker) = UnixStream::pair().unwrap();
    writeln!(reader, "{}", json!(["observe", [reference]])).unwrap();
    reader.shutdown(std::net::Shutdown::Write).unwrap();
    let observation = handle(&mut worker, &mut task);
    let reply = line(&reader).unwrap();
    task.unwrap().close().unwrap();
    assert!(untouched, "abandoned request reached Chrome");
    assert_eq!(result, Err(LOST));
    assert_eq!(observation, Ok(false));
    assert_eq!(reply["data"]["title"], "Example Domain");
}
