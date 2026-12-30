use super::*;
impl Desktop {
    pub(super) fn active_frame(&self, pid: u32, web: bool) -> Result<Object> {
        self.frame_for(&self.application(pid, None)?, web)
    }
    pub(super) fn frame_for(&self, app: &Object, web: bool) -> Result<Object> {
        let mut active = None;
        let mut visible = Vec::new();
        for frame in children(&self.interface(app, API)?)? {
            if frame.0 != app.0 {
                return Err("different_app");
            }
            let element = self.interface(&frame, API)?;
            let state = flags(&element)?;
            if web && state & VISIBLE == VISIBLE {
                visible.push(frame.clone());
            }
            if state & (VISIBLE | ACTIVE) == VISIBLE | ACTIVE {
                if active.is_some() {
                    return Err("ambiguous_window");
                }
                active = Some(frame.clone());
            } else if state & (VISIBLE | 1 << 16) == VISIBLE | 1 << 16 {
                return Err("modal_window");
            }
        }
        // Chromium can omit ACTIVE on the frame. Only a web query may
        // address a unique visible frame via semantic references. The caller
        // separately checks the native window. Never infer keyboard focus.
        if active.is_none()
            && let [only] = visible.as_slice()
            && role(&self.interface(only, API)?)? == 23
        {
            return Ok(only.clone());
        }
        active.ok_or("active_window_required")
    }
    /// Match the foreground accessibility frame to a selected compositor window.
    pub fn active_surface(&self, pid: u32, web: bool) -> Result<(String, bool)> {
        let frame = self.active_frame(pid, web)?;
        let dialog = matches!(role(&self.interface(&frame, API)?)?, 2 | 16 | 19);
        Ok((self.name(&frame)?, dialog))
    }
}
