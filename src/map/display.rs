//! Compress repeated structural context without reordering observations.
use super::*;

pub(super) fn info(id: &str, rows: &[Item], at_capacity: bool, full: bool) -> Value {
    let mut out = json!({"id":id,"historical":true,"partial":true,"count":rows.len(),
        "at_capacity":at_capacity,"live":"app controls","items":[]});
    let mut groups = Vec::new();
    for group in rows.chunk_by(|a, b| {
        a.surface == b.surface
            && a.parent == b.parent
            && a.ancestors == b.ancestors
            && a.role == b.role
            && a.day == b.day
            && a.locale == b.locale
    }) {
        let first = &group[0];
        let mut item = json!({"surface":first.surface,"parent":first.parent,"role":first.role,
            "day":first.day,"locale":first.locale});
        if !first.ancestors.is_empty() {
            item["ancestors"] = json!(first.ancestors)
        }
        let mut controls = Vec::new();
        for row in group {
            let mut control = json!(row.label);
            if row.shortcut.is_some() || !row.actions.is_empty() {
                control = json!({"label":row.label,"shortcut":row.shortcut,"actions":row.actions});
            }
            controls.push(control);
        }
        item["controls"] = Value::Array(controls);
        groups.push(item);
    }
    out["items"] = Value::Array(groups);
    if !full && out.to_string().len() > 32 * 1024 - 128 {
        let mut counts = std::collections::BTreeMap::new();
        for row in rows {
            *counts.entry(&row.parent).or_insert(0usize) += 1;
        }
        out["items"] = json!([]);
        out["overview"] = json!(counts);
        out["next"] = json!("map branch ID PARENT, map search ID TERM or map info ID --full");
    }
    out
}

#[test]
fn compact_by_default_with_explicit_large_response() {
    let mut rows = vec![];
    for n in 0..400 {
        rows.push(Item {
            role: "button".into(),
            label: Some(format!("{n}{}", "x".repeat(100))),
            parent: "toolbar".into(),
            ancestors: vec![],
            shortcut: None,
            surface: "window".into(),
            day: 1,
            locale: "en".into(),
            actions: vec![],
        });
    }
    let overview = info("Example", &rows, false, false);
    assert_eq!(overview["overview"]["toolbar"], 400);
    assert!(overview.to_string().len() < 32768);
    let all = info("Example", &rows, false, true);
    assert_eq!(all["items"][0]["controls"].as_array().unwrap().len(), 400);
    assert_eq!(
        info("Example", &rows[..50], false, false)["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
