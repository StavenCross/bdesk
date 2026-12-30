use super::*;

#[test]
fn unique_named_snapshot_fields_include_existing_text() {
    let snapshot = r#"- textbox "Empty" [ref=e1]
- textbox "Occupied" [active] [ref=e2]: text
- textbox "Disabled" [disabled] [ref=e3]
- textbox "Repeated" [ref=e4]
- textbox "Repeated" [ref=e5]
- searchbox "Find" [ref=e6]
- textbox "Selector" [ref=div]
- textbox [ref=e7]
- textbox "Second document" [ref=f1e8]
- textbox "Bad frame" [ref=f1xe8]
- textbox "Bad element" [ref=f1e8x]
- textbox "Missing frame" [ref=fe7]
- textbox "Trailing" [ref=e9] [readonly]"#;
    assert_eq!(
        candidates(snapshot),
        vec![
            ("Empty", "e1"),
            ("Occupied", "e2"),
            ("Find", "e6"),
            ("Second document", "f1e8")
        ]
    );
}

pub(super) struct Field {
    key: String,
    label: String,
    target: String,
}
const STALE_FIELD: (&str, &str) = ("refused", "stale_field");

// Playwright can number the main frame after navigation. A frame prefix
// alone cannot establish whether a control belongs to the top document.
fn provider_ref(target: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|v| v.is_ascii_digit());
    let Some((prefix, element)) = target.split_once('e') else {
        return false;
    };
    digits(element) && (prefix.is_empty() || prefix.strip_prefix('f').is_some_and(digits))
}

// Ignore unnamed fields, values, decorations and ambiguous labels.
fn candidates(snapshot: &str) -> Vec<(&str, &str)> {
    let mut named = std::collections::HashMap::new();
    let mut fields = vec![];
    for line in snapshot.lines().map(str::trim_start) {
        let Some(row) = line
            .strip_prefix("- textbox \"")
            .or_else(|| line.strip_prefix("- searchbox \""))
        else {
            continue;
        };
        let Some((label, rest)) = row.split_once("\" [") else {
            continue;
        };
        if label.trim().is_empty()
            || label.len() > 160
            || label.chars().any(char::is_control)
            || label.contains(['"', '\\'])
        {
            continue;
        }
        *named.entry(label).or_insert(0) += 1;
        let rest = rest.strip_prefix("active] [").unwrap_or(rest);
        let Some((target, suffix)) = rest.strip_prefix("ref=").and_then(|s| s.split_once(']'))
        else {
            continue;
        };
        if (suffix.is_empty() || suffix.starts_with(':')) && provider_ref(target) {
            fields.push((label, target));
        }
    }
    fields.retain(|(name, _)| named[name] == 1);
    fields
}

// A field's existing value stays in the browser and provider snapshot.
const CHECK: &str = r#"(a) => {
    if (a.ownerDocument !== document || window !== window.top) return false;
    if (!(a instanceof HTMLTextAreaElement || (a instanceof HTMLInputElement &&
        ['text','search'].includes(a.type))) || !a.isConnected ||
        a.matches(':disabled, [readonly]') || a.closest('[inert], [aria-disabled=true], [aria-readonly=true]') ||
        !a.checkVisibility({visibilityProperty:true, opacityProperty:true}))
        return false;
    return true;
}"#;

impl Task {
    fn inspect_field(&mut self, target: &str, query: &str) -> Result<Value> {
        let reply = self.provider.call(
            "browser_evaluate",
            json!({"target":target,"function":query,"format":"json"}),
        )?;
        serde_json::from_str(page::section(&reply, "Result").ok_or(LOST)?).map_err(|_| LOST)
    }
    fn field_snapshot(&mut self) -> Result<Value> {
        self.verify()?;
        self.provider.call("browser_snapshot", json!({"depth":8}))
    }
    pub(super) fn fields(&mut self) -> Result<Value> {
        self.fields.clear();
        let page = self.field_snapshot()?;
        let (_, body) = page::verified(&page)?;
        let mut result = vec![];
        for (label, target) in candidates(body).into_iter().take(10) {
            if self.inspect_field(target, CHECK)? != true {
                continue;
            }
            let key = nonce().map_err(|_| OFF)?;
            result.push(json!({"label":label,"field":key}));
            self.fields.push(Field {
                key,
                label: label.into(),
                target: target.into(),
            });
        }
        Ok(json!({"fields":result,"model_images":0}))
    }
    pub(super) fn fill(&mut self, key: &str, text: &str) -> Result<Value> {
        if !valid(text) {
            return Err(BAD);
        }
        let pos = self
            .fields
            .iter()
            .position(|f| f.key == key)
            .ok_or(STALE_FIELD)?;
        let field = self.fields.swap_remove(pos);
        self.fields.clear();
        let page = self.field_snapshot()?;
        let (_, snapshot) = page::verified(&page)?;
        if !candidates(snapshot).contains(&(field.label.as_str(), field.target.as_str()))
            || self.inspect_field(&field.target, CHECK)? != true
        {
            return Err(STALE_FIELD);
        }
        self.verify()?;
        self.provider.call(
            "browser_type",
            json!({"target":field.target,"text":text,"submit":false}),
        )?;
        Ok(json!({"filled":true,"observation_required":true}))
    }
}
pub(super) fn valid(text: &str) -> bool {
    text.len() <= 2048 && !text.chars().any(char::is_control)
}

#[test]
#[ignore = "disposable local Chrome for Testing"]
fn isolated_field_mutation() {
    let mut task = super::isolated::form();
    let ready = |task: &mut Task| {
        task.fields().unwrap();
        let field = task
            .fields
            .iter()
            .find(|f| f.label == "Text input")
            .unwrap();
        (field.key.clone(), field.target.clone())
    };
    let (old, _) = ready(&mut task);
    // Navigation outside Bdesk can recreate an identical form.
    task.provider
        .call(
            "browser_navigate",
            json!({"url":"data:text/html,%3Cinput%20aria-label='Text%20input'%3E"}),
        )
        .unwrap();
    assert_eq!(task.fill(&old, "synthetic").err(), Some(STALE_FIELD));
    let (first, target) = ready(&mut task);
    // Swap the empty element for an identical one without changing the URL.
    task.inspect_field(
        &target,
        "(a) => { a.replaceWith(a.cloneNode(true)); return true; }",
    )
    .unwrap();
    assert_eq!(task.fill(&first, "synthetic").err(), Some(STALE_FIELD));
    let (changed, target) = ready(&mut task);
    task.inspect_field(&target, "a => {a.value='outside'; return true;}")
        .unwrap();
    let (populated, _) = ready(&mut task);
    assert_ne!(changed, populated);
    task.fill(&populated, "synthetic").unwrap();
    assert_eq!(
        task.inspect_field(&target, "a => a.value==='synthetic'")
            .unwrap(),
        true
    );
    let (clear, _) = ready(&mut task);
    task.fill(&clear, "").unwrap();
    assert_eq!(
        task.inspect_field(&target, "a => a.value===''").unwrap(),
        true
    );
    let (second, target) = ready(&mut task);
    // The fixture changes the entered value. Dispatch must not be repeated.
    task.inspect_field(
        &target,
        r#"(a) => {
        a.dataset.count='0';
        a.addEventListener('input', () => {
            a.dataset.count=String(Number(a.dataset.count)+1);
            a.value='';
        });
        return true;
    }"#,
    )
    .unwrap();
    assert_eq!(
        task.fill(&second, "synthetic").unwrap()["observation_required"],
        true
    );
    assert_eq!(task.fill(&second, "synthetic").err(), Some(STALE_FIELD));
    assert_eq!(
        task.inspect_field(&target, "a => Number(a.dataset.count)")
            .unwrap(),
        1
    );
    task.provider.shutdown().unwrap();
}

#[test]
#[ignore = "paired disposable form on a second document"]
fn paired_fields_after_navigation() {
    let mut task = Task::open("https://example.com/".into(), || Client::connect(true)).unwrap();
    task.navigate("https://www.selenium.dev/selenium/web/web-form.html")
        .unwrap();
    task.provider
        .call(
            "browser_evaluate",
            json!({"function":r#"async () => {
        const frame = document.createElement('iframe');
        frame.srcdoc = '<input aria-label="Nested test">';
        const ready = new Promise(resolve => frame.onload = () => resolve(true));
        document.body.prepend(frame);
        return await ready;
    }"#}),
        )
        .unwrap();
    let snapshot = task.field_snapshot().unwrap();
    let (_, body) = page::verified(&snapshot).unwrap();
    assert!(body.contains("Nested test"));
    task.fields().unwrap();
    assert!(!task.fields.iter().any(|field| field.label == "Nested test"));
    let field = task
        .fields
        .iter()
        .find(|field| field.label == "Text input")
        .map(|field| field.key.clone());
    let filled = field.map(|id| task.fill(&id, "Fixture Ω"));
    task.close().unwrap();
    assert_eq!(filled.unwrap().unwrap()["filled"], true);
}
