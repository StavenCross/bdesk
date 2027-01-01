//! A local workflow has one entry point. Discovery never executes user code.
use super::*;
const INVALID: Failure = ("refused", "invalid_recipe");
const BAD: Failure = ("refused", "invalid_recipe_arguments");

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    api: u32,
    id: String,
    version: String,
    description: String,
    effects: String,
    desktop: bool,
    #[serde(default)]
    requires: BTreeMap<String, Vec<String>>,
    arguments: BTreeMap<String, String>,
    timeout_seconds: Option<u64>,
}
fn catalog() -> Result<Catalog> {
    let mut c = Catalog::open()?;
    c.root.set_file_name("recipes");
    c.settings.set_file_name("enabled-recipes");
    Ok(c)
}
fn load(c: &Catalog, id: &str) -> Result<Recipe> {
    if !id_ok(id) {
        return Err(INVALID);
    }
    let dir = c.root.join(id);
    let file = dir.join("recipe.json");
    let run = dir.join("run");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir())
        || !file
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64)
        || !run.symlink_metadata().is_ok_and(|m| m.is_file())
    {
        return Err(INVALID);
    }
    crate::require_executable(run, "recipe_not_executable")?;
    let r: Recipe =
        serde_json::from_slice(&fs::read(file).map_err(|_| INVALID)?).map_err(|_| INVALID)?;
    if r.api != 1
        || r.id != id
        || r.version.is_empty()
        || r.version.len() > 64
        || r.version.chars().any(char::is_control)
        || r.description.trim().is_empty()
        || r.effects.trim().is_empty()
        || !(1..=120).contains(&r.timeout_seconds.unwrap_or(60))
        || !r.requires.iter().all(|(name, cmds)| {
            plugin_id(name).is_ok() && !cmds.is_empty() && cmds.iter().all(|cmd| id_ok(cmd))
        })
        || !valid_types(&r.arguments)
    {
        return Err(INVALID);
    }
    Ok(r)
}

impl Recipe {
    fn missing(&self) -> Result<Vec<String>> {
        let plugins = Catalog::open()?;
        let mut missing = vec![];
        for (name, commands) in &self.requires {
            let spec = plugins
                .load(name)
                .ok()
                .filter(|s| plugins.enabled(s) && (!s.desktop || self.desktop));
            for command in commands {
                if !spec
                    .as_ref()
                    .is_some_and(|s| s.commands.contains_key(command))
                {
                    missing.push(format!("{name}.{command}"));
                }
            }
        }
        Ok(missing)
    }
    fn info(&self, c: &Catalog, detail: bool) -> Result<Value> {
        let missing = self.missing()?;
        let enabled = c.version_enabled(&self.id, &self.version);
        let mut value = if detail {
            json!(self)
        } else {
            json!({"id":self.id,"description":self.description})
        };
        value["enabled"] = json!(enabled);
        value["ready"] = json!(enabled && missing.is_empty());
        value["missing"] = json!(missing);
        if detail {
            value["path"] = json!(c.root.join(&self.id));
            value = crate::guide::describe("recipe", &self.id, value);
        }
        Ok(value)
    }
}

fn list(search: &str) -> Result<Value> {
    let c = catalog()?;
    let empty = || {
        json!({"recipes":[],"skill":bdesk::skill::RECIPES,
        "next":"For a repeatable workflow, test a small batch before saving a local Recipe."})
    };
    let entries = match fs::read_dir(&c.root) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(empty()),
        Err(_) => return Err(IO),
    };
    let mut rows = BTreeMap::new();
    let q = search.to_lowercase();
    for entry in entries {
        let name = entry.map_err(|_| IO)?.file_name();
        let Some(id) = name.to_str().filter(|s| id_ok(s)) else {
            continue;
        };
        let row = match load(&c, id) {
            Ok(r)
                if id.contains(&q)
                    || r.description.to_lowercase().contains(&q)
                    || r.requires.keys().any(|k| k.contains(&q)) =>
            {
                r.info(&c, false)?
            }
            Err((_, code)) if id.contains(&q) => json!({"id":id,"ready":false,"code":code}),
            _ => continue,
        };
        rows.insert(id.to_owned(), row);
    }
    if rows.is_empty() {
        return Ok(empty());
    }
    Ok(json!({"recipes":rows.into_values().collect::<Vec<_>>()}))
}

fn run(id: &str, args: &Value, desktop: Option<&str>, mcp: bool) -> Result<Value> {
    if std::env::var_os("BDESK_RECIPE").is_some() {
        return Err(("refused", "nested_recipe"));
    }
    let c = catalog()?;
    let r = load(&c, id)?;
    if !c.version_enabled(id, &r.version) {
        return Err(("refused", "recipe_disabled"));
    }
    if !r.missing()?.is_empty() {
        return Err(("refused", "recipe_dependencies"));
    }
    if !accepts(&r.arguments, args) || (!r.desktop && desktop.is_some()) {
        return Err(BAD);
    }
    let request = json!({"api":1,"id":id,"arguments":args}).to_string();
    if request.len() > LIMIT {
        return Err(BAD);
    }
    execute(
        &c.root.join(id),
        "run",
        request,
        (r.desktop, desktop),
        r.timeout_seconds.unwrap_or(60),
        mcp,
        true,
    )
}

pub(crate) fn cli(words: &[&str], desktop: Option<&str>) -> Result<Value> {
    match words {
        ["run", id] => run(id, &read_args()?, desktop, false),
        _ if desktop.is_some() => Err(BAD),
        ["list"] => list(""),
        ["list", q] => list(q),
        ["describe", id] => {
            let c = catalog()?;
            load(&c, id)?.info(&c, true)
        }
        ["enable", id] => {
            let c = catalog()?;
            c.set_version(id, Some(&load(&c, id)?.version))
        }
        ["disable", id] if id_ok(id) => catalog()?.set_version(id, None),
        _ => Err(BAD),
    }
}

pub(crate) fn mcp(args: &Value) -> Option<Result<Value>> {
    let count = args.as_object()?.len();
    Some(match args["action"].as_str()? {
        "list" if count == 1 => list(""),
        "list" if count == 2 => list(args["search"].as_str()?),
        "describe" if count == 2 => cli(&["describe", args["id"].as_str()?], None),
        "run" if args["arguments"].is_object() => {
            let desktop = match args.get("desktop") {
                None if count == 3 => None,
                Some(d) if count == 4 => Some(d.as_str()?),
                _ => return None,
            };
            run(args["id"].as_str()?, &args["arguments"], desktop, true)
        }
        _ => return None,
    })
}
