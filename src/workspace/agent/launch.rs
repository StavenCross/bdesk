use super::*;
impl DesktopState {
    pub(super) fn collect_editors(&mut self) {
        // Registered launchers can exit before the actual window is mapped.
        self.apps.retain(|app| {
            app.session
                .is_none_or(|sid| bdesk::accessibility::in_session(app.pid, sid))
        });
        // Collect operator-closed editors, including superseded windows. Only a
        // verified agent Close keeps a draft eligible for Reopen.
        self.backend.editors().retain_mut(|child| {
            if matches!(child.try_wait(), Ok(Some(_))) {
                self.apps.retain(|app| app.pid != child.id());
                self.drafts.retain(|draft| draft.pid != child.id());
                return false;
            }
            true
        });
    }
    pub(in crate::workspace) fn restore_registry(&mut self) -> Result<()> {
        if let Backend::Private(ws) = &mut self.backend {
            ws.registry(&self.desktop)?;
            for draft in &mut self.drafts {
                draft.recovered = true;
            }
        }
        Ok(())
    }
    pub(super) fn launch(
        &mut self,
        client: &Session,
        seat: &super::super::seat::Seat,
        proof: &str,
        op: &str,
        arg: &str,
    ) -> Result<Value> {
        // File creation and editor launch are separate effects. Stop can
        // intervene during filesystem access or the backend's display checks.
        let authorize = || {
            seat.get()?
                .control
                .validate(client, proof, std::time::Instant::now())
                .map_err(|reason| ("refused", reason))
        };
        match op {
            "new" | "new-x11" => {
                let directed = op == "new-x11";
                if directed {
                    self.backend.require_visible_primary()?;
                }
                self.invalidate();
                let file = PathBuf::from(arg);
                if !file.is_absolute() || file.extension().and_then(|s| s.to_str()) != Some("txt") {
                    return Err(("refused", "absolute_txt_path_required"));
                }
                // Create only a new document. Never silently truncate the user's work.
                use std::os::unix::fs::OpenOptionsExt;
                super::super::backend::require_editor()?;
                // Take Over may revoke this launch, but must not send input
                // until the new window and initial observation settle.
                let _flight = seat.begin(client, proof, "new")?;
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&file)
                    .map_err(|_| ("refused", "new_file_unavailable"))?;
                let pid = self
                    .backend
                    .launch(&file, directed, authorize)
                    .map_err(|_| ("unknown", "created_launch_failed"))?;
                // Only the latest draft is addressable. Retire previous bindings
                // without closing any windows or touching another session.
                self.drafts.retain(|draft| &draft.owner != client);
                self.drafts.push(Draft {
                    directed,
                    pid,
                    peer: None,
                    application: None,
                    recovered: false,
                    editor_id: None,
                    window_id: None,
                    file,
                    owner: client.clone(),
                });
                self.launched(client, self.drafts.len() - 1)
            }
            "reopen" => {
                self.invalidate();
                let index = self.index(client)?;
                let d = &mut self.drafts[index];
                if d.pid != 0 {
                    return Err(("refused", "not_closed"));
                }
                if d.directed {
                    self.backend.require_visible_primary()?;
                }

                super::super::backend::require_editor()?;
                let _flight = seat.begin(client, proof, "reopen")?;
                d.pid = self.backend.launch(&d.file, d.directed, authorize)?;
                self.launched(client, index)
            }
            _ => Err(FAILED),
        }
    }
    pub(super) fn launched(&mut self, client: &Session, index: usize) -> Result<Value> {
        let d = &mut self.drafts[index];
        let mut failure = "created_editor_unverified";
        d.application = None;
        d.window_id = None;
        d.editor_id = None;
        d.recovered = false;
        let editor = wait(
            || {
                d.bind(&self.bus)
                    .map_err(|e| e.1)
                    .and_then(|_| self.desktop.editable(d.pid))
                    .inspect_err(|e| failure = *e)
                    .ok()
            },
            "editor_not_ready",
        )
        .map_err(|_| ("unknown", failure))?;
        if matches!(self.backend, Backend::Private(_)) {
            d.application = Some(editor.application());
        }
        d.editor_id = Some(editor.identity());
        d.window_id = Some(
            wait(|| self.backend.window(d).ok(), "window_unverified")
                .map_err(|_| ("unknown", "window_unverified"))?,
        );
        self.observe(client)
            .map_err(|_| ("unknown", "created_editor_unverified"))
    }
}

impl DesktopState {
    pub(super) fn index(&self, client: &Session) -> Result<usize> {
        self.drafts
            .iter()
            .rposition(|d| &d.owner == client)
            .ok_or(("refused", "no_draft"))
    }
}
