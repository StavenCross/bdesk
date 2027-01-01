//! Borrow only menu and tab names already read by this traversal.
// An excluded subtree cannot reopen the chain. No cross-page guessing.
use std::sync::Arc;
type Parent = (u32, Arc<Vec<String>>);
pub(super) fn map_container(role: u32, document: bool, names: &Arc<Vec<String>>) -> Option<Parent> {
    (!document
        && matches!(
            role,
            16 | 20 | 22 | 23 | 30 | 33 | 34 | 35 | 37 | 38 | 39 | 41 | 53 | 63 | 69
        ))
    .then(|| (role, Arc::clone(names)))
}
pub(super) fn observe(next: &mut Option<Parent>, name: &str) {
    if let Some((33 | 35 | 37, names)) = next
        && !name.trim().is_empty()
        && name.len() <= 160
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        && names.len() < 8
    {
        Arc::make_mut(names).push(name.to_owned());
    }
}

#[test]
fn only_real_ancestry_extends_a_branch() {
    let root = Arc::new(vec![]);
    let mut file = map_container(35, false, &root);
    observe(&mut file, "File");
    let mut panel = map_container(39, false, &file.unwrap().1);
    observe(&mut panel, "ignored");
    let mut export = map_container(33, false, &panel.as_ref().unwrap().1);
    observe(&mut export, "Export");
    assert_eq!(export.unwrap().1.as_slice(), ["File", "Export"]);
    assert_eq!(panel.unwrap().1.as_slice(), ["File"]);
    assert!(root.is_empty());
    for r in [31, 40, 61, 79, 95] {
        assert!(map_container(r, false, &root).is_none());
    }
    assert!(map_container(35, true, &root).is_none());
}

#[test]
fn response_popup_requires_the_named_menu_bar_child() {
    assert!(direct_menu(35, Some(34), "File", "File"));
    assert!(!direct_menu(35, Some(41), "", "File"));
    assert!(!direct_menu(33, Some(37), "Options", "Options"));
    assert!(!direct_menu(37, Some(34), "File", "File"));
}

pub(super) fn direct_menu(role: u32, parent: Option<u32>, name: &str, heading: &str) -> bool {
    matches!(role, 33 | 35) && parent == Some(34) && name == heading && !name.trim().is_empty()
}
