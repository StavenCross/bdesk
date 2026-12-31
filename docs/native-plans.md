# Native plans

Use one request for predictable actions on an accessible, focused window. Start
with a checkout and examine controls for the exact names and roles. For example,
on a form with a Query entry, an Apply button and a result label, run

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
window from `app find`. Both MCP catalogs accept the same steps in
`private_app` or `personal_app`, for example

```json
{"action":"plan","target":"APP_REFERENCE","steps":[
  {"action":"wait","role":"entry","name":"Query"},
  {"action":"type","target":"previous","text":"Blue Moon"},
  {"action":"press","name":"Apply","check":{"name":"Found Blue Moon"}}
]}
```

## Step fields

- Send 1–12 steps, up to 65,536 bytes. Each has an `action`.
- `controls` lists controls. `wait` polls up to six seconds for enabled matches.
  Both take exact `role` and/or `name` and optional `compact`. Only controls can
  omit both filters. Use a final query for fresh references.
- `press`, `focus`, `read`, `inspect`, `expand`, `collapse`, `choose` and text
  actions resolve a single match by exact role and/or name. Alternatively use
  `"target":"previous"` immediately after a unique controls or wait result.
  Partial scans and duplicate matches cannot identify one control.
- `type` replaces the complete entry, including clearing it with empty text.
  `append` and `insert` require nonempty `text`.
- Agent Desktop only, `shortcut` takes `keys` like `Ctrl+F` on the focused app.
- Input steps can include `check` with an exact role and/or name to wait for
  a single visible match, including a heading that cannot take input.
  It may already have existed before input. Use a separate `wait` for readiness.
- Use individual commands for browser tools, tree paths, paging, pointer input,
  new windows or dialogs. No steps are saved or automatically resumed.

## Results and recovery

Success returns `data.completed`, `elapsed_ms` and only the last result in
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
  fresh selector.
- If input may have occurred or a check failed after dispatch, `retry_from` is
  null. Inspect the result before deciding where to continue. A lost response
  also leaves effects uncertain. Never blindly replay the plan.
