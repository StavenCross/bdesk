use super::*;
#[test]
fn native_roles_skip_passwords_and_documents() {
    for (id, label) in [
        (29, "label"),
        (71, "heading"),
        (116, "label"),
        (11, "combo box"),
        (32, "list item"),
        (90, "table row"),
        (56, "table cell"),
        (91, "tree item"),
        (51, "slider"),
        (52, "spin button"),
    ] {
        assert_eq!(kind(id), Some(label));
    }
    for id in [40, 82, 94, 95] {
        assert_eq!(kind(id), None);
    }
}

#[test]
fn expansion_never_activates_or_guesses() {
    let action = |key: &str| (key.to_owned(), String::new(), String::new());
    assert_eq!(
        native::expansion(&vec![action("activate")], true),
        Err("expansion_unavailable")
    );
    assert_eq!(
        native::expansion(&vec![action("click"), action("Expand")], true),
        Ok(1)
    );
    assert_eq!(
        native::expansion(&vec![action("Expand"), action("expand or contract")], true),
        Err("ambiguous_action")
    );
    for bad in ["NaN", "-1", "inf", "11", "x"] {
        assert_eq!(native::requested(bad, 0., 10.), Err("invalid_value"));
    }
    assert_eq!(native::requested("0.125", 0., 10.), Ok(0.125));
}

#[test]
fn kirigami_headings_and_duplicate_press() {
    assert_eq!(kind(83), Some("heading"));
    let action = |name: &str, hint: &str| (name.to_owned(), hint.to_owned(), String::new());
    let press = action("Press", "Triggers the action");
    let focus = action("Set Focus", "Sets the focus");
    assert_eq!(
        inspect::press_index(&[press.clone(), focus.clone(), press.clone()]),
        Ok(0)
    );
    assert_eq!(
        inspect::press_index(&[press.clone(), focus, action("Press", "Other")]),
        Err("ambiguous_action")
    );
    assert_eq!(
        inspect::press_index(&[press.clone(), press]),
        Err("ambiguous_action")
    );
}

#[test]
fn empty_clipped_page_retains_incomplete_status_without_continuation() {
    let page = ControlPage::finish(Vec::new(), true, false);
    assert!(page.controls.is_empty() && page.truncated && !page.more_children);
}

#[test]
fn gecko_documents_and_action_names() {
    assert!(scan::web_document(82, "Gecko"));
    assert!(!scan::web_document(82, "gtk"));
    assert!(scan::web_document(95, "Chromium"));
    assert!(!scan::web_document(40, "Gecko"));
    assert!(!scan::web_document(94, "Gecko"));
    for key in ["", ";;", "N;Alt+N;Ctrl+N"] {
        assert!(inspect::needs_action_name(key));
    }
    for action in ["Press", "check", "clickAncestor"] {
        assert!(!inspect::needs_action_name(action));
    }
}
