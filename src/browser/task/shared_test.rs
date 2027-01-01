//! Scripted provider responses. No browser or desktop credentials.
use super::*;
const URL: &str = "https://example.com/";
fn client(duplicate: bool) -> Client {
    let (tx, replies) = std::sync::mpsc::sync_channel(4);
    let extra = if duplicate {
        "\n- 1: [](https://example.com/)"
    } else {
        ""
    };
    let body = format!("### Result\n- 0: (current) []({URL}){extra}");
    tx.send(json!({"id":1,"result":{"content":[{"text":body}]}}))
        .unwrap();
    Client {
        guard: None,
        catalog: None,
        sequence: 0,
        replies,
        _private: tempfile::tempdir().unwrap(),
        child: Command::new("/usr/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    }
}
#[test]
fn shared_page_cleanup_does_not_issue_a_close_or_navigation() {
    let mut task = None;
    let (open, end) = execute(&mut task, "attach", &[URL.into()], || Ok(client(false))).unwrap();
    assert!(!end);
    let reference = open.unwrap()["ref"].as_str().unwrap().to_owned();
    let (close, end) = execute(&mut task, "close", &[reference], || unreachable!()).unwrap();
    assert!(end);
    assert_eq!(close.unwrap()["detached"], true);
    assert_eq!(task.unwrap().provider.sequence, 1);
}
#[test]
fn shared_page_ambiguity_and_wrong_address_do_not_fall_back_to_open() {
    for (url, duplicate) in [(URL, true), ("https://example.org/", false)] {
        let (result, end) =
            execute(&mut None, "attach", &[url.into()], || Ok(client(duplicate))).unwrap();
        assert!(end);
        assert_eq!(result.unwrap_err().1, "browser_target_changed");
    }
}
#[test]
fn shared_tab_cannot_dispatch_close_even_if_current_page_changes() {
    let mut task = None;
    let (open, _) = execute(&mut task, "attach", &[URL.into()], || Ok(client(false))).unwrap();
    let reference = open.unwrap()["ref"].as_str().unwrap().to_owned();
    // There is no second reply. Neither verify nor close may touch a replacement.
    assert!(execute(&mut task, "close_shared", &[reference], || unreachable!()).is_err());
    assert_eq!(task.unwrap().provider.sequence, 1);
}

#[test]
fn picker_without_url_requires_one_selected_tab_and_never_navigates() {
    for duplicate in [true, false] {
        let mut task = None;
        let (result, end) = execute(&mut task, "attach", &[], || Ok(client(duplicate))).unwrap();
        if duplicate {
            assert_eq!(result.unwrap_err().1, "browser_target_changed");
            assert!(end && task.is_none());
        } else {
            let data = result.unwrap();
            assert!(data["observation_required"] == true && !end);
            assert_eq!(data["guide_search"], crate::guide::SEARCH);
            assert!(!data.to_string().contains(URL));
            let t = task.unwrap();
            assert!(t.shared);
            assert_eq!(t.provider.sequence, 1);
        }
    }
    assert!(validate("open", &[]).is_err());
    assert!(validate("attach", &[""]).is_err());
}

#[test]
fn future_tool_is_discovered_and_called_without_registration() {
    let mut provider = client(false);
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    provider.replies = rx;
    let future = "browser_future_action";
    for (i, result) in [
        json!({"tools":[{"name":future,"description":"fixture"}]}),
        json!({"content":[]}),
        json!({"content":[{"type":"text","text":"performed"}]}),
    ]
    .into_iter()
    .enumerate()
    {
        tx.send(json!({"id":i+1,"result":result})).unwrap();
    }
    let mut task = Task {
        reference: "a".repeat(32),
        shared: true,
        fields: vec![],
        provider,
    };
    assert_eq!(task.native("tools", &[]).unwrap()["tools"], json!([future]));
    assert_eq!(
        task.native("describe", &[future.into()]).unwrap()["description"],
        "fixture"
    );
    assert!(
        task.native("call", &["browser_absent".into(), "{}".into()])
            .is_err()
    );
    assert_eq!(task.provider.sequence, 1);
    assert!(
        task.native("call", &[future.into(), "{}".into()])
            .unwrap()
            .to_string()
            .contains("performed")
    );
    assert_eq!(task.provider.sequence, 3);
    task.provider.guard = Some(Box::new(|| Err(("refused", "human_control"))));
    assert_eq!(
        task.native("call", &[future.into(), "{}".into()])
            .unwrap_err()
            .1,
        "human_control"
    );
    assert_eq!(task.provider.sequence, 3);
}
