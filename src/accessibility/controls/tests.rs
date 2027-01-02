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

#[test]
fn unique_native_action_requires_the_inspected_identity() {
    let action = |s: &str| (s.to_string(), String::new(), String::new());
    let names = [action("Set Focus"), action("Custom")];
    assert_eq!(generic::unique(&names, "Custom"), Ok(1));
    assert!(generic::unique(&names, "").is_err());
    assert!(generic::unique(&names, "custom").is_err());
    assert!(generic::unique(&[action("Custom"), action("Custom")], "Custom").is_err());
}

use super::scan::{bridge_candidate, bridge_host};
#[test]
fn flutter_bridge_requires_a_stateless_gtk_filler() {
    assert!(bridge_candidate("gtk", 20, 0));
    assert!(!bridge_candidate("Qt", 20, 0));
    assert!(!bridge_candidate("gtk", 20, ENABLED));
    assert!(!bridge_candidate("gtk", 39, 0));
}

#[test]
fn bridge_requires_the_original_visible_host() {
    let host = VISIBLE | ENABLED;
    assert!(bridge_host(39, host, true));
    assert!(!bridge_host(39, ENABLED, true));
    assert!(!bridge_host(39, host, false));
    assert!(!bridge_host(20, host, true));
}
#[test]
fn invocation_is_bound_to_this_action_page() {
    let mut list: Vec<_> = (0..18)
        .map(|i| (i.to_string(), String::new(), String::new()))
        .collect();
    assert!(generic::on_page(&list, "16", 0).is_err());
    assert_eq!(generic::on_page(&list, "16", 16), Ok(16));
    list[0].0 = "16".into();
    assert!(generic::on_page(&list, "16", 16).is_err());
}

#[test]
fn usability_match_full_names_before_preview() {
    for role in ["button", "heading", "list item"] {
        for name in [
            "Export".to_owned(),
            format!("Export {}", "x".repeat(110)),
            "語".repeat(34),
            "語".repeat(1024),
            "Export\nReport".into(),
        ] {
            assert!(ordinary_name(role, &name));
        }
        assert!(!ordinary_name(role, &"x".repeat(1025)));
        assert!(!ordinary_name(role, "a\0b"));
    }
}

#[test]
fn usability_read_requires_a_source() {
    for role in [
        "combo box",
        "tree item",
        "list item",
        "table row",
        "heading",
    ] {
        assert!(entry::read_source(role, "", "").is_err());
        assert_eq!(entry::read_source(role, "Item", ""), Ok(entry::Read::Name));
        assert!(entry::read_source(role, "Item", "0:1").is_err());
    }
    for role in ["table cell", "label", "text", "entry"] {
        assert_eq!(entry::read_source(role, "", ""), Ok(entry::Read::Text));
    }
    assert_eq!(
        entry::read_source("table cell", "X", ""),
        Ok(entry::Read::Name)
    );
    assert_eq!(
        entry::read_source("table cell", "X", "0:1"),
        Ok(entry::Read::Text)
    );
}

#[test]
fn usability_icon_caption_prefix_is_never_a_complete_selector() {
    let caption = "é".repeat(ICON_CAPTION_END as usize);
    assert!(!ordinary_name("icon", &caption));
    assert!(ordinary_name("icon", &caption[2..]));
}
