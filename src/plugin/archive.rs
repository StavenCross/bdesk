//! Flat archives only. Never delegate path resolution, permissions or scripts to an archive.
use super::*;
use rustix::fs::{CWD, RenameFlags, renameat_with};
use sha2::{Digest, Sha256};
use std::{
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
const MAX: u64 = 64 * 1024 * 1024;
const BAD_ARCHIVE: Failure = ("refused", "invalid_plugin_archive");
const UNMANAGED: Failure = ("refused", "plugin_unmanaged_or_modified");

fn extract(file: &str, dir: &Path) -> Result<()> {
    let source = fs::File::open(file).map_err(|_| IO)?;
    let meta = source.metadata().map_err(|_| IO)?;
    if !meta.is_file() || meta.len() > MAX + 1024 * 1024 {
        return Err(BAD_ARCHIVE);
    }
    let mut stream = flate2::read::GzDecoder::new(source).take(MAX + 1024 * 1024);
    let mut archive = tar::Archive::new(&mut stream);
    let mut left = MAX;
    for (i, item) in archive
        .entries()
        .map_err(|_| BAD_ARCHIVE)?
        .raw(true)
        .enumerate()
    {
        let mut item = item.map_err(|_| BAD_ARCHIVE)?;
        let name = item.path_bytes();
        if i >= 64
            || !item.header().entry_type().is_file()
            || name.is_empty()
            || name.len() > 100
            || !name[0].is_ascii_alphanumeric()
            || !name
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(b))
        {
            return Err(BAD_ARCHIVE);
        }
        let path = dir.join(std::str::from_utf8(&name).map_err(|_| BAD_ARCHIVE)?);
        let size = item.size();
        left = left.checked_sub(size).ok_or(BAD_ARCHIVE)?;
        let mode = if item.header().mode().map_err(|_| BAD_ARCHIVE)? & 0o111 != 0 {
            0o700
        } else {
            0o600
        };
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(path)
            .map_err(|_| BAD_ARCHIVE)?;
        if std::io::copy(&mut item, &mut output).map_err(|_| BAD_ARCHIVE)? != size {
            return Err(BAD_ARCHIVE);
        }
    }
    // Read through the gzip trailer so truncation cannot pass as success.
    let mut tail = Vec::new();
    stream.read_to_end(&mut tail).map_err(|_| BAD_ARCHIVE)?;
    if stream.limit() == 0 || tail.iter().any(|b| *b != 0) {
        return Err(BAD_ARCHIVE);
    }
    Ok(())
}

// Removal belongs only to this exact directory with its original, flat contents.
fn receipt(dir: &Path) -> Result<Vec<u8>> {
    let meta = dir.symlink_metadata().map_err(|_| UNMANAGED)?;
    if !meta.is_dir() {
        return Err(UNMANAGED);
    }
    let mut files = BTreeMap::new();
    let mut left = MAX;
    for item in fs::read_dir(dir).map_err(|_| IO)? {
        let item = item.map_err(|_| IO)?;
        if item.file_name() == ".bdesk-managed" {
            continue;
        }
        let meta = item.metadata().map_err(|_| IO)?;
        if !meta.is_file() || files.len() >= 64 {
            return Err(UNMANAGED);
        }
        left = left.checked_sub(meta.len()).ok_or(UNMANAGED)?;
        let mut hash = Sha256::new();
        std::io::copy(&mut fs::File::open(item.path()).map_err(|_| IO)?, &mut hash)
            .map_err(|_| IO)?;
        files.insert(
            item.file_name().into_string().map_err(|_| UNMANAGED)?,
            format!("{:x}", hash.finalize()),
        );
    }
    serde_json::to_vec(&(meta.dev(), meta.ino(), files)).map_err(|_| IO)
}

impl Catalog {
    pub(super) fn install(&self, file: &str) -> Result<Value> {
        fs::create_dir_all(&self.root).map_err(|_| IO)?;
        let stage = tempfile::tempdir_in(&self.root).map_err(|_| IO)?;
        extract(file, stage.path())?;
        let spec = Self::validate_dir(stage.path())?;
        let id = &spec.id;
        let dest = self.root.join(id);
        let record = stage.path().join(".bdesk-managed");
        let conflict = ("refused", "plugin_already_installed");
        if dest.symlink_metadata().is_ok() || self.settings.join(id).symlink_metadata().is_ok() {
            return Err(conflict);
        }
        // Publish the directory and its ownership evidence in a single rename.
        let original = receipt(stage.path())?;
        fs::write(record, original).map_err(|_| IO)?;
        renameat_with(CWD, stage.path(), CWD, &dest, RenameFlags::NOREPLACE)
            .map_err(|_| conflict)?;
        Ok(json!({"id":id,"version":spec.version,"enabled":false}))
    }
    pub(super) fn remove(&self, id: &str) -> Result<Value> {
        plugin_id(id)?;
        let dir = self.root.join(id);
        let record = dir.join(".bdesk-managed");
        if !record
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64)
            || fs::read(&record).map_err(|_| IO)? != receipt(&dir)?
        {
            return Err(UNMANAGED);
        }
        self.toggle(id, false)?;
        let retired = tempfile::tempdir_in(&self.root).map_err(|_| IO)?;
        fs::rename(dir, retired.path().join("plugin")).map_err(|_| IO)?;
        retired.close().map_err(|_| IO)?;

        Ok(json!({"id":id,"removed":true}))
    }
}
