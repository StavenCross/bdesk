use super::*;
impl Catalog {
    pub(super) fn enabled(&self, s: &Spec) -> bool {
        self.version_enabled(&s.id, &s.version)
    }
    pub(super) fn version_enabled(&self, id: &str, version: &str) -> bool {
        fs::read_to_string(self.settings.join(id)).is_ok_and(|v| v == version)
    }
    pub(super) fn toggle(&self, id: &str, on: bool) -> Result<Value> {
        plugin_id(id)?;
        let version = if on {
            Some(self.load(id)?.version)
        } else {
            None
        };
        self.set_version(id, version.as_deref())
    }
    pub(super) fn set_version(&self, id: &str, version: Option<&str>) -> Result<Value> {
        let path = self.settings.join(id);
        if let Some(version) = version {
            fs::create_dir_all(&self.settings).map_err(|_| IO)?;
            let mut tmp = tempfile::NamedTempFile::new_in(&self.settings).map_err(|_| IO)?;
            std::io::Write::write_all(&mut tmp, version.as_bytes()).map_err(|_| IO)?;
            tmp.persist(path).map_err(|_| IO)?;
        } else if let Err(e) = fs::remove_file(path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(IO);
        }
        Ok(json!({"id":id,"enabled":version.is_some()}))
    }
}
