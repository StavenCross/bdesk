mod browser;
#[cfg(feature = "diagnostics")]
mod diagnostics;
mod guidance;
mod guide;
mod health;
mod map;
mod mcp;
mod personal;
mod plugin;
mod tray;
mod viewer;
mod workspace;
use serde_json::{Value, json};
use std::process::ExitCode;
use workspace::service::Target;

type Result<T> = std::result::Result<T, (&'static str, &'static str)>;
// Check a required host program before any dependent side effects. An
// executable can still change or fail to load between this check and spawn.
fn require_executable(program: impl AsRef<std::path::Path>, code: &'static str) -> Result<()> {
    let path = program.as_ref();
    if path.is_file() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok() {
        Ok(())
    } else {
        Err(("unavailable", code))
    }
}

fn reply(result: Result<Value>) -> Value {
    match result {
        Ok(data) if data["status"] == "interrupted" && data.get("failed_step").is_some() => {
            json!({"status":"interrupted","code":data["reason"],"data":data})
        }
        Ok(data) => json!({"status":"verified","data":data}),
        Err((status, code)) => json!({"status":status,"code":code}),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Ok(parent) = std::env::var("BDESK_RECIPE") {
        let op = args.first().map(String::as_str);
        let mismatch = match op {
            Some("private") => parent != "agent",
            Some("personal" | "browser" | "open-web") => parent != "human",
            Some("mcp") => true,
            _ => false,
        };
        // Personal Chrome is served outside the workspace request socket.
        if parent == "human"
            && op == Some("browser")
            && !workspace::service::plugin_context(Target::Personal)
                .is_ok_and(|v| v["status"] == "verified")
        {
            println!("{}", reply(Err(("refused", "stale_checkout"))));
            return ExitCode::from(2);
        }
        if mismatch
            || (matches!(op, Some("private" | "personal"))
                && matches!(
                    args.get(1).map(String::as_str),
                    Some("checkout" | "release" | "play" | "handback")
                ))
        {
            println!("{}", reply(Err(("refused", "recipe_target_mismatch"))));
            return ExitCode::from(2);
        }
    }
    if args == ["mcp"] || args == ["mcp", "--compact"] {
        return mcp::serve(args.len() == 2);
    }
    let words = args.iter().map(String::as_str).collect::<Vec<_>>();
    if let ["open-web", url] = words.as_slice() {
        return if workspace::service::open_web(url).is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        };
    }
    #[cfg(feature = "diagnostics")]
    let started = diagnostics::begin(None);
    let result = match words.as_slice() {
        ["map", rest @ ..] => map::cli(rest),
        ["guide", "--help"] => {
            guide::help();
            return ExitCode::SUCCESS;
        }
        ["guide", rest @ ..] => guide::cli(rest),
        ["recipe", rest @ ..] => plugin::recipe::cli(rest, None),
        ["private", "recipe", rest @ ..] => plugin::recipe::cli(rest, Some("agent")),
        ["personal", "recipe", rest @ ..] => plugin::recipe::cli(rest, Some("human")),
        ["plugin", rest @ ..] => plugin::cli(rest, None),
        ["private", "plugin", rest @ ..] => plugin::cli(rest, Some("agent")),
        ["personal", "plugin", rest @ ..] => plugin::cli(rest, Some("human")),
        ["health"] => Ok(health::report()),
        ["version"] => Ok(
            json!({"edition":bdesk::package::EDITION,"title":bdesk::package::LABEL,"version":env!("CARGO_PKG_VERSION"),"packaged":bdesk::package::PACKAGED,"revision":option_env!("BDESK_REVISION")}),
        ),
        ["view"] => viewer::run("full"),
        ["view", mode @ ("toggle" | "preview")] => viewer::run(mode),
        ["tray"] => tray::serve(),
        ["private", "check"] => workspace::check(),
        ["private", "serve"] => workspace::service::serve(Target::Private),
        ["private", "browser", "enroll"] => browser::enroll(true),
        ["browser", "enroll"] => browser::enroll(false),
        ["private", "browser", "check"] => browser::task::invoke_private("check", &[]),
        ["private", "browser", args @ ..] => {
            browser::task::cli(args, browser::task::invoke_private)
        }
        ["private", rest @ ..] => workspace::service::call(Target::Private, rest),
        ["personal", "probe"] => personal::probe(),
        ["personal", "serve"] => workspace::service::serve(Target::Personal),
        ["personal", "stop"] => Err(("refused", "invalid_command")),
        ["personal", rest @ ..] => workspace::service::call(Target::Personal, rest),
        ["browser", "check"] => browser::check(),
        ["browser", "serve"] => browser::task::serve(None),
        ["browser", "serve", binding] => browser::task::serve(Some(binding)),
        ["browser", args @ ..] => browser::task::cli(args, browser::task::invoke),
        ["--help"] => {
            guidance::skill::help();
            println!(
                "bdesk map list | info ID [--full] | search ID QUERY | branch ID PARENT [--offset N]\nbdesk map clear ID | clear-all | enable | disable\n{}",
                map::HELP
            );
            guide::help();
            println!("bdesk recipe list [SEARCH] | describe ID | enable ID | disable ID\nbdesk [private|personal] recipe run ID < arguments.json\nbdesk plugin install FILE.tar.gz | remove ID\nbdesk [private|personal] plugin ID COMMAND < arguments.json\nbdesk plugin list [APP_ID] | describe ID | enable ID | disable ID | ID COMMAND < arguments.json\nbdesk health          Check desktop services and browser prerequisites without launching them\nbdesk tray            Start the optional desktop tray launcher\nbdesk view            View the private workspace and take control\nbdesk mcp [--compact] Run the local stdio interface\nbdesk [private] browser enroll    Save or replace Playwright pairing in a local terminal\nbdesk browser check   Verify paired personal Chrome using a disposable Example Domain tab
bdesk browser open < url | navigate REF < url | new-tab REF < url | observe REF | tabs REF [CURSOR] | links REF [CURSOR] | close REF
bdesk [private] browser windows [CURSOR] | select TARGET   List eligible tabs or attach by target
bdesk [private] browser reload-extension    Request an idle extension reload. Verify with windows.
bdesk browser attach --pick | attach < url    Choose one existing personal tab. close REF detaches shared tabs.
bdesk [private] browser tools REF | describe REF TOOL | call REF TOOL < arguments.json
bdesk browser fields REF | fill REF FIELD < text    Non-sensitive input only
bdesk browser read REF CURSOR    Use start for the first page
bdesk private|personal screenshot desktop[:full] | window:REF[:full] | region:X,Y,W,H   Visible pixels to temporary PNG
bdesk private|personal pointer desktop|IMAGE_REF ACTION:X,Y    hover, click, double-click, right-click, scroll-up, scroll-down, drag:X,Y:X,Y or personal WINDOW_REF shortcut:Ctrl+A
bdesk personal probe  Check primary output and advertised capabilities
bdesk personal serve | status | checkout | handback | release
bdesk personal screen-check   Verify indicator via temporary primary monitor sharing
bdesk personal app list available | search NAME_OR_ID | launch ID | launch-electron ID | web TARGET [ROLE [NAME]] [--offset OFFSET] | find TITLE | focus WINDOW_OR_CONTROL | controls WINDOW [ROLE [NAME]] [--offset OFFSET] | focused WINDOW [ROLE [NAME]] | wait WINDOW [ROLE [NAME]] | inspect CONTROL | read CONTROL [START:END or caret] | options COMBO | choose ITEM | expand REF | collapse REF | set-value REF NUMBER | press CONTROL | hover CONTROL | click CONTROL | double-click CONTROL | right-click CONTROL | scroll-up CONTROL | scroll-down CONTROL
    Human Desktop pointer actions require a mapped center. Use the refreshed ref from inspect and verify the result.
bdesk personal select ENTRY START:END | insert ENTRY < input | type ENTRY < input | append ENTRY < input
bdesk personal new PATH | observe | type REF | append REF | save REF | close REF | reopen
bdesk personal new-x11 PATH | hover REF BUTTON_NAME | drag REF X,Y:X,Y | click REF X,Y | key REF < letter    Explicit foreground authority only
bdesk private|personal app keys|paste TARGET < text    Focus first. keys types printable US ASCII. paste replaces clipboard and sends Ctrl+V once for UTF-8. Inspect before retrying.
bdesk private|personal app plan TARGET < steps.json    Prefer 1-12 predictable steps. For multiple results send {{\"plans\":[[...],[...]]}} with up to 20 Plans on one window. Read data.results in order. Stops at failed_plan. For embedded apps start with action web. Queries web/controls/wait accept search instead of name. For name_truncated use a unique search then inspect with target previous. Example plan [{{\"action\":\"type\",\"name\":\"Query\",\"text\":\"Blue\"}},{{\"action\":\"press\",\"name\":\"Apply\"}}]. Each needs action. Use controls/wait, type (text), focused keys/paste (text without selector), press, invoke (exact advertised name in value), hover, click, double-click, right-click, scroll-up, scroll-down, focus, read, inspect, append, insert, choose, expand, collapse or private shortcut (keys). Match exact role/name or target previous after a unique query. Optional check after input waits for role/name. On interruption see data.next and retry_from. Restore web before resuming embedded steps.
Use --compact before or after the role. Use --name --compact for that literal name.
bdesk private|personal app tree|web-tree TARGET [--path 0/1] [--offset OFFSET] [--search TEXT] [--compact] | diagnose|diagnose-web TARGET | inspect REF [--offset N] | invoke REF ACTION
bdesk private shortcut APP_OR_editor KEYS    One chord such as Ctrl+A or Escape
bdesk private select ENTRY_REF START:END | insert ENTRY_REF < input | append ENTRY_REF < input
bdesk private type ENTRY_REF < input    Replace the whole field. Empty input clears it.
bdesk private app search NAME_OR_ID | launch ID | launch-electron ID | web TARGET [ROLE [NAME]] [--offset OFFSET] | window APP_OR_editor | list available | list owned | focus APP_OR_editor_OR_control | controls APP_OR_editor [ROLE [NAME]] [--offset OFFSET] | focused APP_OR_editor [ROLE [NAME]] | wait APP_OR_editor [ROLE [NAME]] | inspect CONTROL_REF | read CONTROL [START:END or caret] | options COMBO | choose ITEM | expand REF | collapse REF | set-value REF NUMBER | hover REF | press REF | click REF | double-click REF | right-click REF | scroll-up REF | scroll-down REF
bdesk private check   Test a disposable Xvfb and Openbox workspace
bdesk private serve   Run a private workspace service
bdesk private browser OP ...  Paired private operations including check, excluding attach
bdesk private status | checkout | chrome | focus | observe | release
bdesk private stop | handback   Operator controls
bdesk private new /absolute/new.txt | type REF < input | append REF < input | save REF
bdesk private crop REF X,Y,W,H    Explicit visual fallback within the observed editor or window
bdesk private point REF X,Y    Move inside the observed editor or window
bdesk private click WINDOW_REF X,Y | drag WINDOW_REF X,Y:X,Y    Inside the observed window\nbdesk private close REF | reopen");
            return ExitCode::SUCCESS;
        }
        _ => Err(("refused", "invalid_command")),
    };
    let answer = guidance::explain(envelope(result), &words);
    #[cfg(feature = "diagnostics")]
    let answer = if words != ["version"] {
        let (desktop, op) = match words.as_slice() {
            [d, "app", op, ..] | [d @ ("private" | "personal"), op, ..] => (*d, *op),
            [op, ..] => ("", *op),
            _ => ("", ""),
        };
        diagnostics::record("cli", diagnostics::desktop(desktop), op, started, &answer);
        let mut answer = answer;
        if words == ["health"] {
            answer["data"]["collection"] = json!(diagnostics::state());
        }
        answer
    } else {
        answer
    };
    use std::io::Write;
    let mut output = std::io::stdout().lock();
    if writeln!(output, "{answer}").is_err() || output.flush().is_err() {
        if matches!(
            words.as_slice(),
            ["private", "browser", "call", ..] | ["browser", "call", ..]
        ) {
            browser::task::discard_artifact(&answer);
        }
        return ExitCode::FAILURE;
    }
    if answer["status"] == "verified" {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    }
}
fn envelope(result: Result<Value>) -> Value {
    match result {
        Ok(v) if v.get("status").is_some() => v,
        other => reply(other),
    }
}
