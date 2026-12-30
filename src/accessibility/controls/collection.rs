//! Keep collection lookups bounded before receiving a potentially huge array.
use super::*;
pub(super) fn bounded(desktop: &Desktop, node: &Object, limit: i32) -> Result<(Vec<Object>, bool)> {
    let (rows, more, _) = batch(desktop, node, limit, 0)?;
    Ok((rows, more))
}

// Only large containers advance. Traverse small ancestors again to find them.
pub(super) fn batch(
    desktop: &Desktop,
    node: &Object,
    limit: i32,
    start: i32,
) -> Result<(Vec<Object>, bool, bool)> {
    let proxy = desktop.interface(node, API)?;
    // Ask for one property. A provider may omit ChildCount from GetAll.
    let count: zbus::zvariant::OwnedValue = desktop
        .interface(node, "org.freedesktop.DBus.Properties")?
        .call("Get", &(API, "ChildCount"))
        .map_err(|_| "child_count_unavailable")?;
    let count = i32::try_from(count).map_err(|_| "child_count_type")?;
    if count < 0 {
        return Err(EXPIRED);
    }
    if count <= limit {
        let mut all = children(&proxy)?;
        let extra = all.len() > limit as usize;
        all.truncate(limit as usize);
        return Ok((all, extra, false));
    }
    let mut rows = Vec::new();
    let end = start.saturating_add(limit).min(count);
    for i in start..end {
        rows.push(proxy.call("GetChildAtIndex", &(i,)).map_err(|_| EXPIRED)?);
    }
    Ok((rows, end < count, true))
}

impl Desktop {
    // GTK list rows may expose their caption through a single label child.
    pub(in crate::accessibility) fn row_name(&self, node: &Object) -> Result<String> {
        let (labels, more) = bounded(self, node, 1)?;
        if !more
            && let [label] = labels.as_slice()
            && label.0 == node.0
        {
            let p = self.interface(label, API)?;
            if matches!(role(&p)?, 29 | 116) && flags(&p)? & VISIBLE == VISIBLE {
                return self.name(label);
            }
        }
        Ok(String::new())
    }
}
