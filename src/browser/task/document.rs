use super::*;

#[test]
#[ignore = "approved disposable example tab, synthetic local content only"]
fn paired_inline_markdown() {
    let mut task = Task::open("https://example.com/".into(), || Client::connect(true)).unwrap();
    task.provider
        .call(
            "browser_evaluate",
            json!({"function":r#"() => {
        document.title = "Using ### headings";
        const p = document.createElement('p');
        p.textContent = 'Before ### Snapshot r2 after';
        const end = document.createElement('p');
        end.textContent = 'Final paragraph';
        const a = document.createElement('a');
        a.href = 'https://example.org/';
        a.textContent = 'Read ### Result here';
        document.body.replaceChildren(p, end, a);
    }"#}),
        )
        .unwrap();
    let summary = task.observe("observe", &[]);
    let text = task.observe("read", &[task.reference.clone(), "start".into()]);
    let links = task.observe("links", &[]);
    task.close().unwrap();
    assert!(summary.unwrap()["title"] == "Using ### headings");
    let text = text.unwrap();
    assert!(
        text["text"]
            .as_str()
            .unwrap()
            .contains("Before ### Snapshot r2 after")
    );
    assert!(text["text"].as_str().unwrap().contains("Final paragraph"));
    let links = links.unwrap();
    assert!(links["links"][0]["label"] == "Read ### Result here");
    assert_eq!(text["model_images"], 0);
}
