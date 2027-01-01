//! Bind observations to launches, never to a caption, query, or bare window class.
use super::*;
use discovery::Selected;

impl Selected {
    pub(super) fn map_id(&self, state: &DesktopState, who: &Session) -> Option<String> {
        match self {
            Self::Private(_, false, pid) => state
                .apps
                .iter()
                .find(|a| a.owner == *who && a.pid == *pid)
                .map(|a| a.name.clone()),
            Self::Personal {
                candidate: Some((pid, id)),
                web: false,
                ..
            } => verified(*pid, id),
            _ => None,
        }
    }
    pub(super) fn learn_page(
        &self,
        state: &DesktopState,
        who: &Session,
        pid: u32,
        page: &bdesk::accessibility::ControlPage,
        validate: impl Fn() -> Result<()>,
    ) -> Result<()> {
        let Some(id) = self.map_id(state, who) else {
            return Ok(());
        };
        let hidden = if page.has_menu_popups() && !self.dialog() && crate::map::initial(&id) {
            state.desktop.menu_labels(page)
        } else {
            vec![]
        };
        // Optional lookahead can fail independently, but losing the target
        // during that read invalidates both the visible page and learning.
        self.check(state, who, pid, false)?;
        validate()?;
        crate::map::observe(|| Some(id), self.dialog(), &page.controls, None, hidden);
        Ok(())
    }
}

fn verified(pid: u32, id: &str) -> Option<String> {
    let id = id.strip_suffix(".desktop").unwrap_or(id);
    let launch = catalog::resolve(id, true).ok()?;
    let root = PathBuf::from(format!("/proc/{pid}"));
    let flatpak = root.join("root/.flatpak-info");
    let sandbox = if flatpak.try_exists().ok()? {
        Some(fs::read_to_string(flatpak).ok()?)
    } else {
        None
    };
    let program = fs::read_link(root.join("exe")).ok()?;
    matches_registration(id, &launch, &program, sandbox.as_deref()).then(|| id.to_owned())
}
fn matches_registration(
    id: &str,
    launch: &Launch,
    program: &std::path::Path,
    sandbox: Option<&str>,
) -> bool {
    match (launch, sandbox) {
        (Launch::Direct(exe), None) => program == std::path::Path::new(exe),
        (Launch::Desktop(file), Some(info)) => {
            let app = info
                .lines()
                .skip_while(|s| *s != "[Application]")
                .skip(1)
                .take_while(|s| !s.starts_with('['))
                .find_map(|s| s.strip_prefix("name="));
            app == Some(id)
                && fs::read_to_string(file)
                    .is_ok_and(|d| d.lines().any(|s| s.strip_prefix("X-Flatpak=") == Some(id)))
        }
        _ => false,
    }
}

#[test]
fn native_and_flatpak_require_corroboration() {
    let exe = Launch::Direct("/usr/bin/demo".into());
    let bin = std::path::Path::new("/usr/bin/demo");
    assert!(matches_registration("demo", &exe, bin, None));
    assert!(!matches_registration(
        "demo",
        &exe,
        std::path::Path::new("/usr/bin/unrelated"),
        None
    ));
    let tmp = tempfile::NamedTempFile::new().unwrap();
    fs::write(tmp.path(), "[Desktop Entry]\nX-Flatpak=org.example.Demo").unwrap();
    let flat = Launch::Desktop(tmp.path().to_owned());
    assert!(matches_registration(
        "org.example.Demo",
        &flat,
        bin,
        Some("[Application]\nname=org.example.Demo")
    ));
    assert!(!matches_registration(
        "org.example.Demo",
        &flat,
        bin,
        Some("[Application]\nname=other")
    ));
}
