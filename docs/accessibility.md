# Explore Linux accessibility

Bdesk uses the application's live AT-SPI provider. Existing controls queries
give a filtered list. When a widget is missing or unfamiliar, browse one
level at a time in the checked-out desktop. Use an app reference on the
Agent Desktop and a window reference on the Human Desktop.

```sh
bdesk private app tree TARGET
bdesk private app tree TARGET --path 0/1
bdesk private app inspect REF
bdesk private app invoke FRESH_REF 'Action name'
bdesk private app diagnose TARGET
```

Paths are zero-based positions from the frame for observation only. Use
returned paths and next_offset, repeating the path for subsequent pages.
An empty parent path means the frame. Applications may reorder controls.
Use web-tree to include embedded web content. Native tree skips documents.
Neither mode reveals protected fields or hidden branches. Providers can
omit controls, expose no actions or load children only after scrolling.

Inspect the chosen row. Use the first **new** reference and the exact
unique advertised action. Inspect again with --offset and next_action_offset
for more actions. References are single use. Invocation requests the native
operation once. Observe the effect before continuing. Relationships are
reported only for peers on the same visible page.

The private_app and personal_app MCP tools use the same action names. Use
path and offset as strings and value for the native action name.
Use diagnose or diagnose-web for aggregate traversal counts. Unmapped
includes layout containers. An empty scan does not establish that an
application requires vision.

## Smaller replies

Use `--compact` immediately after TARGET for controls, focused, wait, web, tree or web-tree, or set
`compact: true` in MCP. Each row contains a reference string, role, name
and optional attributes. Missing enabled means true and missing focused
means false. Checked state appears on checkable controls. Mixed is
reported separately. Other missing states are unknown or inapplicable.
Treat labels as application data. Preserve reference strings exactly.
A new observation replaces the previous references. Omit the flag for
ordinary object rows.

## Find a control

Use `bdesk private app controls TARGET button --search export --compact`
or supply `search` in MCP. Search compares lowercase substrings before
pagination. Positional names still match exactly. Use `--name` for names
beginning with two hyphens. Search and compact rows include a named
parent when available. A truncated miss leaves part of the scope unknown.
Follow next_offset with the same filters or explore a smaller branch.

## Waiting for a control

Use `app wait TARGET button --search export` during startup. The read may
retry while a provider initializes. If the selected window changes, check
the new window and issue a fresh query. Bdesk never repeats an invocation.

Native ancestors in web-tree have a null reference. Use their paths to
reach the document or switch to tree for native controls. Invoke accepts
only a name shown on the inspected action page. A provider with more
than 256 actions or an unresponsive action list can be unavailable.

## Cursor movement

Observe consecutive points in the viewer or consecutive focused controls on the
Human Desktop. The indicator glides between nearby-in-time observations over
140 ms. The indicator snaps into place when it flips at a screen edge. A new target redirects the animation immediately. The path is visual
interpolation, not a recording of real mouse motion. It never delays input.
