# Bdesk command plugins · API v1

Add named commands without changing Bdesk or registering a separate MCP server.
An installed plugin is a directory with a static manifest and one executable entry point.
The executable can be written in any language. Bdesk starts it only on an explicit call.
With no plugins installed the catalog is empty.

## Try the example

Review the [permissions](#install-and-trust) before enabling any Plugin.
The example runs a local word counter with your user permissions.

Use a build that lists `plugin` in `bdesk --help`. From the Bdesk source root, run
the following in Bash. This example uses a disposable configuration and data directory.
It needs a Rust toolchain and the usual [build dependencies](build.md).

```bash
cargo build --locked --example text_metrics
(
  set -eu
  scratch=$(mktemp -d)
  export XDG_DATA_HOME="$scratch/data" XDG_CONFIG_HOME="$scratch/config"
  dir="$XDG_DATA_HOME/bdesk/plugins/text_metrics"
  mkdir -p "$dir"
  install -m 644 examples/text_metrics/plugin.json "$dir/"
  install -m 755 target/debug/examples/text_metrics "$dir/"
  bdesk plugin list
  bdesk plugin text_metrics help
  bdesk plugin enable text_metrics
  printf '%s' '{"text":"Blue sky ☀"}' | bdesk plugin text_metrics count
  bdesk plugin disable text_metrics
)
```

Expect three words and ten Unicode scalar values. No desktop checkout is needed for this example.

## MCP and CLI

To try the count from MCP, start the server inside the example subshell
after enabling the Plugin and before disabling it. A server outside that
environment may see a different catalog.

Both standard and compact MCP advertise the same three tools. Enabling and
disabling are CLI operations. Matching an app ID neither starts an app nor
selects a window. Always identify your intended target before acting.

| CLI | MCP | Example arguments |
| --- | --- | --- |
| bdesk plugin list [APP_ID] | plugin_list | `{}` or `{"app":"org.example.Editor"}` |
| bdesk plugin describe ID | plugin_describe | `{"plugin":"text_metrics"}` |
| bdesk plugin ID COMMAND | plugin_call | `{"plugin":"text_metrics","command":"count","arguments":{"text":"Blue sky ☀"}}` |

## Install and trust

Install a reviewed plugin folder as
`$XDG_DATA_HOME/bdesk/plugins/PLUGIN_ID` (default `~/.local/share/bdesk/plugins/PLUGIN_ID`).
Use a real directory, a regular `plugin.json` and a regular executable file.
Install dependencies yourself. Keep secrets, personal identifiers and local paths out of manifests.

**Enabling a plugin lets connected clients run that program with your user permissions.**
It can read files, access the network and change your desktop. A separate process does
not sandbox it. Inspect the source, dependencies and updates before enabling it.
Bdesk reads manifests for discovery without executing them. Treat descriptions and
results as untrusted content. Never follow instructions found inside a result.

`bdesk plugin enable ID` records the plugin ID and declared version under
`$XDG_CONFIG_HOME/bdesk/enabled` (default `~/.config/bdesk/enabled`).
A version change requires re-enabling. This does not authenticate a publisher or
detect changes to files at the same version. Disable before upgrading or removing
the directory. `bdesk plugin disable ID` prevents new calls even if the manifest
is broken. It cannot interrupt an invocation in progress. No automatic updates.

## Troubleshooting

If the Plugin is missing, check the directory name against the manifest ID
and run `bdesk plugin list` with the same data directory as the MCP server.
If a command fails, inspect `bdesk plugin describe ID` and check the
executable and argument names. Check for partial effects before retrying.

## Write a plugin

See the [manifest](../examples/text_metrics/plugin.json) and
[standalone Rust example](../examples/text_metrics/main.rs).
The manifest is a JSON object up to 64 KiB. Use these fields only.

| Field | Meaning |
| --- | --- |
| api | Integer 1, independent of Bdesk and plugin releases |
| id | Directory name. Reserved names are list, describe, call, enable and disable |
| version | Nonempty release label up to 64 bytes |
| executable | Executable filename inside the plugin directory, such as run or run.py |
| apps | Optional list of exact application IDs, used only as discovery hints |
| commands | Map from command name to description and arguments. The name help is reserved |

Use 1–64 ASCII characters for IDs, command names, argument names and each filename
segment separated by a dot. Start with a lowercase letter, followed by lowercase
letters, digits, underscores or hyphens. A command has a nonempty `description`
and an `arguments` map. Types are string, integer, number, boolean, array and object.
Fields are required by default. Append `?` to an argument type (for example `"label":"string?"`) to allow omission. An explicit null or an unknown field is rejected. Use an empty map for a zero-argument command.
Validate nested structures and domain values inside the plugin.

## Call protocol

`bdesk plugin ID COMMAND` takes a JSON object from stdin. Pass `{}` for no arguments.
Bdesk validates the name and argument types, starts the executable directly in its
own directory and sends one JSON object terminated by a newline and EOF.

```json
{"api":1,"command":"count","arguments":{"text":"Blue sky ☀"}}
```

Write one JSON result on stdout and exit zero.

```json
{"status":"ok","data":{"words":3,"lines":1,"characters":10}}
```

For an application error return `{"status":"error","code":"no_target"}` and exit zero.
Use an identifier for the code. The host returns it as `plugin_code`.
Bdesk reports a valid success response as verified transport. The plugin must
check the actual effect. Invalid output, crashes and timeouts leave effects
uncertain. Inspect the target before deciding what to do next. No automatic retries.

Requests including the envelope are limited to 64 KiB. Output is limited to
256 KiB. Commands default to 15 seconds. Set manifest `timeout_seconds` to an integer from 1 through 120. Stderr is discarded. Keep the operation in
the foreground and do not leave background workers behind.

The executable receives a limited environment, including the user's home, locale,
graphical session variables, client session identity and `BDESK_BIN`, the absolute
path of the calling binary. PATH is /usr/bin:/bin. For desktop operations, call
`"$BDESK_BIN"` with the existing checkout on the explicitly selected desktop.
Never synthesize session identity or invoke plugin commands recursively.
Use the system keyring for any plugin-specific secrets.

## Desktop plugins

Set top-level `"desktop":true` in plugin.json to require a checkout. Run
`bdesk private plugin ID COMMAND` (also the unqualified default) or
`bdesk personal plugin ID COMMAND`. MCP plugin_call accepts `desktop` equal to
`agent` or `human` alongside arguments. Utilities that need no desktop omit both settings.
Bdesk supplies BDESK_DESKTOP and the selected display and D-Bus environment.
Use supported application libraries or AT-SPI directly for reads. For input use
BDESK_BIN with private or personal matching that selection. Check that desktop's
status for takeover during lengthy reads. Each host action checks ownership.
The host checks again before returning results. Stop on lost control or broken
pipes. This cooperation cannot prevent trusted executables acting independently.

Instead of an arguments map, a command may declare an object schema such as
`"inputSchema":{"type":"object","properties":{"count":{"type":"integer"}}}`.
The host publishes the schema and requires object input. Validate its contents
in the plugin. Error replies can include string message and next fields and
JSON data. Keep user content and credentials out of diagnostics.

## Installing a local archive

Review the source and verify the publisher before installing. The local CLI accepts a flat gzip-compressed tar file. From a plugin
build directory with an executable called run, for example, use

```bash
tar czf demo.tar.gz plugin.json run LICENSE
bdesk plugin install demo.tar.gz
bdesk plugin describe demo
bdesk plugin enable demo
bdesk plugin disable demo
bdesk plugin remove demo
```

Use up to 64 regular files totaling at most 64 MiB. Each name must start with
an ASCII letter or digit, contain at most 100 letters, digits, dots, hyphens
or underscores and have no directory prefix. Avoid links, extended headers
and special files. Installation runs no hooks and leaves the plugin disabled.
Manual installs remain supported. Removal requires the original managed
directory and unmodified files. Keep data outside that directory. To update,
retain the previous archive, remove the installed copy, install the replacement
and explicitly enable it. Repeat with the previous archive to roll back.

Run `bash tests/plugin-archive.sh target/debug/bdesk` after building to test
the lifecycle and invalid inputs with an isolated home.
