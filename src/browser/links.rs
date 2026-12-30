use super::*;

#[test]
fn links_require_an_absolute_destination_on_the_observed_page() {
    let current = "https://example.org/";
    let page = |rows: Value| json!({"content":[{"text":format!("### Result\n{}\n### Page\n- Page URL: {current}",json!({"page":current,"links":rows,"more":false}))}]});
    let response = page(json!([
        ["Manual", "https://example.org/docs/"],
        ["Relative", "/docs/"],
        ["Query", "https://example.org/?fixture"],
        ["Fragment", "https://example.org/#details"],
        ["Local", "http://localhost:8080/docs"],
        ["", "https://example.org/blank"],
        ["More", "https://example.com/"]
    ]));
    let data = links(&response, "task", "start").unwrap();
    assert_eq!(
        data["links"],
        json!([{"label":"Manual","url":"https://example.org/docs/"},
        {"label":"Query","url":"https://example.org/?fixture"},
        {"label":"Fragment","url":"https://example.org/#details"},
        {"label":"Local","url":"http://localhost:8080/docs"},
        {"label":"More","url":"https://example.com/"}])
    );
    let mut rows = vec![["Manual", current]; 10];
    rows.push(["Next", current]);
    let full = page(json!(rows));
    let many = links(&full, "task", "start").unwrap();
    assert_eq!(many["links"].as_array().unwrap().len(), 10);
    assert_eq!(many["truncated"], true);
    assert!(many["next"].is_string());
    let cursor = many["next"].as_str().unwrap();
    let last = links(&full, "task", cursor).unwrap();
    assert_eq!(last["links"], json!([{"label":"Next","url":current}]));
    assert_eq!(last["truncated"], false);
    assert!(last["next"].is_null());
    assert!(links(&full, "other", cursor).is_err());
    assert!(links(&response, "task", cursor).is_err());
    assert!(links(&full, "task", &cursor.replacen("10.", "99.", 1)).is_err());
}

// Playwright snapshots shorten links against document.baseURI. Only the
// browser can resolve them reliably. Never interpolate caller or page data.
const ANCHORS: &str = r#"() => {
    const links = [];
    const nodes = document.links;
    let i = 0;
    for (; i < nodes.length && i < 256; ++i) {
        const a = nodes[i];
        if (!(a instanceof HTMLAnchorElement) || a.hasAttribute('download') ||
            a.isContentEditable || !a.checkVisibility({visibilityProperty:true,opacityProperty:true})) continue;
        const href = a.href;
        if (href.length > 2048) continue;
        const label = (a.getAttribute('aria-label') || a.innerText).trim().replace(/\s+/g,' ');
        if (label && label.length <= 240) links.push([label, href]);
    }
    return {page: location.href, links, more: i < nodes.length};
}"#;

pub(super) fn inspect(provider: &mut Client, reference: &str, cursor: &str) -> Result<Value> {
    let response = provider.call(
        "browser_evaluate",
        json!({"function":ANCHORS,"format":"json"}),
    )?;
    links(&response, reference, cursor)
}

fn links(response: &Value, reference: &str, cursor: &str) -> Result<Value> {
    #[derive(serde::Deserialize)]
    struct Anchors {
        links: Vec<(String, String)>,
        more: bool,
    }
    let bad = ("unavailable", "link_data_unavailable");
    let body = page::section(response, "Result").ok_or(bad)?;
    let data: Anchors = serde_json::from_str(body).map_err(|_| bad)?;

    let mut items = vec![];
    let (start, digest) = page::position("links", reference, body, cursor)?;
    for (name, target) in data.links {
        if name.trim().is_empty()
            || name.len() > 240
            || name.chars().any(char::is_control)
            || page::validate(&target).is_err()
        {
            continue;
        }
        items.push(json!({"label":name,"url":target}));
    }
    if start != 0 && start >= items.len() {
        return Err(("refused", "stale_read_cursor"));
    }
    let end = (start + 10).min(items.len());
    let next = (end < items.len()).then(|| format!("{end}.{digest}"));
    Ok(
        json!({"links":&items[start..end],"next":next,"truncated":data.more || next.is_some(),"model_images":0}),
    )
}
