//! The child is a sink. Only scripted, fictional provider replies reach the client.
use super::*;
const URL: &str = "https://example.com/";
const OLD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn fixture(replaced: bool) -> Private {
    let (tx, replies) = std::sync::mpsc::sync_channel(8);
    let tabs = format!("### Result\n- 0: (current) []({URL})");
    let event = if replaced {
        format!("\n### Events\n- Current tab was closed: {URL}")
    } else {
        String::new()
    };
    for (i, s) in [
        tabs.clone(),
        format!("{tabs}{event}"),
        format!("### Page\n- Page URL: {URL}\n### Snapshot\n- heading \"Fixture\""),
    ]
    .into_iter()
    .enumerate()
    {
        tx.send(json!({"id":i+1,"result":{"content":[{"text":s}]}}))
            .unwrap();
    }
    let client = Client {
        guard: None,
        read_deadline: None,
        catalog: None,
        sequence: 0,
        replies,
        _private: tempfile::tempdir().unwrap(),
        child: Command::new("/usr/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    };
    let mut task = Task::attach(Some(URL), || Ok(client)).unwrap();
    task.shared = false;
    task.reference = OLD.into();
    task.provider.guard = Some(Box::new(|| Err(("refused", "stale_checkout"))));
    let mut private = Private {
        task: Some(task),
        suspended: false,
    };
    private.suspend();
    private
}
impl Private {
    pub(in crate::browser::task) fn guest(task: Task) -> Self {
        Self {
            task: Some(task),
            suspended: false,
        }
    }
    pub(in crate::browser::task) fn guest_observe(&mut self, reference: &str) -> Result<Value> {
        run(self, "observe", reference)
    }
}
fn run(private: &mut Private, op: &str, reference: &str) -> Result<Value> {
    private.run(
        op,
        &json!([reference]).to_string(),
        Command::new("unused"),
        PathBuf::new(),
        Box::new(|| Ok(())),
    )
}
#[test]
fn handback_requires_an_observation_then_replaces_the_reference() {
    let mut private = fixture(false);
    assert_eq!(
        run(&mut private, "close", OLD).unwrap_err().1,
        "browser_observation_required"
    );
    assert_eq!(
        run(&mut private, "call", OLD).unwrap_err().1,
        "browser_observation_required"
    );
    assert!(run(&mut private, "observe", &"b".repeat(32)).is_err());
    assert_eq!(private.task.as_ref().unwrap().provider.sequence, 1);
    let data = run(&mut private, "observe", OLD).unwrap();
    assert_eq!(data["ref"].as_str().unwrap().len(), 32);
    assert_ne!(data["ref"], OLD);
    assert_eq!(run(&mut private, "close", OLD).unwrap_err(), STALE);
    assert_eq!(private.task.as_ref().unwrap().provider.sequence, 3);
}
#[test]
fn same_address_in_replacement_tab_cannot_resume() {
    let mut private = fixture(true);
    assert_eq!(
        run(&mut private, "observe", OLD).unwrap_err().1,
        "browser_target_changed"
    );
    assert!(private.task.is_none());
}

#[test]
fn interrupted_provider_reply_cannot_publish_an_observation() {
    for (cause, reported) in [
        ("stale_checkout", "private_browser_interrupted"),
        ("browser_target_changed", "browser_target_changed"),
    ] {
        let mut private = fixture(false);
        let provider = &mut private.task.as_mut().unwrap().provider;
        let authorized = std::cell::Cell::new(true);
        // The first check admits a request. Control or browser identity changes before its reply.
        provider.guard = Some(Box::new(move || {
            if authorized.replace(false) {
                Ok(())
            } else {
                Err(("refused", cause))
            }
        }));
        assert_eq!(
            provider.call("browser_tabs", json!({"action":"list"})),
            Err(("unknown", reported))
        );
        assert_eq!(provider.sequence, 2);
    }
}

#[test]
#[ignore = "disposable local Chrome for Testing"]
fn isolated_human_navigation() {
    use super::super::isolated;
    let mut task = isolated::synthetic();
    task.reference = OLD.into();
    let mut private = Private {
        task: Some(task),
        suspended: false,
    };
    private.suspend();
    isolated::human(private.task.as_ref().unwrap(), "navigate");
    let data = run(&mut private, "observe", OLD).unwrap();
    assert_eq!(data["headings"][0], "Returned");
    let current = data["ref"].as_str().unwrap();
    assert_ne!(current, OLD);
    assert_eq!(run(&mut private, "close", OLD).unwrap_err(), STALE);
    let fields = run(&mut private, "fields", current).unwrap();
    let field = fields["fields"][0]["field"].as_str().unwrap();
    private
        .run(
            "fill",
            &json!([current, field, "Edited"]).to_string(),
            Command::new("unused"),
            PathBuf::new(),
            Box::new(|| Ok(())),
        )
        .unwrap();
    assert_eq!(
        run(&mut private, "observe", current).unwrap()["headings"][0],
        "Edited"
    );
    run(&mut private, "close", current).unwrap();
}

#[test]
fn reload_after_takeover_has_an_uncertain_effect() {
    for interrupted in [false, true] {
        let mut client = fixture(false).task.unwrap().provider;
        let (tx, replies) = std::sync::mpsc::sync_channel(1);
        tx.send(json!({"method":"notifications/bdesk/windows","params":{"reload":"requested"}}))
            .unwrap();
        client.replies = replies;
        let first = std::cell::Cell::new(true);
        client.guard = Some(Box::new(move || {
            if first.replace(false) || !interrupted {
                Ok(())
            } else {
                Err(("refused", "stale_checkout"))
            }
        }));
        let result = discovery::request(client, "reload_extension");
        if interrupted {
            assert_eq!(result, Err(("unknown", "private_browser_interrupted")));
        } else {
            assert!(
                result.unwrap()["next"]
                    .as_str()
                    .unwrap()
                    .contains("same profile")
            );
        }
    }
}
