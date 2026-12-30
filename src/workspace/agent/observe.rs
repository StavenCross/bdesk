use super::*;
impl DesktopState {
    pub(in crate::workspace) fn latest(&self, client: &Session) -> Result<&Draft> {
        self.drafts
            .iter()
            .rev()
            .find(|d| &d.owner == client)
            .ok_or(("refused", "no_draft"))
    }
    pub(super) fn draft(&self, client: &Session) -> Result<(&Draft, Editor<'_>)> {
        let draft = self.latest(client)?;
        self.backend.confirm(draft)?;
        draft.window(&self.bus)?;
        let editor = self
            .desktop
            .bound_editor(
                draft.pid,
                draft.application.as_ref().filter(|_| draft.recovered),
            )
            .map_err(|code| ("refused", code))?;
        draft.window(&self.bus)?;
        // Inline Find can be editable in the same window with the same document.
        if draft.editor_id.as_ref() != Some(&editor.identity()) {
            return Err(("refused", "editor_changed"));
        }
        Ok((draft, editor))
    }
    pub(super) fn observe(&mut self, client: &Session) -> Result<Value> {
        self.invalidate();
        let (draft, editor) = self.draft(client)?;
        let reference = nonce().map_err(|e| ("unavailable", e))?;
        let text = editor.text().map_err(|e| ("unavailable", e))?;
        let bounds = if draft.directed || matches!(self.backend, Backend::Private(_)) {
            editor.bounds().ok()
        } else {
            None
        };
        let mut reply = json!({"ref":reference,"characters":text.chars().count(),"role":"editor"});
        if let Some((_, _, w, h)) = bounds {
            reply["editor_size"] = json!([w, h]);
        }
        let foreground = if draft.directed {
            let t = foreground::Target::read(draft, &editor).ok();
            reply["directed"] = json!(t.is_some());
            reply["caret"] = json!(t.as_ref().and_then(|f| f.caret));
            reply["selection"] = json!(t.as_ref().and_then(|f| f.selection));
            t
        } else {
            None
        };
        // Qt focus updates can lag behind the display during a session switch.
        self.backend.confirm(draft)?;
        self.observation = Some(Observation {
            foreground,
            bounds,
            reference,
            previous: text,
            node: editor.identity(),
        });
        Ok(reply)
    }
}
