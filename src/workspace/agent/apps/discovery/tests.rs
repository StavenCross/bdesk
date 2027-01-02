use super::*;

#[test]
fn response_learning_does_not_limit_live_matches() {
    let mut rows: Vec<_> = (1..=300).collect();
    assert!(!filter_rows(&mut rows, false, 0, |r| *r == 275));
    assert_eq!(rows, [275]);
}
#[test]
fn filtered_empty_result_keeps_the_scan_limit() {
    let mut rows: Vec<_> = (0..64).collect();
    let partial = filter_rows(&mut rows, true, 0, |n| *n == 64);
    assert!(rows.is_empty() && partial);
}

#[test]
fn pages_follow_matching_rows_and_rescan_after_shrink() {
    let mut rows: Vec<_> = (0..140).collect();
    assert!(!filter_rows(&mut rows, false, 64, |n| n % 2 == 1));
    assert_eq!(rows, [129, 131, 133, 135, 137, 139]);
    assert!(filter_rows(&mut rows, true, 64, |_| true));
    assert!(rows.is_empty());
}

#[test]
fn offsets_reject_bad_indices() {
    assert_eq!(page_offset("64"), Some((0, 64)));
    assert_eq!(page_offset("128:64"), Some((128, 64)));
    for bad in ["-1:0", "64:", "x", "64:0:1", "2147483648:0"] {
        assert_eq!(page_offset(bad), None);
    }
}

#[test]
fn legacy_filter_starts_at_the_first_page() {
    let q: Query = serde_json::from_str(r#"["target","button",null]"#).unwrap();
    assert_eq!(q.offset(), Some((0, 0)));
}

#[test]
fn compact_is_opt_in_and_page_bound() {
    let legacy: Query = serde_json::from_str(r#"["target","*",null]"#).unwrap();
    assert!(!legacy.5);
    let compact: Query = serde_json::from_str(r#"["target","*",null,null,null,true]"#).unwrap();
    assert!(compact.5);
}
#[test]
fn search_matches_inside_unicode_names_before_paging() {
    let mut rows = vec!["other", "Export Ω", "Again EXPORT ω"];
    filter_rows(&mut rows, false, 1, |s| matches_search(s, Some("port ω")));
    assert_eq!(rows, ["Again EXPORT ω"]);
}

#[test]
fn usability_partial_search_preserves_duplicate_prefixes() {
    let long = format!("Export {} Summary", "語".repeat(80));
    let mut names = vec!["Export", long.as_str(), "Save"];
    filter_rows(&mut names, false, 0, |s| matches_search(s, Some("export")));
    assert_eq!(names, ["Export", long.as_str()]);
    filter_rows(&mut names, false, 0, |s| matches_search(s, Some("summary")));
    assert_eq!(names, [long.as_str()]);
}
