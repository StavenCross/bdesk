//! Only Bdesk-generated artifacts in the caller's runtime may be discarded.
use super::*;

#[test]
fn lost_artifacts_are_removed_only_after_failed_delivery() {
    let runtime = tempfile::tempdir().unwrap();
    let saved = tempfile::NamedTempFile::new_in(runtime.path()).unwrap();
    let capture = tempfile::Builder::new()
        .prefix("bdesk-browser-")
        .tempfile_in(runtime.path())
        .unwrap();
    for file in [&saved, &capture] {
        let reply = json!({"data":{"path":file.path()}});
        discard_at(&reply, runtime.path());
    }
    assert!(saved.path().exists());
    assert!(!capture.path().exists());
}

pub(crate) fn discard_artifact(reply: &Value) {
    if let Ok(dir) = runtime() {
        discard_at(reply, &dir);
    }
}
fn discard_at(reply: &Value, dir: &std::path::Path) {
    if let Some(path) = reply["data"]["path"].as_str().map(std::path::Path::new)
        && path.parent() == Some(dir)
        && path
            .file_name()
            .is_some_and(|s| s.as_encoded_bytes().starts_with(b"bdesk-browser-"))
    {
        let _ = fs::remove_file(path);
    }
}
