//! API v1. Discovery is entirely static. Only explicit calls run a trusted local program.
mod archive;
mod runner;
use crate::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io::Read, path::PathBuf};

type Failure = (&'static str, &'static str);
const INVALID: Failure = ("refused", "invalid_plugin");
const BAD: Failure = ("refused", "invalid_plugin_arguments");
const IO: Failure = ("unavailable", "plugin_files");
const LIMIT: usize = 65536;
fn id_ok(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}
fn plugin_id(s: &str) -> Result<()> {
    (id_ok(s) && !matches!(s, "list" | "enable" | "disable" | "describe" | "call"))
        .then_some(())
        .ok_or(INVALID)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    #[serde(default)]
    desktop: bool,
    timeout_seconds: Option<u64>,
    api: u32,
    id: String,
    version: String,
    executable: String,
    #[serde(default)]
    apps: Vec<String>,
    commands: BTreeMap<String, Signature>,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Signature {
    description: String,
    #[serde(rename = "inputSchema", skip_serializing_if = "Option::is_none")]
    schema: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    arguments: Option<BTreeMap<String, String>>,
}
impl Signature {
    fn accepts(&self, args: &Value) -> bool {
        let Some(arguments) = &self.arguments else {
            return args.is_object();
        };
        args.as_object().is_some_and(|obj| {
            obj.keys().all(|k| arguments.contains_key(k))
                && arguments.iter().all(|(k, t)| {
                    let Some(v) = obj.get(k) else {
                        return t.ends_with('?');
                    };
                    match t.strip_suffix('?').unwrap_or(t) {
                        "string" => v.is_string(),
                        "integer" => v.is_i64() || v.is_u64(),
                        "number" => v.is_number(),
                        "boolean" => v.is_boolean(),
                        "object" => v.is_object(),
                        "array" => v.is_array(),
                        _ => false,
                    }
                })
        })
    }
}
struct Catalog {
    root: PathBuf,
    settings: PathBuf,
}
impl Catalog {
    fn open() -> Result<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or(IO)?;
        let base = |key, default: &str| {
            std::env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(default))
        };
        Ok(Self {
            root: base("XDG_DATA_HOME", ".local/share").join("bdesk/plugins"),
            settings: base("XDG_CONFIG_HOME", ".config").join("bdesk/enabled"),
        })
    }
    fn load(&self, id: &str) -> Result<Spec> {
        plugin_id(id)?;
        let dir = self.root.join(id);
        let spec = Self::validate_dir(&dir)?;
        if spec.id != id {
            return Err(INVALID);
        }
        Ok(spec)
    }
    fn validate_dir(dir: &std::path::Path) -> Result<Spec> {
        let file = dir.join("plugin.json");
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir())
            || !file
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64)
        {
            return Err(INVALID);
        }
        let s: Spec =
            serde_json::from_slice(&fs::read(file).map_err(|_| IO)?).map_err(|_| INVALID)?;
        if s.api != 1 {
            return Err(("refused", "plugin_api_unsupported"));
        }
        if !(1..=120).contains(&s.timeout_seconds.unwrap_or(15))
            || plugin_id(&s.id).is_err()
            || s.version.is_empty()
            || s.version.len() > 64
            || s.version.chars().any(char::is_control)
            || !s.executable.split('.').all(id_ok)
            || s.commands.is_empty()
            || !s.commands.iter().all(|(name, sig)| {
                id_ok(name)
                    && name != "help"
                    && !sig.description.is_empty()
                    && match (&sig.arguments, &sig.schema) {
                        (None, Some(schema)) => schema["type"] == "object",
                        (Some(arguments), None) => arguments.iter().all(|(k, t)| {
                            id_ok(k)
                                && matches!(
                                    t.strip_suffix('?').unwrap_or(t),
                                    "string"
                                        | "integer"
                                        | "number"
                                        | "boolean"
                                        | "object"
                                        | "array"
                                )
                        }),
                        _ => false,
                    }
            })
        {
            return Err(INVALID);
        }
        let exe = dir.join(&s.executable);
        if !exe.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err(INVALID);
        }
        crate::require_executable(exe, "plugin_not_executable")?;
        Ok(s)
    }
    fn enabled(&self, s: &Spec) -> bool {
        fs::read_to_string(self.settings.join(&s.id)).is_ok_and(|v| v == s.version)
    }
    fn toggle(&self, id: &str, on: bool) -> Result<Value> {
        plugin_id(id)?;
        let path = self.settings.join(id);
        if on {
            let spec = self.load(id)?;
            fs::create_dir_all(&self.settings).map_err(|_| IO)?;
            let mut tmp = tempfile::NamedTempFile::new_in(&self.settings).map_err(|_| IO)?;
            std::io::Write::write_all(&mut tmp, spec.version.as_bytes()).map_err(|_| IO)?;
            tmp.persist(path).map_err(|_| IO)?;
        } else if let Err(e) = fs::remove_file(path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(IO);
        }
        Ok(json!({"id":id,"enabled":on}))
    }
    fn list(&self, app: Option<&str>) -> Result<Value> {
        let mut plugins = BTreeMap::new();
        let entries = match fs::read_dir(&self.root) {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({"plugins":[]})),
            Err(_) => return Err(IO),
        };
        for item in entries {
            let id = item.map_err(|_| IO)?.file_name();
            let Some(id) = id.to_str().filter(|id| plugin_id(id).is_ok()) else {
                continue;
            };
            match self.load(id) {
                Ok(s) if app.is_none_or(|name| s.apps.iter().any(|a| a == name)) => {
                    plugins.insert(id.to_owned(),json!({"id":id,"version":s.version,"enabled":self.enabled(&s),"apps":s.apps}));
                }
                Err((_, code)) if app.is_none() => {
                    plugins.insert(id.to_owned(), json!({"id":id,"enabled":false,"code":code}));
                }
                _ => {}
            }
        }
        Ok(json!({"plugins":plugins.into_values().collect::<Vec<_>>()}))
    }
}
pub fn list(app: Option<&str>) -> Result<Value> {
    Catalog::open()?.list(app)
}
pub fn describe(id: &str) -> Result<Value> {
    let c = Catalog::open()?;
    let s = c.load(id)?;
    Ok(
        json!({"id":id,"api":s.api,"version":s.version,"apps":s.apps,"enabled":c.enabled(&s),"desktop":s.desktop,"timeout_seconds":s.timeout_seconds.unwrap_or(15),"commands":s.commands}),
    )
}
pub fn call(
    id: &str,
    command: &str,
    args: &Value,
    desktop: Option<&str>,
    mcp: bool,
) -> Result<Value> {
    let c = Catalog::open()?;
    let s = c.load(id)?;
    if !c.enabled(&s) {
        return Err(("refused", "plugin_disabled"));
    }
    let sig = s
        .commands
        .get(command)
        .ok_or(("refused", "unknown_plugin_command"))?;
    if !sig.accepts(args) {
        return Err(BAD);
    }
    let request = json!({"api":1,"command":command,"arguments":args}).to_string();
    if request.len() > LIMIT {
        return Err(BAD);
    }
    use crate::workspace::service::{Target, plugin_context};
    let target = match (s.desktop, desktop) {
        (false, None) => None,
        (true, None | Some("agent")) => Some(Target::Private),
        (true, Some("human")) => Some(Target::Personal),
        _ => return Err(BAD),
    };
    let context = target.map(plugin_context).transpose()?;
    if let Some(v) = &context
        && v["status"] != "verified"
    {
        return Ok(v.clone());
    }
    let result = runner::run(
        &c.root.join(id),
        &s.executable,
        request,
        context.as_ref().map(|v| &v["data"]),
        s.timeout_seconds.unwrap_or(15),
        mcp,
    )?;
    if let Some(t) = target
        && !plugin_context(t).is_ok_and(|v| v["status"] == "verified")
    {
        return Err(("unknown", "plugin_interrupted"));
    }
    Ok(result)
}
pub fn cli(words: &[&str], desktop: Option<&str>) -> Result<Value> {
    if desktop.is_some() && (!matches!(words,[id,_] if plugin_id(id).is_ok()) || words[1] == "help")
    {
        return Err(BAD);
    }
    match words {
        ["install", path] if desktop.is_none() && path.ends_with(".tar.gz") => {
            Catalog::open()?.install(path)
        }
        ["remove", id] if desktop.is_none() && !Catalog::open()?.root.join("remove").exists() => {
            Catalog::open()?.remove(id)
        }
        ["list"] => list(None),
        ["list", app] => list(Some(app)),
        ["enable", id] => Catalog::open()?.toggle(id, true),
        ["disable", id] => Catalog::open()?.toggle(id, false),
        ["describe", id] | [id, "help"] => describe(id),
        [id, command] => {
            use std::io::IsTerminal;
            let mut bytes = vec![];
            if !std::io::stdin().is_terminal() {
                std::io::stdin()
                    .take(LIMIT as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| BAD)?;
            }
            if bytes.len() > LIMIT {
                return Err(BAD);
            }
            let args = if bytes.is_empty() {
                json!({})
            } else {
                serde_json::from_slice(&bytes).map_err(|_| BAD)?
            };
            call(id, command, &args, desktop, false)
        }
        _ => Err(BAD),
    }
}
