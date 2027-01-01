# Local recipes

A recipe saves a task you already know how to do. It can combine Bdesk commands,
plugins and installed programs. A plan groups steps inside one focused window.
A recipe can move between applications.

## Try Hello world

This example uses the Agent Desktop, paired Chrome, KWrite, Bash and jq. It opens
https://example.com/, checks the page title, creates a temporary note, writes
“Hello world” and reads it back. It leaves the tab and unsaved note open.

![The resulting KWrite note on a disposable Agent Desktop](../assets/demos/hello-world.png)

After installing Bdesk, inspect the two files. Copy the directory once. If the
destination already exists, inspect your local copy before making changes.

```bash
src="$HOME/.local/share/bdesk/current/examples/hello-world"
dest="${XDG_DATA_HOME:-$HOME/.local/share}/bdesk/recipes/hello-world"
cat "$src/recipe.json" "$src/run"
mkdir -p "$(dirname "$dest")"
mkdir "$dest" && cp "$src/recipe.json" "$src/run" "$dest/"
bdesk recipe list hello
bdesk recipe describe hello-world
```

### If Hello world is missing

Use the same terminal and data directory as the copy step. These checks only
inspect the files and the catalog. No browser pairing or desktop input is needed.

```bash
recipe="${XDG_DATA_HOME:-$HOME/.local/share}/bdesk/recipes/hello-world"
printf '%s\n' "$recipe"
ls -l "$recipe/recipe.json" "$recipe/run"
cat "$recipe/recipe.json"
bdesk recipe list hello
bdesk recipe describe hello-world
```

For example, with `XDG_DATA_HOME=/tmp/bdesk-example/data`, the two files belong
directly in `/tmp/bdesk-example/data/bdesk/recipes/hello-world/`.

| What you see | What to check |
| --- | --- |
| `list` returns an empty `data.recipes` array | Check the printed directory. A copy in a different data directory is invisible to this shell. |
| The list entry or `describe` reports `invalid_recipe` | Check for a nested folder and compare `"id": "hello-world"` in `recipe.json` with the folder name. They must match. |
| `recipe_not_executable` | Check the execute bits on `run` in the `ls -l` output. |

On a fresh copy, `list` shows `hello-world` with `enabled: false` and
`ready: false`. That is expected before enabling it. Check that `describe`
shows the printed directory in `data.path` and `1.0.0` in `data.version`.

### Enable and run Hello world

**Only enable code you trust.** A recipe runs as your Linux user. It can access
files, the network and applications. This is not a sandbox. Enabling records
the declared version. Edits that keep that version take effect immediately.

```bash
bdesk recipe enable hello-world
bdesk private checkout
# Continue only after a successful checkout.
printf '%s' '{}' | bdesk private recipe run hello-world
bdesk private release
```

To stop future runs use `bdesk recipe disable hello-world`. Remove your own
folder to uninstall it. Updating Bdesk leaves your copy alone.

## MCP

Both catalogs expose `recipe`. Use these arguments for the CLI example
above, one call at a time. Inspect the description before enabling the
Recipe with the CLI. Run only after checkout on the Agent Desktop.

```jsonl
{"action":"list","search":"hello"}
{"action":"describe","id":"hello-world"}
{"action":"run","id":"hello-world","desktop":"agent","arguments":{}}
```

Search is optional. Check the KWrite note before releasing your checkout.
If the run stops early, [inspect partial effects](#failure-and-recovery).

## Create your own

1. Complete the task with ordinary CLI calls. Identify what changes on each run.
2. Copy the [example](../examples/hello-world) under a new folder name. Set the
   same ID in recipe.json. Edit run and make it executable with `chmod +x run`.
3. Run `bdesk recipe describe ID` to check the manifest without executing code.
   Test against a disposable target. Review before enabling. Increment the recipe
   version when you want the user to enable an update explicitly.

The manifest requires api 1, id, version, description, effects, desktop and
arguments. Use a lowercase ID starting with a letter and up to 64 letters,
digits, hyphens or underscores. Use the [plugin argument types](plugins.md),
including a trailing question mark for optional fields. For example:

```json
{
  "api": 1,
  "id": "count-words",
  "version": "1",
  "description": "Count words with the text metrics plugin",
  "effects": "Reads supplied text",
  "desktop": false,
  "arguments": {"text": "string"},
  "requires": {"text_metrics": ["count"]},
  "timeout_seconds": 15
}
```

The optional requires map names enabled plugins and their commands. A disabled
or missing dependency appears in missing. Ready means enabled with dependencies
available. It does not test app state, a browser pairing or a checkout.

## Run protocol

Bdesk starts run in its directory, passes one JSON object on stdin and expects
one JSON response on stdout. Example request and successful response:

```json
{"api":1,"id":"count-words","arguments":{"text":"Blue sky"}}
```

```json
{"status":"ok","data":{"words":2}}
```

Use the absolute executable in BDESK_BIN. The program inherits the same limited
environment as a [plugin](plugins.md). PATH is /usr/bin:/bin. Read parameters as
data, never as shell commands. Do not include secrets or personal destinations in
shared examples. Keep output concise. The limits are 64 KiB input, 256 KiB output
and 60 seconds by default, configurable from 1 to 120 seconds.

Desktop recipes require an existing checkout. Use the matching CLI prefix for
every command, private for BDESK_DESKTOP=agent or personal for human. The default
is agent. A recipe can support just one desktop and refuse the other before acting.
Use `private browser` for Agent Chrome and `browser` for Human Chrome.
Unprefixed desktop plugin calls inherit the recipe target. Use normal child
processes for plugin commands. Do not replace the workflow process with exec.
Do not acquire a new session, switch on failure or call another recipe. Use
desktop false only for tasks that need no desktop. Never release the caller's
checkout. A recipe may call plugins. Plugins should not chain commands recursively.

## Failure and recovery

Return a structured error with a stable code and an observation the caller can make.
Exit zero for a well-formed response, including application-level failures.

```json
{"status":"error","code":"check_note","data":{"failed_step":"write","effect":"possible"},"next":"Read the open note before typing again."}
```

A timeout, Stop, takeover or broken connection can leave partial effects.
Bdesk does not replay commands or undo earlier steps. Stop and takeover apply
to Bdesk desktop operations. Ordinary external programs are responsible for their
own effects. Keep children in the foreground and never detach background jobs.
An interrupted process may leave no step details. Inspect before continuing.
