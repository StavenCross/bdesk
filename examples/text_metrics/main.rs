//! Standalone example of the command protocol. No Bdesk libraries required.
use serde_json::{Value, json};

fn reply(request: &Value) -> Value {
    if request["api"] == 1
        && request["command"] == "count"
        && let Some(text) = request["arguments"]["text"].as_str()
    {
        return json!({"status":"ok","data":{
            "words":text.split_whitespace().count(),
            "lines":text.lines().count(),
            "characters":text.chars().count()
        }});
    }
    json!({"status":"error","code":"bad_request"})
}

fn main() {
    let request = serde_json::from_reader(std::io::stdin()).unwrap_or(Value::Null);
    println!("{}", reply(&request));
}

#[test]
fn counts_unicode_and_line_breaks() {
    let r = reply(&json!({"api":1,"command":"count","arguments":{"text":"a b\n☀"}}));
    assert_eq!(r["data"], json!({"words":3,"lines":2,"characters":5}));
    assert_eq!(reply(&Value::Null)["status"], "error");
}
