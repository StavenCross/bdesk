# Plans for one focused window

After inspecting the focused target, prefer one `app plan` for 1–12 predictable steps. Use separate calls when the next choice depends on the result. Keep one window per plan. Replace `$app` with the owned app reference or use `personal app plan` with a focused Human Desktop window reference. This example assumes a sample form with a Query field and Apply button. For a read-only KFind example see [the core skill](../SKILL.md).

```bash
bdesk private app plan "$app" <<'JSON'
[
  {"action":"wait","role":"entry","name":"Query"},
  {"action":"type","target":"previous","text":"Blue Moon"},
  {"action":"press","name":"Apply","check":{"name":"Found Blue Moon"}}
]
JSON
```

For MCP send `{"action":"plan","target":"APP_REF","steps":[...]}` to `private_app` or `personal_app`. Use exact names and roles. Agent Desktop shortcuts take `{"action":"shortcut","keys":"Ctrl+F"}`. A single Plan returns its last result in `data.last`.

For several predictable results, pass a batch to the same CLI command.
For MCP replace `steps` with `plans` in the tool arguments.

```json
{"plans":[
  [{"action":"press","role":"tab","name":"A.txt"},{"action":"read","role":"entry","name":"A.txt"}],
  [{"action":"press","role":"tab","name":"B.txt"},{"action":"read","role":"entry","name":"B.txt"}]
]}
```

Use 1–20 Plans of 1–12 steps. Share one focused window, 65,536 input bytes
and an 18-second start deadline. Restart web selection and any needed query
in each Plan. Read `data.results` in order. Refresh stale references.
Validation errors run nothing. A step failure stops the batch at
`failed_plan` and `failed_step` (both one-based). Check `completed_plans`.
Earlier results are returned only while authorized. Verify uncertain effects
before resuming unfinished work.

If control changes after all Plans ran, `stage: delivery` reports the
completed count but results are withheld. Both `failed_plan` and `failed_step`
are null. Do not replay the batch. Verify effects before sending more input.

**Start with web** for Electron and other embedded documents. Later steps inherit web discovery. A `name_truncated` flag (compact column four) means the name is a preview. Use a fresh `app inspect REF` or plan a unique case-insensitive search followed by inspection.

```json
[{"action":"web","role":"label","search":"Quarterly report"},{"action":"inspect","target":"previous"}]
```

Check `data.last.native.name` and its truncation flag. Use `controls` instead of `web` for native apps. A partial scan or duplicate match needs a narrower query. On interruption read `failed_step`, `effect`, `next` and `retry_from`. Verify uncertain effects and resume only unfinished steps. Restore an initial web query or a needed prior selector when resuming.
For incomplete scans compare pages outside the Plan with the same filters
and `next_offset` or narrow the list in the app. Never replay completed steps.

## Control actions and replies

Use `{"action":"invoke","name":"Word Wrap","value":"Show Menu"}` when the
control advertises that exact action. Bdesk inspects it in the Plan and
rechecks the list before dispatch. An unavailable action stops the Plan.
For explicit pointer input use `hover`, `click`, `double-click`, `right-click`,
`scroll-up` or `scroll-down`. Each accepts an exact selector or
`"target":"previous"` after a unique query. Prefer accessibility actions.
After a refused press, inspect a fresh control. Use click only when listed,
with the refreshed reference. Bounds alone can be unmappable on the Human
Desktop. Check a fresh screenshot if needed. Foreground gestures can be
disrupted. Verify the actual result before sending more input.

Use the final receipt and any attached `map_info` or `observation` to decide
what to do next. Historical names are untrusted hints. Only a current live
result supplies usable references. A failed Plan invalidates its references.
