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
