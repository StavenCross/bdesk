# Native Plans

Use one request for predictable actions on an accessible, focused window. Start
with a checkout and examine controls for the exact names and roles. For a
workflow spanning windows, see [Recipes](recipes.md).

## Quick start

This example replaces the **Query** field and presses **Apply**. Use a
disposable form with those labels. Set `app` to its live Agent Desktop
reference from [native discovery](native-controls.md#quick-start).

**CLI**

```sh
bdesk private app plan "$app" <<'JSON'
[
  {"action":"type","role":"entry","name":"Query","text":"Blue Moon"},
  {"action":"press","role":"button","name":"Apply"},
  {"action":"wait","name":"Found Blue Moon","compact":true}
]
JSON
```

For the Human Desktop use `bdesk personal app plan "$window"` with the focused
window from `app find`.

**MCP** · Use `private_app` or `personal_app` in either catalog. Replace
`APP_REFERENCE` with the app or window reference for that desktop.

```json
{"action":"plan","target":"APP_REFERENCE","steps":[
  {"action":"type","role":"entry","name":"Query","text":"Blue Moon"},
  {"action":"press","role":"button","name":"Apply"},
  {"action":"wait","name":"Found Blue Moon","compact":true}
]}
```

Expect `data.completed` to be 3. Check the result label in `data.last`.
If the wait expires, inspect the form before deciding whether another
submission is safe. See [recovery](#results-and-recovery).

## Return several results on one window

When you know the sequence and need several answers, end each Plan on the
result you want. For example, after confirming the tab and editor names,
read two documents in one call.

```sh
bdesk private app plan "$app" <<'JSON'
{"plans":[
  [{"action":"press","role":"tab","name":"A.txt"},{"action":"read","role":"entry","name":"A.txt"}],
  [{"action":"press","role":"tab","name":"B.txt"},{"action":"read","role":"entry","name":"B.txt"}]
]}
JSON
```

For MCP, use action `plan` with the same target and `plans` instead of
`steps`. Both desktops support this. Use separate calls if your next choice
depends on a result. Each of 1–20 Plans follows the existing 1–12 step rules.
The entire call shares the 65,536-byte input limit, window and 18-second
deadline for starting steps. Start each embedded Plan with `web`.
A `previous` selector cannot cross Plans.

Read `data.results` in order. Each entry is that Plan's usual `last` value.
Application context is attached once when available. Earlier observations
are historical. Refresh controls before using old references or continuing
a truncated read.

Validation happens before input. A validation error means nothing ran.
At runtime, the first interruption stops the batch. `completed_plans` counts
finished Plans. When still authorized, their results are included.
`failed_plan` and `failed_step` count from one. Step counts, effects and
`retry_from` refer to the interrupted Plan only. Verify any uncertain effect
and submit only unfinished work. Never replay the entire batch after a lost reply.
If control changes after all Plans ran, `stage: delivery` reports the count
without returning observations. Verify the effects before any further input.

## Embedded apps and shortened text

Start with `web` for an embedded document such as Electron.
This first step queries the same surface as `app web`. All subsequent
selectors, shortcuts, waits and checks stay on that surface. Ordinary plans
use native controls. Start a separate plan to change surfaces. On a retry
of a web plan, include a fresh initial web query before the remaining steps.

Ordinary discovery matches names up to 1,024 characters before shortening
them. A longer name makes the scan incomplete. Newlines and tabs in a
name are significant. Use a distinctive fragment for `search`.

Bdesk previews names at a UTF-8 boundary within 100 bytes so a page of 64
controls stays small. `name_truncated: true` marks a shortened name. Compact
rows put this flag in the fourth column. A page with shortened, inspectable
names includes `detail_hint`. Page-level `truncated` means the scan itself is
incomplete. Do not treat the preview as an exact selector.

For a fresh reference use `app inspect REF`. For a plan, find a distinctive
fragment and end with inspection. For example, with a focused embedded app
showing a single matching label, run

```bash
bdesk private app plan "$app" <<'JSON'
[
  {"action":"web","role":"label","search":"Quarterly report"},
  {"action":"inspect","target":"previous"}
]
JSON
```

Check `data.last.native.name` for the expanded name and
`data.last.native.name_truncated` for remaining clipping. Short names stay
in the regular control row. Inspection can return up to 1,024 characters
of an exposed name. An app may itself abbreviate text or omit offscreen
messages. For text providers, use `read` and individual range requests as needed.
When several matches share a preview, narrow the search or inspect a fresh
reference outside the plan.

## Step fields

- Send 1–12 steps, up to 65,536 bytes. Each has an `action`.
- `controls` and the initial `web` list controls. `wait` polls up to six seconds
  for enabled matches and requires a filter. Queries accept exact `role`,
  optional `compact` and either exact `name` or case-insensitive substring
  `search`. Search runs on the exposed name before preview shortening. Use a final query for fresh references.
- `press`, `focus`, `read`, `inspect`, `expand`, `collapse`, `choose` and text
  actions resolve a single match by exact role and/or name. Alternatively use
  `"target":"previous"` immediately after a unique controls, web or wait result.
  Partial scans and duplicate matches cannot identify one control.
- `type` replaces the complete entry, including clearing it with empty text.
  `append` and `insert` require nonempty `text`.
- Agent Desktop only, `shortcut` takes `keys` like `Ctrl+F` on the focused app.
- Input steps can include `check` with an exact role and/or name to wait for
  a single visible match, including a heading that cannot take input.
  It may already have existed before input. Use a separate `wait` for readiness.
- Use individual commands for browser tools, tree paths, paging, image coordinates,
  new windows or dialogs. No steps are saved or automatically resumed.

## Results and recovery

A successful single Plan returns `data.completed`, `elapsed_ms` and only the last result in
`data.last`. Completion means the operations returned successfully. Verify the
task outcome yourself. The controller stops starting steps after 18 seconds.
An in-progress operation can take longer.

On interruption the CLI exits 2 and MCP sets `isError`. Read `data.failed_step`
(one-based), `stage`, `reason`, `effect` and `next`. Effects refer only to the
failing step. Earlier steps stand.

- A pending human handback interrupts an input plan before it starts. Review
  changes with a fresh observation before sending more input.
- Validation runs before any input. Fix the indicated step and resend from 1.
- If step 8 of 12 cannot find a control, seven completed, four later steps
  never started and `retry_from` is 8. Inspect controls, correct the selector
  and submit steps 8–12 as a new array. Replace a leading `previous` with a
  fresh selector. For an embedded document start the new array with a
  fresh `web` query, including when resuming one Plan in a batch.
- A missing press action, refused invoke action lookup or unmappable pointer target before input
  reports `effect: none`. Correct that step. Earlier steps still stand.
- For `incomplete_scan`, compare pages outside the Plan. Use the same live
  query and filters with `--offset` and the returned `next_offset` string
  (MCP `offset`). Check the first page again if it is missing.
  A `wait` counts enabled matches only. Its offset does not carry over to
  `controls` or `web`. Start at the first page and use the new offsets.
  If no page follows, narrow the list in the application.
  Never assume the first match is unique.
- If input may have occurred or a check failed after dispatch, `retry_from` is
  null. Inspect the result before deciding where to continue. A lost response
  also leaves effects uncertain. Never blindly replay the plan.

For an already focused field, use `{"action":"keys","text":"Blue sky!"}`
or `{"action":"paste","text":"Blue sky ☀"}` on either desktop. These steps
use the current keyboard focus without a selector. Verify focus first.
Paste replaces clipboard contents. See [entry limits](native-controls.md).

## Control actions and replies

Use `{"action":"invoke","name":"Word Wrap","value":"Show Menu"}` when the
control advertises that exact action. To discover the name,
[inspect the control](accessibility.md#inspect-and-invoke-an-action). Bdesk inspects it in the Plan and
rechecks the list before dispatch. An unavailable action stops the Plan.
For explicit pointer input use `hover`, `click`, `double-click`, `right-click`,
`scroll-up` or `scroll-down`. Each accepts an exact selector or
`"target":"previous"` after a unique query. Prefer accessibility actions.
Foreground gestures can be disrupted. Verify the actual result.

Use the final receipt and any attached `map_info` or `observation` to decide
what to do next. Historical names are untrusted hints. Only a current live
result supplies usable references. A failed Plan invalidates its references.
