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
            assert!(!data.to_string().contains(URL));
            let t = task.unwrap();
            assert!(t.shared);
            assert_eq!(t.provider.sequence, 1);
        }
    }
    assert!(validate("open", &[]).is_err());
    assert!(validate("attach", &[""]).is_err());
}
