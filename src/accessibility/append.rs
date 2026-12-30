//! The launcher knows the toolkit. A count alone cannot distinguish them for
//! ASCII text, and retrying an insertion with different units risks duplication.
use super::{EDITABLE, Editor, Result};

pub enum TextToolkit {
    Qt,
    Gtk3,
}

impl Editor<'_> {
    pub fn append_checked(
        &self,
        toolkit: TextToolkit,
        previous: &str,
        value: &str,
        before: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if self.desktop.pid(&self.object.0)? != self.pid || self.text()? != previous {
            return Err("target_changed");
        }
        self.verify_focus()?;
        let offset = self.character_count()?;
        // GTK3 counts Unicode characters for positions and UTF-8 bytes for
        // insertion lengths. Qt uses UTF-16 code units for both.
        let (expected, length) = match toolkit {
            TextToolkit::Qt => (
                previous.encode_utf16().count(),
                value.encode_utf16().count(),
            ),
            TextToolkit::Gtk3 => (previous.chars().count(), value.len()),
        };
        if usize::try_from(offset) != Ok(expected) {
            return Err("character_count_changed");
        }
        let length = i32::try_from(length).map_err(|_| "invalid_text")?;
        before()?;
        let done: bool = self
            .desktop
            .interface(&self.object, EDITABLE)?
            .call("InsertText", &(offset, value, length))
            .map_err(|_| "unknown")?;
        if !done {
            return Err("declined");
        }
        Ok(())
    }
}
