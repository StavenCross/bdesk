//! Text offsets belong to the addressed AT-SPI provider. No fallback replay.
use super::*;
use serde_json::{Value, json};

pub(super) fn editable(state: u32) -> bool {
    const REQUIRED: u32 = VISIBLE | ENABLED | (1 << 7);
    state & REQUIRED == REQUIRED
}

fn offsets(input: &str, count: i32) -> Result<(i32, i32)> {
    let (a, b) = input.split_once(':').ok_or("invalid_range")?;
    let a = a.parse::<i32>().map_err(|_| "invalid_range")?;
    let b = b.parse::<i32>().map_err(|_| "invalid_range")?;
    if a < 0 || b < a || b > count {
        return Err("invalid_range");
    }
    Ok((a, b))
}

impl Desktop {
    /// Only a targeted read returns field text. Discovery and writes omit it.
    pub fn read_entry(&self, pid: u32, control: &Control, range: &str) -> Result<Value> {
        self.confirmed(pid, control)?;
        if matches!(
            control.role,
            "heading"
                | "label"
                | "table cell"
                | "table row"
                | "list item"
                | "tree item"
                | "combo box"
        ) && range.is_empty()
            && !control.name.is_empty()
        {
            return Ok(json!({"text":control.name,"truncated":false}));
        }
        if !matches!(control.role, "entry" | "text" | "label" | "table cell") {
            return Err("invalid_entry");
        }
        let count = self.character_count(&control.object)?;
        if count < 0 {
            return Err("count_type");
        }
        let field = self.interface(&control.object, TEXT)?;
        let (start, end) = if range.is_empty() {
            (0, count.min(1024))
        } else {
            offsets(range, count)?
        };
        if end - start > 1024 {
            return Err("invalid_range");
        }
        let text: String = field.call("GetText", &(start, end)).map_err(|_| "read")?;
        if !range.is_empty() || control.role != "entry" {
            self.confirmed(pid, control)?;
            return Ok(
                json!({"text":text,"range":[start,end],"length":count,"truncated":count>end}),
            );
        }
        let mut data = json!({"text":text,"truncated":count>end,"length":count,"caret":self.caret_offset(&control.object).ok()});
        if let Ok(range) = selection::range(&field) {
            data["selection"] = json!(range);
            if let Some((a, b)) = range
                && a >= 0
                && b > a
                && b <= count
            {
                let stop = b.min(a.saturating_add(1024));
                let selected: String = field.call("GetText", &(a, stop)).map_err(|_| "read")?;
                data["selected_text"] = json!(selected);
                data["selection_truncated"] = json!(stop < b);
            }
        }
        self.confirmed(pid, control)?;
        Ok(data)
    }

    pub fn edit_entry(
        &self,
        pid: u32,
        control: &Control,
        op: &str,
        value: &str,
        check: impl Fn() -> Result<()>,
    ) -> Result<()> {
        if control.role != "entry" || value.len() > 65536 || value.contains('\0') {
            return Err("invalid_entry");
        }
        let before = || {
            self.confirmed(pid, control)?;
            check()
        };
        let accepted: bool = match op {
            "type" => {
                let field = self.interface(&control.object, EDITABLE)?;
                before()?;
                field.call("SetTextContents", &(value,))
            }
            "select" => {
                let (a, b) = offsets(value, self.character_count(&control.object)?)?;
                let field = self.interface(&control.object, TEXT)?;
                let existing = selection::range(&field)?;
                before()?;
                // Qt can move the selection without moving the caret. A human
                // typing over the selection would then insert at the old position.
                if existing.is_some() {
                    if !field
                        .call::<_, _, bool>("RemoveSelection", &(0i32,))
                        .map_err(|_| "unknown")?
                    {
                        return Err("unknown");
                    }
                    before().map_err(|_| "unknown")?;
                }
                let moved = field
                    .call::<_, _, bool>("SetCaretOffset", &(a,))
                    .map_err(|_| "unknown")?;
                if a == b || !moved {
                    Ok(moved)
                } else {
                    before().map_err(|_| "unknown")?;
                    field.call("AddSelection", &(a, b))
                }
            }
            "append" | "insert" if !value.is_empty() => {
                let count = self.character_count(&control.object)?;
                let offset = if op == "append" {
                    count
                } else {
                    if selection::range(&self.interface(&control.object, TEXT)?)?.is_some() {
                        return Err("selection_active");
                    }
                    self.caret_offset(&control.object)?
                };
                if offset < 0 || offset > count {
                    return Err("invalid_range");
                }
                let field = self.interface(&control.object, EDITABLE)?;
                // GTK expects UTF-8 bytes for length. Qt counts UTF-16 units.
                let app = self.application(pid, None)?;
                let name: zbus::zvariant::OwnedValue = self
                    .interface(&app, "org.freedesktop.DBus.Properties")?
                    .call("Get", &("org.a11y.atspi.Application", "ToolkitName"))
                    .map_err(|_| "toolkit_unknown")?;
                let name = String::try_from(name).map_err(|_| "toolkit_unknown")?;
                let length = if name.eq_ignore_ascii_case("qt") {
                    value.encode_utf16().count()
                } else {
                    value.len()
                };
                before()?;
                field.call("InsertText", &(offset, value, length as i32))
            }
            _ => return Err("invalid_entry"),
        }
        .map_err(|_| "unknown")?;
        accepted.then_some(()).ok_or("unknown")
    }
}
