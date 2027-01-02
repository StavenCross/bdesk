//! Lock only local mutations. Never wait on a desktop, process or agent while writing.
use super::*;
use std::{
    fs::{self, File},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Serialize, Deserialize)]
pub(super) struct Record {
    pub content: Content,
    pub created: u64,
    pub updated: u64,
    pub worked: u64,
    pub failed: u64,
    pub last_worked: Option<u64>,
    pub last_failure: Option<String>,
}
impl Record {
    fn new(content: Content, now: u64) -> Self {
        Self {
            content,
            created: now,
            updated: now,
            worked: 0,
            failed: 0,
            last_worked: None,
            last_failure: None,
        }
    }
    pub fn summary(&self, id: &str) -> Value {
        json!({"id":id,"title":self.content.title,"subject":self.content.subject,"created":self.created,"updated":self.updated,"worked":self.worked,"failed":self.failed,"last_worked":self.last_worked})
    }
}
fn root() -> Result<PathBuf> {
    let path = |key| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = path("XDG_DATA_HOME")
        .or_else(|| path("HOME").map(|p| p.join(".local/share")))
        .ok_or(IO)?;
    Ok(base.join("bdesk/guides"))
}
fn path(root: &Path, id: &str) -> Result<PathBuf> {
    if id.len() != 17 || !id.starts_with('g') || !id[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    Ok(root.join(format!("{id}.json")))
}
fn read(p: &Path) -> Result<Record> {
    let m = p
        .symlink_metadata()
        .map_err(|_| ("unavailable", "guide_missing"))?;
    if !m.is_file() || m.len() > LIMIT as u64 {
        return Err(BAD);
    }
    let bytes = fs::read(p).map_err(|_| IO)?;
    let r: Record = serde_json::from_slice(&bytes).map_err(|_| BAD)?;
    if r.content.problem().is_some() {
        return Err(BAD);
    }
    Ok(r)
}
pub(super) fn get(id: &str) -> Result<Record> {
    read(&path(&root()?, id)?)
}
pub(super) fn all() -> Result<Vec<(String, Record)>> {
    let root = root()?;
    let entries = match fs::read_dir(&root) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(_) => return Err(IO),
    };
    let mut rows = vec![];
    for entry in entries {
        let name = entry.map_err(|_| IO)?.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".json")) else {
            continue;
        };
        if let Ok(p) = path(&root, id)
            && let Ok(r) = read(&p)
        {
            rows.push((id.to_owned(), r))
        }
    }
    Ok(rows)
}

pub(super) fn write(request: Request) -> Result<Value> {
    if let Request::Save { content } | Request::Update { content, .. } = &request
        && let Some(next) = content.problem()
    {
        return Ok(author::refusal(next));
    }
    let root = root()?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&root)
        .map_err(|_| IO)?;
    let lock = File::options()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::DIRECTORY).bits() as i32)
        .open(&root)
        .map_err(|_| IO)?;
    lock.lock().map_err(|_| IO)?;
    lock.set_permissions(fs::Permissions::from_mode(0o700))
        .map_err(|_| IO)?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|_| IO)?
        .as_millis() as u64;
    let (id, r) = match request {
        Request::Save { content } => {
            let r = Record::new(content, now);
            if all()?.len() >= 1000 {
                return Ok(json!({"status":"refused","code":"guide_limit_reached","next":FULL}));
            }
            let id = format!("g{}", &bdesk::checkout::nonce().map_err(|_| IO)?[..16]);
            if path(&root, &id)?.try_exists().map_err(|_| IO)? {
                return Err(IO);
            }
            (id, r)
        }
        Request::Update { id, content } => {
            let mut r = Record::new(content, now);
            r.created = get(&id)?.created;
            (id, r)
        }
        Request::Report {
            id,
            outcome,
            reason,
        } => {
            let mut r = get(&id)?;
            match (outcome.as_str(), reason) {
                ("worked", None) => {
                    r.worked = r.worked.saturating_add(1);
                    r.last_worked = Some(now);
                    r.last_failure = None;
                }
                ("mismatch", Some(reason)) if valid(&reason, 512) => {
                    r.failed = r.failed.saturating_add(1);
                    r.last_failure = Some(reason);
                }
                _ => return Err(BAD),
            }
            (id, r)
        }
        Request::Delete { id } => {
            fs::remove_file(path(&root, &id)?).map_err(|_| IO)?;
            return Ok(json!({"deleted":id}));
        }
        _ => return Err(BAD),
    };
    let mut file = tempfile::NamedTempFile::new_in(&root).map_err(|_| IO)?;
    serde_json::to_writer(&mut file, &r).map_err(|_| IO)?;
    file.persist(path(&root, &id)?).map_err(|_| IO)?;
    Ok(r.summary(&id))
}
