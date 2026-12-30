//! Selection and insertion point must be read from the same editor object.
use super::*;
pub(super) fn range(text: &Proxy<'_>) -> Result<Option<(i32, i32)>> {
    match text
        .call::<_, _, i32>("GetNSelections", &())
        .map_err(|_| "selection_count")?
    {
        0 => Ok(None),
        1 => text
            .call("GetSelection", &(0i32,))
            .map(Some)
            .map_err(|_| "selection"),
        _ => Err("selection_unavailable"),
    }
}

impl Desktop {
    pub(super) fn caret_offset(&self, node: &Object) -> Result<i32> {
        let pos: zbus::zvariant::OwnedValue = self
            .interface(node, "org.freedesktop.DBus.Properties")?
            .call("Get", &(TEXT, "CaretOffset"))
            .map_err(|_| "caret_unavailable")?;
        i32::try_from(pos).map_err(|_| "caret_unavailable")
    }
}

impl Editor<'_> {
    pub fn caret(&self) -> Result<i32> {
        self.verify_focus()?;
        self.desktop.caret_offset(&self.object)
    }
    pub fn selection(&self) -> Result<(i32, i32)> {
        range(&self.desktop.interface(&self.object, TEXT)?)?.ok_or("selection_empty")
    }
}
