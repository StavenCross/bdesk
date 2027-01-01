//! Lock the private directory, then merge the latest version and atomically replace just one file.
use super::*;
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
};
const LIMIT: usize = 1024 * 1024;
const PENDING: &str = ".bdesk-map.pending";
const SUFFIX: &str = ".bdesk-map.json.gz";
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Map {
    version: u8,
    pub items: Vec<Item>,
    full: bool,
}
pub(super) fn path(p: &Path, id: &str) -> Result<PathBuf> {
    if id.len() > 120
        || !id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(BAD);
    }
    Ok(p.join(format!("{id}{SUFFIX}")))
}
fn regular(p: &Path) -> bool {
    p.symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.nlink() == 1)
}
pub(super) fn exists(p: &Path, id: &str) -> bool {
    path(p, id).is_ok_and(|f| regular(&f))
}
pub(super) fn enabled(p: &Path) -> bool {
    p.symlink_metadata()
        .is_ok_and(|m| m.is_dir() && m.mode() & 0o077 == 0)
        && regular(&p.join(".enabled"))
}
fn lock(p: &Path, auto: bool) -> Result<File> {
    if !auto {
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(p)
            .map_err(|_| IO)?;
    }
    let dir = File::options()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::DIRECTORY).bits() as i32)
        .open(p)
        .map_err(|_| IO)?;
    dir.try_lock().map_err(|_| ("unavailable", "map_busy"))?;
    if dir.metadata().map_err(|_| IO)?.mode() & 0o077 != 0 {
        return Err(IO);
    }
    Ok(dir)
}
pub(super) fn read(p: &Path, id: &str) -> Result<Map> {
    let f = path(p, id)?;
    if f.symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(Map {
            version: 1,
            ..Default::default()
        });
    }
    if !regular(&f) {
        return Err(IO);
    }
    let input = File::options()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(&f)
        .map_err(|_| IO)?;
    let meta = input.metadata().map_err(|_| IO)?;
    if meta.mode() & 0o077 != 0 || meta.len() > LIMIT as u64 + 4096 {
        return Err(IO);
    }
    let mut buf = Vec::new();
    MultiGzDecoder::new(input)
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|_| IO)?;
    if buf.len() > LIMIT {
        return Err(IO);
    }
    let m: Map = serde_json::from_slice(&buf).map_err(|_| IO)?;
    if m.version != 1 || m.items.iter().any(|i| !project::valid(i)) {
        return Err(IO);
    }
    Ok(m)
}
pub(super) fn learn(p: &Path, id: &str, rows: &[Item]) -> Result<()> {
    if rows.is_empty() || !enabled(p) {
        return Ok(());
    }
    let _guard = lock(p, true)?;
    if !enabled(p) {
        return Ok(());
    }
    let mut m = read(p, id)?;
    let mut size = serde_json::to_vec(&m).map_err(|_| IO)?.len();
    let mut dirty = false;
    for row in rows {
        if !project::valid(row) {
            continue;
        }
        let pos = m.items.iter().position(|v| {
            (v.surface.as_str(), &v.parent, &v.role, &v.label, &v.locale)
                == (
                    row.surface.as_str(),
                    &row.parent,
                    &row.role,
                    &row.label,
                    &row.locale,
                )
        });
        let mut next = row.clone();
        let old = if let Some(i) = pos {
            let prev = &m.items[i];
            if next.actions.is_empty() {
                next.actions.clone_from(&prev.actions)
            }
            if next.shortcut.is_none() {
                next.shortcut.clone_from(&prev.shortcut);
            }
            if prev == &next {
                continue;
            }
            serde_json::to_vec(prev).map_err(|_| IO)?.len() + 1
        } else {
            0
        };
        let bytes = size - old + serde_json::to_vec(&next).map_err(|_| IO)?.len() + 1;
        if bytes > LIMIT {
            dirty |= !m.full;
            m.full = true;
            continue;
        }
        if let Some(i) = pos {
            m.items[i] = next
        } else {
            m.items.push(next)
        }
        dirty = true;
        size = bytes;
    }
    if !dirty {
        return Ok(());
    }
    // One reserved staging name per app under the directory lock. A process
    // exit can leave this file behind, so both clear paths include it.
    let pending = p.join(format!("{id}{PENDING}"));
    if regular(&pending) {
        fs::remove_file(&pending).map_err(|_| IO)?;
    }
    let mut tmp = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&pending)
        .map_err(|_| IO)?;
    let mut enc = GzEncoder::new(&mut tmp, Compression::fast());
    enc.write_all(&serde_json::to_vec(&m).map_err(|_| IO)?)
        .map_err(|_| IO)?;
    enc.finish().map_err(|_| IO)?;
    fs::rename(pending, path(p, id)?).map_err(|_| IO)?;
    Ok(())
}
fn ids(p: &Path, include_pending: bool) -> Result<Vec<String>> {
    let mut out = std::collections::BTreeSet::new();
    for entry in fs::read_dir(p).map_err(|_| IO)? {
        let file = entry.map_err(|_| IO)?.file_name();
        if let Some(id) = file.to_str().and_then(|n| {
            n.strip_suffix(SUFFIX)
                .or_else(|| n.strip_suffix(PENDING).filter(|_| include_pending))
        }) && path(p, id).is_ok()
        {
            out.insert(id.to_string());
        }
    }
    Ok(out.into_iter().collect())
}
fn clear(p: &Path, id: &str) -> Result<()> {
    let mut removed = false;
    let mut failed = false;
    for f in [path(p, id)?, p.join(format!("{id}{PENDING}"))] {
        if f.symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            continue;
        }
        if regular(&f) && fs::remove_file(f).is_ok() {
            removed = true
        } else {
            failed = true
        }
    }
    (removed && !failed).then_some(()).ok_or(IO)
}
fn page(mut data: Value, offset: usize, rows: impl Iterator<Item = Value>) -> Value {
    data["items"] = json!([]);
    for row in rows.skip(offset) {
        let n = data["items"].as_array().unwrap().len();
        if n == 12 || data.to_string().len() + row.to_string().len() > 1980 {
            data["next_offset"] = json!(offset + n);
            break;
        }
        data["items"].as_array_mut().unwrap().push(row)
    }
    data
}
pub(super) fn request(p: &Path, req: Request) -> Result<Value> {
    let _guard = lock(p, false)?;
    let on = enabled(p);
    let marker = p.join(".enabled");
    match req {
        Request::Enable {} | Request::Disable {} => {
            let enable = matches!(req, Request::Enable {});
            if enable && !on {
                File::options()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(marker)
                    .map_err(|_| IO)?;
            } else if !enable && on {
                fs::remove_file(marker).map_err(|_| IO)?;
            }
            Ok(json!({"enabled":enable}))
        }
        Request::Clear { id } => {
            clear(p, &id)?;
            Ok(json!({"cleared":1}))
        }
        Request::ClearAll {} => {
            let all = ids(p, true)?;
            let failed = all.iter().filter(|id| clear(p, id).is_err()).count();
            Ok(json!({"cleared":all.len()-failed,"failed":failed}))
        }
        Request::List { offset } => {
            let all = if on { ids(p, false)? } else { vec![] };
            let rows = all.iter().map(|id| {
                if let Ok(m) = read(p, id) {
                    let bytes = path(p, id)
                        .ok()
                        .and_then(|f| f.metadata().ok())
                        .map(|m| m.len());
                    let day = m.items.iter().map(|i| i.day).max();
                    json!({"id":id,"bytes":bytes,"day":day})
                } else {
                    json!({"id":id,"unreadable":true})
                }
            });
            Ok(page(json!({"enabled":on,"historical":true}), offset, rows))
        }
        _ if !on => Err(("refused", "maps_disabled")),
        other => {
            let (id, offset, query, branch) = match other {
                Request::Info { id, offset } => (id, offset, None, false),
                Request::Search { id, offset, query } => (id, offset, Some(query), false),
                Request::Branch { id, offset, query } => (id, offset, Some(query), true),
                _ => return Err(BAD),
            };
            if query
                .as_ref()
                .is_some_and(|q| q.trim().is_empty() || q.len() > 256)
            {
                return Err(BAD);
            }
            let q = query.unwrap_or_default().to_lowercase();
            let m = read(p, &id)?;
            Ok(page(
                json!({"id":id,"historical":true,"partial":true,"full":m.full,"live":"app controls"}),
                offset,
                m.items
                    .iter()
                    .filter(|v| {
                        if branch {
                            return v.parent.to_lowercase() == q;
                        }
                        [&v.parent, &v.role, v.label.as_ref().unwrap_or(&v.role)]
                            .iter()
                            .any(|s| s.to_lowercase().contains(&q))
                    })
                    .map(|v| json!(v)),
            ))
        }
    }
}
