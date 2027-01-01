//! Route by operation only. Keep normal task replies free of documentation.
use bdesk::skill::*;
use serde_json::{Value, json};

pub fn help() {
    println!("Bdesk skill · ~/.local/share/bdesk/current/skills/bdesk/{CORE}");
    println!("Native controls: {DESKTOP} · Batch steps: {PLANS} · Chrome: {BROWSER}");
    println!("Recall: {GUIDES} · Repeat queues: {RECIPES} · Extensions: {PLUGINS}");
}

// Point to one reference per operation family at discovery, rather than
// repeating it for every single-action tool in the expanded catalog.
pub fn catalog(mut tools: Vec<Value>) -> Value {
    let app = format!("{DESKTOP}, {PLANS}");
    for tool in &mut tools {
        let suffix = match tool["name"].as_str().unwrap_or_default() {
            "health" => CORE,
            "private_app" | "personal_app" => &app,
            "private_desktop" | "personal_desktop" | "private_checkout" | "personal_checkout" => {
                DESKTOP
            }
            "private_browser"
            | "personal_browser"
            | "browser_call"
            | "private_browser_call"
            | "browser_windows"
            | "private_browser_windows" => BROWSER,
            "guide" | "map" => GUIDES,
            "recipe" => RECIPES,
            "plugin_list" | "plugin_describe" | "plugin_call" => PLUGINS,
            _ => continue,
        };
        let description = tool["description"].as_str().unwrap_or_default();
        tool["description"] = json!(format!("{description} Bdesk skill: {suffix}"));
    }
    json!({"tools":tools})
}

pub fn annotate(answer: &mut Value, words: &[&str]) {
    let topic = match words {
        ["private" | "personal", rest @ ..] => rest,
        rest => rest,
    };
    // Discovery is a decision point. Never decorate repeated reads, input
    // steps or a third-party command's response based on its payload.
    if answer["status"] == "verified" {
        let file = match topic {
            ["map", "list" | "info" | "search" | "branch", ..]
            | ["guide", "list" | "search" | "show", ..] => GUIDES,
            ["recipe", "list" | "describe", ..] => RECIPES,
            ["plugin", "list" | "describe", ..] => PLUGINS,
            [
                "browser",
                "open" | "attach" | "windows" | "select" | "new-tab" | "new_tab" | "tools"
                | "describe",
                ..,
            ]
            | ["chrome"] => BROWSER,
            [
                "app",
                "list" | "find" | "search" | "launch" | "launch-electron",
                ..,
            ]
            | ["checkout"] => DESKTOP,
            _ => return,
        };
        if let Some(data) = answer["data"].as_object_mut() {
            data.insert("skill".into(), json!(file));
        }
        return;
    }
    answer["skill"] = json!(match topic {
        ["guide" | "map", ..] => GUIDES,
        ["plugin", ..] => PLUGINS,
        ["recipe", ..] => RECIPES,
        ["browser" | "chrome", ..] => BROWSER,
        ["app", "plan", ..] => PLANS,
        _ if matches!(words.first(), Some(&"private" | &"personal")) => DESKTOP,
        _ => CORE,
    });
}
