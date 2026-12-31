//! Restore only the WM. A surviving X server can still hold unsaved work.
use super::*;
use rustix::process::Pid;

// A standalone prompt can be the only client of a process. Require a
// normal non-transient window before focus changes or idle return.
pub(super) fn normal_client(x: &RustConnection, id: u32) -> Option<()> {
    use x11rb::protocol::xproto::AtomEnum;
    let atom = |name: &[u8]| {
        Some(x.intern_atom(true, name).ok()?.reply().ok()?.atom).filter(|id| *id != 0)
    };
    let kind = x
        .get_property(
            false,
            id,
            atom(b"_NET_WM_WINDOW_TYPE")?,
            AtomEnum::ATOM,
            0,
            2,
        )
        .ok()?
        .reply()
        .ok()?;
    let transient = x
        .get_property(false, id, AtomEnum::WM_TRANSIENT_FOR, AtomEnum::ANY, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    let states = x
        .get_property(false, id, atom(b"_NET_WM_STATE")?, AtomEnum::ATOM, 0, 64)
        .ok()?
        .reply()
        .ok()?;
    let modal = atom(b"_NET_WM_STATE_MODAL")?;
    if states.bytes_after != 0
        || (states.type_ != 0 && states.value32()?.any(|state| state == modal))
    {
        return None;
    }
    let types = kind.value32()?.collect::<Vec<_>>();
    let normal = atom(b"_NET_WM_WINDOW_TYPE_NORMAL")?;
    let hint = if types.len() == 2 && kind.bytes_after == 0 {
        atom(b"_KDE_NET_WM_WINDOW_TYPE_OVERRIDE")
    } else {
        None
    };
    (transient.type_ == 0 && normal_type(&types, normal, hint)).then_some(())
}

// KDE can prepend a decoration hint to the standard window type.
fn normal_type(types: &[u32], normal: u32, hint: Option<u32>) -> bool {
    types.first() == Some(&normal) || hint.is_some_and(|kde| types == [kde, normal])
}

impl Workspace {
    // Splash screens can advertise NORMAL as a fallback. Check the primary
    // type only so an actual startup dialog remains available for interaction.
    pub(super) fn is_splash(&self, id: u32) -> Option<bool> {
        use x11rb::protocol::xproto::AtomEnum;
        let atom = |name: &[u8]| Some(self.x.intern_atom(true, name).ok()?.reply().ok()?.atom);
        let splash = atom(b"_NET_WM_WINDOW_TYPE_SPLASH")?;
        if splash == 0 {
            return Some(false);
        }
        let kind = self
            .x
            .get_property(
                false,
                id,
                atom(b"_NET_WM_WINDOW_TYPE")?,
                AtomEnum::ATOM,
                0,
                1,
            )
            .ok()?
            .reply()
            .ok()?;
        Some(kind.value32().and_then(|mut a| a.next()) == Some(splash))
    }
    fn owner(&self) -> Result<u32> {
        let x = &self.x;
        let selection = x
            .intern_atom(false, b"WM_S0")
            .map_err(|_| XERR)?
            .reply()
            .map_err(|_| XERR)?
            .atom;
        Ok(x.get_selection_owner(selection)
            .map_err(|_| XERR)?
            .reply()
            .map_err(|_| XERR)?
            .owner)
    }
    pub(super) fn root_windows(
        &self,
        name: &[u8],
        limit: u32,
    ) -> Option<x11rb::protocol::xproto::GetPropertyReply> {
        let atom = self.x.intern_atom(true, name).ok()?.reply().ok()?.atom;
        if atom == 0 {
            return None;
        }
        self.x
            .get_property(
                false,
                self.x.setup().roots[0].root,
                atom,
                x11rb::protocol::xproto::AtomEnum::WINDOW,
                0,
                limit,
            )
            .ok()?
            .reply()
            .ok()
    }
    fn verify_manager(&self, pid: u32, prefix: &Path) -> Result<()> {
        wait(
            || {
                let owner = self.owner().ok()?;
                if owner == 0 {
                    return None;
                }
                // WM_S0 can be claimed before startup finishes. A root property
                // alone can outlive a crash. Require both from this child.
                use bdesk::directed::Window;
                Window::owned(&self.x, owner, pid)?;
                let supporting = self.root_windows(b"_NET_SUPPORTING_WM_CHECK", 1)?;
                Window::owned(&self.x, supporting.value32()?.next()?, pid)?;
                // Openbox publishes its identity before it manages new clients.
                // On a fresh server wait for the initial (possibly empty) list.
                let clients = self.root_windows(b"_NET_CLIENT_LIST", 1)?;
                (clients.format == 32
                    && clients.type_ == u32::from(x11rb::protocol::xproto::AtomEnum::WINDOW))
                .then_some(())
            },
            "window_manager_timeout",
        )?;
        check::loaded(pid, prefix)
    }
    pub(super) fn restore_manager(&mut self) -> Result<()> {
        let prefix = bdesk::package::native().ok_or(MISSING)?;
        bdesk::package::verify_native(&prefix)
            .map_err(|_| ("unavailable", "private_runtime_integrity"))?;
        if let Some(pid) = self.manager_pid {
            let children = &mut self.children.0;
            let index = children
                .iter()
                .position(|c| Pid::from_child(c) == pid)
                .ok_or(FAILED)?;
            // A previous start may have timed out. Never launch a second manager.
            if children[index].try_wait().map_err(|_| FAILED)?.is_none() {
                let id = children[index].id();
                return self.verify_manager(id, &prefix);
            }
            drop(children.remove(index));
            self.manager_pid = None;
        }
        self.start_manager(&prefix)
    }
    pub(super) fn start_manager(&mut self, prefix: &Path) -> Result<()> {
        if self.owner()? != 0 {
            return Err(("refused", "manager_already_present"));
        }
        let mut wm = self.command(prefix.join("usr/bin/openbox").to_str().ok_or(MISSING)?);
        wm.env("LD_LIBRARY_PATH", prefix.join("usr/lib64"))
            .env(
                "XDG_DATA_DIRS",
                format!("{}/usr/share:/usr/share", prefix.display()),
            )
            .arg("--config-file")
            .arg(prefix.join("etc/xdg/openbox/rc.xml"));
        let pid = self.spawn(wm)?;
        self.manager_pid = Pid::from_raw(pid as i32);
        self.verify_manager(pid, prefix)
    }
}

#[test]
fn normal_type_after_kde_decoration_hint() {
    assert!(normal_type(&[1], 1, Some(2)));
    assert!(normal_type(&[1, 3], 1, Some(2)));
    assert!(normal_type(&[2, 1], 1, Some(2)));
    assert!(!normal_type(&[3, 1], 1, Some(2)));
    assert!(!normal_type(&[2, 3], 1, Some(2)));
}
