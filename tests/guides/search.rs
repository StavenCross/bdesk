use super::*;

#[test]
fn partial_search_ranks_distinct_terms_before_recency_and_pages_after_sorting() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    for (index, title) in [
        "Prepare a Reddit release draft",
        "Release notes",
        "Reddit settings",
        "Unrelated",
    ]
    .into_iter()
    .enumerate()
    {
        let result = cli(h, &["guide", "save"], guide(title));
        assert_eq!(result["status"], "verified");
        // Control edit ordering even when the system clock has coarse resolution.
        let id = result["data"]["id"].as_str().unwrap();
        let path = h.join(format!(".local/share/bdesk/guides/{id}.json"));
        let mut entry: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        entry["updated"] = json!(index);
        fs::write(path, entry.to_string()).unwrap();
    }
    let query = "reddit RELEASE attachment draft NOTES notes notes notes";
    let result = cli(h, &["guide", "search", query], Value::Null);
    assert_eq!(result["data"]["total"], 3);
    let rows = result["data"]["guides"].as_array().unwrap();
    assert_eq!(rows[0]["title"], "Prepare a Reddit release draft");
    assert_eq!(rows[1]["title"], "Release notes");
    assert_eq!(rows[2]["title"], "Reddit settings");
    let tied = cli(h, &["guide", "search", "release reddit"], Value::Null);
    assert_eq!(tied["data"]["guides"][1]["title"], "Reddit settings");
    for compact in [false, true] {
        let page = mcp(
            h,
            compact,
            json!({"action":"search","query":query,"offset":1}),
        );
        assert_eq!(page["data"]["guides"], json!(&rows[1..]));
    }
    let miss = cli(h, &["guide", "search", "missing"], Value::Null);
    assert_eq!(miss["data"]["total"], 0);
    assert!(
        miss["data"]["next"]
            .as_str()
            .unwrap()
            .contains("guide save")
    );
}

#[test]
fn health_and_mcp_startup_share_the_search_reminder() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path();
    let health = cli(h, &["health"], Value::Null);
    let hint = health["data"]["guide_search"].as_str().unwrap();
    assert!(hint.len() <= 80);
    for term in ["Search", "goal", "plan", "show"] {
        assert!(hint.contains(term));
    }
    for args in [&["mcp"][..], &["mcp", "--compact"]] {
        let output = run(
            h,
            args,
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n",
        );
        let response: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(response["result"]["instructions"], hint);
    }
}

#[test]
fn route_writing_advice_appears_on_miss() {
    let dir = tempfile::tempdir().unwrap();
    let result = cli(dir.path(), &["guide", "search", "booklet"], Value::Null);
    let tip = result["data"]["next"].as_str().unwrap();
    for term in [
        "prerequisites",
        "exact control",
        "order",
        "verify",
        "placeholders",
        "private",
    ] {
        assert!(tip.contains(term), "{term} missing");
    }
}
