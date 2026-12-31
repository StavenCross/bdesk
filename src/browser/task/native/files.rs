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
