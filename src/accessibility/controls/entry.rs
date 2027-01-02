//! Text offsets belong to the addressed AT-SPI provider. No fallback replay.
use super::*;
use serde_json::{Value, json};

fn offsets(input: &str, count: i32) -> Result<(i32, i32)> {
    let (a, b) = input.split_once(':').ok_or("invalid_range")?;
    let a = a.parse::<i32>().map_err(|_| "invalid_range")?;
    let b = b.parse::<i32>().map_err(|_| "invalid_range")?;
    if a < 0 || b < a || b > count {
        return Err("invalid_range");
    }
    Ok((a, b))
}

// Pass through only public AT-SPI text interface names. Presence does not
// imply that a particular read or write will be accepted.
fn editor_hints(
    inspected: Option<&Value>,
    probe: impl FnOnce() -> Option<Vec<String>>,
) -> Option<Vec<&'static str>> {
    // Inspect already requested interfaces for its first row. Even a failed
    // lookup must not trigger a second bus timeout for the same control.
    let names = match inspected {
        Some(_) => None,
        None => Some(probe()?),
    };
    let hints: Vec<_> = [TEXT, EDITABLE]
        .into_iter()
        .filter_map(|id| {
            let short = id.strip_prefix("org.a11y.atspi.")?;
            let present = match inspected {
                Some(details) => details["interfaces"].as_array()?.iter().any(|n| n == short),
                None => names.as_ref()?.iter().any(|n| n == id),
            };
            present.then_some(short)
        })
        .collect();
    (!hints.is_empty()).then_some(hints)
}

#[derive(Debug, PartialEq)]
pub(super) enum Read {
    Name,
    Text,
}

// Inspection and dispatch must agree on a default read, including unnamed rows.
pub(super) fn read_source(role: &str, name: &str, range: &str) -> Result<Read> {
    if range.is_empty()
        && !name.is_empty()
        && matches!(
            role,
            "heading"
                | "label"
                | "table cell"
                | "table row"
                | "list item"
                | "tree item"
                | "combo box"
        )
    {
        Ok(Read::Name)
    } else if matches!(role, "entry" | "text" | "label" | "table cell") {
        Ok(Read::Text)
    } else {
        Err("invalid_entry")
    }
}

impl Desktop {
    /// Query only a published, actionable editor. Do not read document contents.
    pub fn editor_interfaces(
        &self,
        c: &Control,
        inspected: Option<&Value>,
    ) -> Option<Vec<&'static str>> {
        if !c.enabled || c.path_only || !matches!(c.role, "entry" | "text") {
            return None;
        }
        editor_hints(inspected, || {
            self.interface(&c.object, API)
                .ok()?
                .call("GetInterfaces", &())
                .ok()
        })
    }

    // Some web editors expose a single object replacement character and
    // keep the draft on a paragraph below it. Never flatten rich or hidden
    // subtrees, or use display text as provider offsets for edits.
    fn plain_block(&self, entry: &Object) -> Option<String> {
        let children_of_entry = children(&self.interface(entry, API).ok()?).ok()?;
        let [block] = children_of_entry.as_slice() else {
            return None;
        };
        let visible_role = |node: &Object| {
            if node.0 != entry.0 {
                return None;
            }
            let item = self.interface(node, API).ok()?;
            (flags(&item).ok()? & VISIBLE == VISIBLE)
                .then(|| role(&item).ok())
                .flatten()
        };
        if !matches!(visible_role(block), Some(73 | 85)) {
            return None;
        }
        let leaves = children(&self.interface(block, API).ok()?).ok()?;
        if !(1..=32).contains(&leaves.len())
            || !leaves.iter().all(|leaf| visible_role(leaf) == Some(116))
        {
            return None;
        }
        let count = self.character_count(block).ok()?;
        if !(0..=1024).contains(&count) {
            return None;
        }
        let text: String = self
            .interface(block, TEXT)
            .ok()?
            .call("GetText", &(0i32, count))
            .ok()?;
        (!text.contains('\u{fffc}') && text.chars().count() == count as usize).then_some(text)
    }

    /// Only a targeted read returns field text. Discovery and writes omit it.
    pub fn read_entry(&self, pid: u32, control: &Control, range: &str) -> Result<Value> {
        self.confirmed(pid, control)?;
        if read_source(control.role, &control.name, range)? == Read::Name {
            return Ok(json!({"text":control.name,"truncated":false}));
        }
        let count = self.character_count(&control.object)?;
        if count < 0 {
            return Err("count_type");
        }
        let field = self.interface(&control.object, TEXT)?;
        let (start, end) = if range.is_empty() {
            (0, count.min(1024))
        } else if range == "caret" {
            let start = self.caret_offset(&control.object)?;
            if !(0..=count).contains(&start) {
                return Err("invalid_range");
            }
            (start, start.saturating_add(1024).min(count))
        } else {
            offsets(range, count)?
        };
        if end - start > 1024 {
            return Err("invalid_range");
        }
        let text: String = field.call("GetText", &(start, end)).map_err(|_| "read")?;
        if control.web
            && control.role == "entry"
            && range.is_empty()
            && count == 1
            && text == "\u{fffc}"
            && let Some(plain) = self.plain_block(&control.object)
        {
            self.confirmed(pid, control)?;
            return Ok(json!({"text":plain,"source":"nested","truncated":false}));
        }
        let mut data =
            json!({"text":text,"range":[start,end],"length":count,"truncated":count>end});
        // Continue in provider offsets, never UTF-8 byte positions.
        if end < count {
            data["next_range"] = json!(format!("{end}:{}", end.saturating_add(1024).min(count)));
        }
        if !range.is_empty() || control.role != "entry" {
            self.confirmed(pid, control)?;
            return Ok(data);
        }
        data["caret"] = json!(self.caret_offset(&control.object).ok());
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
                let name = self.toolkit_field(&app, "ToolkitName")?;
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

#[test]
fn pass_through_only_reported_text_interfaces() {
    let names = [EDITABLE, "org.a11y.atspi.Action", TEXT, TEXT, "other.Text"].map(String::from);
    assert_eq!(
        editor_hints(None, || Some(names.to_vec())).unwrap(),
        ["Text", "EditableText"]
    );
    assert_eq!(
        editor_hints(None, || Some(vec![TEXT.into()])).unwrap(),
        ["Text"]
    );
    assert!(editor_hints(None, || Some(vec![])).is_none());
    assert!(editor_hints(None, || Some(vec!["other.Text".into()])).is_none());
}

#[test]
fn inspected_editor_reuses_the_first_probe_even_when_it_failed() {
    let fail = || panic!("duplicate interface probe");
    let details = json!({"interfaces":["Action","Text"]});
    assert_eq!(editor_hints(Some(&details), fail).unwrap(), ["Text"]);
    assert!(editor_hints(Some(&json!({})), fail).is_none());
    assert_eq!(
        editor_hints(None, || Some(vec![EDITABLE.into()])).unwrap(),
        ["EditableText"]
    );
}
