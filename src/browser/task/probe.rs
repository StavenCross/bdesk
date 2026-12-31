//! Check the actual task path. Never close a known replacement tab or
//! treat a failure after navigation as a refusal before dispatch.
use super::*;

pub(in crate::browser) fn probe(client: Client) -> Result<Value> {
    let mut task = Task::open("https://example.com/".into(), || Ok(client))?;
    finish(&mut task)
}

pub(super) fn finish(task: &mut Task) -> Result<Value> {
    let interrupted = ("unknown", "probe_interrupted");
    let observed = task.observe("observe", &[]).map_err(|_| interrupted)?;
    if observed["title"] != "Example Domain"
        || !observed["links"]
            .as_array()
            .is_some_and(|v| v.iter().any(|l| l == "Learn more"))
    {
        return Err(("unknown", "page_unverified"));
    }
    task.close().map_err(|_| interrupted)?;
    Ok(json!({"page_verified":true,"provider_closed":true}))
}

#[test]
#[ignore = "authorized disposable paired Chrome group on Example Domain"]
fn no_automatic_snapshot_files() {
    let mut task = Task::open("https://example.com/".into(), || Client::connect(true)).unwrap();
    let dir = task.provider._private.path().to_owned();
    let empty = || {
        fs::read_dir(&dir)
            .unwrap()
            .all(|e| e.unwrap().path() == dir.join("files"))
            && fs::read_dir(dir.join("files")).unwrap().next().is_none()
    };
    let after_navigation = empty();
    task.verify().unwrap();
    task.provider
        .call(
            "browser_evaluate",
            json!({"function":"() => { console.info('fixture'); console.error('synthetic failure'); return true; }"}),
        )
        .unwrap();
    let observed = task.observe("observe", &[]).unwrap();
    let after_read = empty();
    task.close().unwrap();
    // Simulate skipped directory cleanup independently of Chrome teardown.
    // An empty directory is safe to remove without opening any files.
    task.provider._private.disable_cleanup(true);
    drop(task);
    assert!(empty());
    fs::remove_dir(dir.join("files")).unwrap();
    fs::remove_dir(dir).unwrap();
    assert_eq!(observed["title"], "Example Domain");
    assert_eq!(observed["model_images"], 0);
    assert!(after_navigation && after_read);
}
