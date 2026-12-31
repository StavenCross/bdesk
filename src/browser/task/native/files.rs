//! Chrome may read a File later when the user submits a draft. Keep explicit
//! inputs in the provider workspace for the lifetime of this task.
use super::*;

const FILE: (&str, &str) = ("refused", "browser_input_file_unavailable");

pub(super) fn stage(client: &Client, params: &mut Value) -> Result<()> {
    let Some(paths) = params.get_mut("paths") else {
        return Ok(());
    };
    let paths = paths.as_array_mut().ok_or(BAD)?;
    let dir = tempfile::tempdir_in(client._private.path().join("files")).map_err(|_| FILE)?;
    for (i, path) in paths.iter_mut().enumerate() {
        let source = std::path::Path::new(path.as_str().ok_or(BAD)?);
        if !source.is_absolute() || !source.is_file() {
            return Err(FILE);
        }
        let folder = dir.path().join(i.to_string());
        fs::create_dir(&folder).map_err(|_| FILE)?;
        let dest = folder.join(source.file_name().ok_or(FILE)?);
        fs::copy(source, &dest).map_err(|_| FILE)?;
        *path = json!(dest);
    }
    let _ = dir.keep();
    Ok(())
}

// Provider filenames are never user-chosen output paths. Keep explicit
// artifacts outside the task so a final close cannot invalidate the result.
pub(super) fn capture(
    client: &mut Client,
    name: &str,
    mut params: Value,
    reference: &str,
) -> Result<Value> {
    let ext = if name == "browser_pdf_save" {
        "pdf"
    } else {
        match params.get("type").and_then(Value::as_str) {
            Some("jpeg") => "jpeg",
            Some("webp") => "webp",
            None | Some("png") => "png",
            _ => return Err(BAD),
        }
    };
    let err = ("unavailable", "browser_artifact_unavailable");
    let source = tempfile::Builder::new()
        .suffix(&format!(".{ext}"))
        .tempfile_in(client._private.path().join("files"))
        .map_err(|_| err)?;
    params["filename"] = json!(source.path());
    client.call(name, params)?;
    let size = source.as_file().metadata().map_err(|_| err)?.len();
    if size == 0 || size > 64 * 1024 * 1024 {
        return Err(err);
    }
    let target = tempfile::Builder::new()
        .prefix("bdesk-browser-")
        .suffix(&format!(".{ext}"))
        .tempfile_in(runtime()?)
        .map_err(|_| err)?;
    fs::copy(source.path(), target.path()).map_err(|_| err)?;
    client.check_after_dispatch()?;
    let (_, path) = target.keep().map_err(|_| err)?;
    Ok(json!({"ref":reference,"path":path,"bytes":size,"format":ext,"cleanup":"Remove after use."}))
}
