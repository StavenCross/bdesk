# Recipes for repeat work

For repeated workflows first try bdesk recipe list [SEARCH] and bdesk recipe
describe ID. Check effects, arguments and missing dependencies. Use the selected
desktop checkout, then pipe a JSON object to bdesk private recipe run ID or
bdesk personal recipe run ID. For desktop-free tasks use bdesk recipe run ID.
MCP recipe supports list (search), describe (id), run (id, arguments, optional
desktop agent or human). Inspect partial effects before retrying.

To save a proven workflow, copy the installed examples/hello-world folder into
${XDG_DATA_HOME:-$HOME/.local/share}/bdesk/recipes/NEW-ID. Set matching id,
description, effects, inputs and dependencies in recipe.json. Edit executable run.
Use BDESK_BIN and the selected desktop. Test on disposable data. Describe before
enabling trusted code with bdesk recipe enable ID.

## Example — run an installed workflow

The bundled Hello World example opens example.com in paired Agent Chrome
and leaves an unsaved Hello world note in KWrite. For first-time setup,
review both files, then copy to a new directory. Never overwrite a local copy.

```bash
src="$HOME/.local/share/bdesk/current/examples/hello-world"
dest="${XDG_DATA_HOME:-$HOME/.local/share}/bdesk/recipes/hello-world"
cat "$src/recipe.json" "$src/run"
mkdir -p "$(dirname "$dest")"
mkdir "$dest" && cp "$src/recipe.json" "$src/run" "$dest/"
bdesk recipe describe hello-world
```

Only after reviewing and trusting the code, enable it. From an Agent Desktop
checkout run the example and verify the page and note in the response.

```bash
bdesk recipe enable hello-world
printf %s '{}' | bdesk private recipe run hello-world
```

## Example — create a small Recipe

For a desktop-free example create a new folder named `word-count` under
the same recipes directory. Save this as `recipe.json`.

```json
{"api":1,"id":"word-count","version":"1","desktop":false,
 "description":"Count whitespace-separated words locally.",
 "effects":"Reads input only.","arguments":{"text":"string"}}
```

Save this as `run` and use `chmod +x run`. Use jq to handle input as data.

```bash
#!/usr/bin/bash
set -euo pipefail
jq -c '{status:"ok",data:{words:([.arguments.text | scan("\\S+")] | length)}}'
```

```bash
bdesk recipe describe word-count
bdesk recipe enable word-count
printf %s '{"text":"Blue sky"}' | bdesk recipe run word-count
```

Expect two words. A Recipe runs with your user permissions. Test changes
on disposable data. Bump the version for renewed approval. Edits with
the same version take effect immediately.

## Workflow example — route pending tickets

Use a local loop only when each category has one approved destination.
For example, billing goes to Finance and login to Accounts. Test a tiny batch
first. Keep decisions that need judgment with the agent.

1. Inspect the focused queue and capture a starting count. Set a batch limit.
2. Open one pending ticket. In the same Plan wait for a label identifying
   that ticket, then read its category. Never route from the previous screen.
3. On an exact match press Assign team and the destination, then inspect
   the queue. Stop if the ticket remains or the pending count didn't drop by one.
4. Continue until empty or at the limit. Return confirmed count and exceptions.
   On an unknown label or interrupted action, inspect live state before resuming.
   Never replay the whole queue.

Use `"$BDESK_BIN" private app plan "$app"` for Agent Desktop inside the script.
Require `BDESK_DESKTOP=agent` for that route. Inherit checkout and never release
it, launch a nested Recipe or switch desktops on failure. Read request fields
from `.arguments`. Return one JSON object. Use `status:"error"`, `code`, `data`
and `next` for partial work. Default timeout is 60 seconds, maximum 120.
