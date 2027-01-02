use super::*;
#[test]
fn usability_misplaced_edits_name_the_right_tool_without_echoing() {
    for compact in [true, false] {
        for scope in ["private", "personal"] {
            let app = format!("{scope}_app");
            for op in ["type", "append", "select", "insert"] {
                let key = if op == "select" { "range" } else { "text" };
                let args = json!({"action":op,"target":"private-ref",(key):"private-input"});
                assert_eq!(args[key], "private-input");
                assert!(args.get("key").is_none());
                let replies = catalog(compact, &[(&app, args)]);
                let err = &replies[2]["error"];
                let tool = format!("{scope}_{}", if compact { "desktop" } else { op });
                assert_eq!(err["code"], -32602);
                let text = err["message"].as_str().unwrap();
                assert!(
                    text.contains(&tool) && text.contains(key) && text.contains("ref"),
                    "{text}"
                );
                assert!(!text.contains("private-"));
            }
        }
    }
}
