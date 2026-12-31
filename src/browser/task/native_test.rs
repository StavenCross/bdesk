//! Real selected page in the disposable fork fixture. No user pages or accounts.
use super::*;

pub(super) fn interact(task: &mut Task) {
    transfer(task);
    let schema = task
        .native("describe", &["browser_run_code_unsafe".into()])
        .unwrap();
    assert!(schema["description"].as_str().unwrap().contains("Unsafe"));
    let title = task
        .native(
            "call",
            &[
                "browser_run_code_unsafe".into(),
                r#"{"code":"async page => page.title()"}"#.into(),
            ],
        )
        .unwrap();
    assert!(title.to_string().contains("BdeskChoice"));
    let names = task.native("tools", &[]).unwrap();
    assert!(
        names["tools"]
            .as_array()
            .unwrap()
            .contains(&json!("browser_click"))
    );
    let schema = task
        .native("describe", &["browser_snapshot".into()])
        .unwrap();
    assert!(
        schema["inputSchema"]["properties"]
            .get("filename")
            .is_none()
    );
    assert!(
        task.native("call", &["browser_close".into(), "{}".into()])
            .is_err()
    );
    assert!(
        task.native(
            "call",
            &["browser_snapshot".into(), r#"{"filename":"test"}"#.into()]
        )
        .is_err()
    );
    assert_eq!(
        task.native("call", &["browser_find".into(), "{}".into()])
            .unwrap_err(),
        ("refused", "browser_read_failed")
    );
    let mut call = |name: &str, args: Value| {
        task.native("call", &[name.into(), args.to_string()])
            .unwrap()
    };
    let page = call("browser_snapshot", json!({}));
    let text = page["content"][0]["text"].as_str().unwrap();
    let target = |name: &str| {
        text.lines()
            .find(|line| line.contains(name) && line.contains("[ref="))
            .unwrap()
            .split_once("[ref=")
            .unwrap()
            .1
            .split(']')
            .next()
            .unwrap()
    };
    call(
        "browser_type",
        json!({"target":target("Original"),"text":"Native"}),
    );
    call(
        "browser_select_option",
        json!({"target":target("Color"),"values":["blue"]}),
    );
    call("browser_click", json!({"target":target("Apply")}));
    assert!(
        call("browser_snapshot", json!({}))
            .to_string()
            .contains("Native-blue")
    );
}

#[test]
fn transfer_calls_reach_native_provider() {
    for name in [
        "browser_file_upload",
        "browser_drop",
        "browser_handle_dialog",
    ] {
        assert!(native::arguments(name, "{}").is_ok(), "{name}");
    }
}

fn transfer(task: &mut Task) {
    let source = tempfile::tempdir().unwrap();
    let paths: Vec<_> = ["a/shared.txt", "b/shared.txt", "blue sky ☀.txt"]
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let file = source.path().join(p);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, i.to_string()).unwrap();
            file
        })
        .collect();
    let setup = r#"() => {
        const box=document.createElement('div');
        box.id='fixture';
        box.innerHTML='<input type=file multiple><button>Attach</button><button>Confirm</button><button>Drop here</button>';
        document.body.append(box);
        const [files,attach,ask,drop]=box.children;
        const draft=document.createElement('article');
        draft.innerHTML='<input aria-label="Headline"><div role="textbox" aria-label="Message" contenteditable="true"></div><select aria-label="Flair"><option>General</option><option>Project</option></select>';
        box.append(draft);
        const read=async list=>document.body.dataset.result=(await Promise.all(Array.from(list,f=>f.text()))).join('');
        files.onchange=()=>read(files.files);
        attach.onclick=()=>files.click();
        ask.onclick=()=>document.body.dataset.result=String(confirm('Continue?'));
        drop.ondragover=e=>e.preventDefault();
        drop.ondrop=e=>{e.preventDefault(); read(e.dataTransfer.files)};
    }"#;
    let eval = |t: &mut Task, script: &str| {
        t.provider
            .call("browser_evaluate", json!({"function":script}))
            .unwrap()
    };
    eval(task, setup);
    let calls = std::cell::Cell::new(0);
    let bytes = std::cell::Cell::new(0);
    let call = |t: &mut Task, name: &str, a: Value| {
        let result = t
            .native("call", &[name.into(), a.to_string()])
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        bytes.set(bytes.get() + result.to_string().len());
        calls.set(calls.get() + 1);
        result
    };
    let target = |t: &mut Task, button: &str| {
        let page = call(t, "browser_snapshot", json!({}));
        page["content"][0]["text"]
            .as_str()
            .unwrap()
            .lines()
            .find(|s| s.contains(button) && s.contains("[ref="))
            .unwrap()
            .split_once("[ref=")
            .unwrap()
            .1
            .split(']')
            .next()
            .unwrap()
            .to_string()
    };
    let title = target(task, "Headline");
    call(
        task,
        "browser_type",
        json!({"target":title,"text":"Garden notes"}),
    );
    let message = target(task, "Message");
    call(
        task,
        "browser_type",
        json!({"target":message,"text":"Spring planting"}),
    );
    let flair = target(task, "Flair");
    call(
        task,
        "browser_select_option",
        json!({"target":flair,"values":["Project"]}),
    );
    call(
        task,
        "browser_evaluate",
        json!({"function":r#"()=>{
       const editor=document.querySelector('article div');
       const bold=document.createElement('strong');
       bold.textContent=editor.textContent;
       const link=document.createElement('a');
       link.href='https://example.com/';
       link.textContent='Guide';
       editor.replaceChildren(bold,link);
    }"#}),
    );
    for cancel in [true, false] {
        let r = target(task, "Attach");
        call(task, "browser_click", json!({"target":r}));
        let blocked = task.native("call", &["browser_snapshot".into(), "{}".into()]);
        assert_eq!(blocked.unwrap_err().1, "file_chooser_open");
        call(
            task,
            "browser_file_upload",
            if cancel {
                json!({})
            } else {
                json!({"paths":paths})
            },
        );
    }
    let check = |t: &mut Task, value: &str| {
        let now = Instant::now();
        while !eval(t, "()=>document.body.dataset.result")
            .to_string()
            .contains(value)
        {
            assert!(now.elapsed() < Duration::from_secs(3), "missing {value}");
        }
    };
    check(task, "012");
    let verified = call(
        task,
        "browser_evaluate",
        json!({"function":r#"()=>{
        const [title,editor,flair]=document.querySelector('article').children;
        return title.value==='Garden notes' && editor.querySelector('strong').textContent==='Spring planting'
           && editor.querySelector('a').href==='https://example.com/' && flair.value==='Project'
           && document.querySelector('#fixture input').files.length===3 && document.body.dataset.result==='012'
           ? 'verified-draft' : 'mismatch';
    }"#}),
    );
    assert!(verified.to_string().contains("verified-draft"));
    eprintln!(
        "draft incl cancellation: {} successful native calls, {} data bytes",
        calls.get(),
        bytes.get()
    );
    let r = target(task, "Confirm");
    call(task, "browser_click", json!({"target":r}));
    call(task, "browser_handle_dialog", json!({"accept":true}));
    check(task, "true");
    let r = target(task, "Drop here");
    call(task, "browser_drop", json!({"target":r,"paths":paths}));
    check(task, "012");
    eval(task, "()=>document.querySelector('#fixture').remove()");
}

#[test]
fn provider_additions_do_not_require_new_commands() {
    assert!(native::arguments("browser_future_action", "{}").is_ok());
    assert!(
        native::arguments(
            "browser_run_code_unsafe",
            r#"{"code":"async page => page.title()"}"#
        )
        .is_ok()
    );
}

#[test]
fn bounded_results_keep_complete_lines_and_redact_network() {
    let large = json!({"content":[{"type":"text","text":format!("### Snapshot\n- button \"Open\" [ref=e1]\n{}", "☀".repeat(12000))}]});
    let out = native::compact("browser_snapshot", "t", &large);
    assert_eq!(out["truncated"], true);
    assert!(out.to_string().contains("ref=e1") && out.to_string().len() <= 12000);
    let net = json!({"content":[{"type":"text","text":"### Result\n2. [GET] https://fiction:private@site.example/path?q=private => [200] OK\n### Page\n- Page URL: private"}]});
    let out = native::compact("browser_network_requests", "t", &net);
    assert!(out.to_string().contains("site.example") && !out.to_string().contains("private"));
    let net = json!({"content":[{"type":"text","text":"### Result\n#2 [GET] https://site.example/private\n  General\n    status:    [200] OK\n  Request headers\n    value: private"}]});
    let out = native::compact("browser_network_request", "t", &net);
    assert!(out.to_string().contains("200") && !out.to_string().contains("private"));
}
// A rejected action can leave the form and selected files intact. Verify the
// actual worker lifecycle, not just the error returned by the native adapter.
pub(super) fn recover(task: Task) -> Task {
    let r = task.reference.clone();
    let mut active = Some(task);
    let call = |holder: &mut Option<Task>, tool: &str, params: Value| {
        execute(
            holder,
            "call",
            &[r.clone(), tool.into(), params.to_string()],
            || unreachable!(),
        )
        .unwrap()
    };
    let setup = json!({"function":"()=>{let f=document.createElement('input');f.id='upload';f.type='file';document.body.append(f);f.click()}"});
    call(&mut active, "browser_evaluate", setup).0.unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("note.txt");
    fs::write(&file, "later-read").unwrap();
    call(&mut active, "browser_file_upload", json!({"paths":[file]}))
        .0
        .unwrap();
    let (err, end) = call(&mut active, "browser_drop", json!({"target":"body"}));
    assert_eq!(err.unwrap_err().0, "unknown");
    assert!(!end, "A healthy provider must survive a rejected action");
    let (out, end) = call(
        &mut active,
        "browser_evaluate",
        json!({"function":"async()=>{const f=document.querySelector('#upload');const text=await f.files[0].text(); f.remove();return text}"}),
    );
    assert!(!end && out.unwrap().to_string().contains("later-read"));
    active.unwrap()
}
