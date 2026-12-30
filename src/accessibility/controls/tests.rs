use super::*;
#[test]
fn native_roles_skip_passwords_and_documents() {
    for (id, label) in [
        (29, "label"),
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
