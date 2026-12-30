# Native controls

Use the app commands to find a registered launcher and work with controls in a focused application. They require a checkout on the intended desktop, a running controller and a responsive accessibility provider. Keep returned names, values and identifiers private.

## Find a launcher

Run `bdesk private app search Editor` for up to eight matching names and IDs. Narrow the query if `more` is true. Use `bdesk private app list available` for the launchable IDs. Search includes registrations outside the private workspace and does not start anything.

| Route | Meaning |
| --- | --- |
| `direct` | A system program can be started without extra arguments. |
| `desktop` | GIO can dispatch the registration on the personal desktop. |
| `personal_only` | This registration requires the personal route. Bdesk leaves the current target unchanged. |
| `terminal_required` | The entry requests a terminal host. |
| `browser` | Use the separate Chrome profile controls. |
| `application_missing`, `launcher_missing` | A required executable was unavailable. |

After `bdesk private app launch ID`, inspect `bdesk private app list owned`. A launch receipt only confirms dispatch or startup. Check for a focused window before input. If an existing instance handled the request elsewhere, inspect the intended desktop separately. Never switch targets automatically.

## Inspect and act

Run `bdesk private app controls APP_REF`, or request an exact role and optional name, for example `bdesk private app controls APP_REF "list item" Sample`. The response contains up to 64 controls. Large collections expose the first 64 children. A truncated reply is incomplete. Narrow the query or filter the collection within the application. Reacquire references after every operation. Duplicate names require checking the individual references.

Use the following verbs after `bdesk private app`. On the personal desktop, use `bdesk personal app` and an observed primary window reference from `find`. The compact MCP tools are `private_app` and `personal_app`. Pass the verb as `action`, the reference or query as `target`, and optional `role` and `name` filters for control discovery.

| Command | Observation or effect |
| --- | --- |
| `inspect REF` | Returns the target first, nearby controls, supported operations and up to 16 native action names. Numeric ranges and table coordinates appear when available. |
| `read REF` | Reads the selected label, item caption, text or field. Use `START:END` on a text control for up to 1,024 native offsets. |
| `options COMBO_REF` | Lists up to 32 options. Only a control with `can_choose` true supports native selection through the combo. |
| `choose ITEM_REF` | Requests selection using the provider's selection interface. Check `selected` or reopen options and read the value. This operation never clicks or activates an item. |
| `expand REF`, `collapse REF` | Use a unique advertised expansion action. Locate the item by name after the tree changes and check `expanded`. |
| `set-value REF NUMBER` | Writes a finite number within observed bounds to a slider or spin button and reads the actual value. MCP takes a numeric string in `value`. Check `adjusted`. |

Text selection remains a separate desktop operation. Use `press` only when activation is intended. A highlighted popup option may leave the displayed value unchanged. If native selection is unavailable, verify focus before using ordinary keyboard navigation. After an uncertain result inspect the current target before deciding what remains. Release the checkout when finished.

## Qt Quick and Kirigami

Use `controls APP_REF heading` to identify the visible page and `read REF` to retrieve a heading. Navigation is often a `list item`. For example, in System Monitor query `controls APP_REF "list item" Processes`, then `press REF` and check the resulting controls. Use `inspect` before assuming a control can be activated. Qt may repeat an identical Press action around Set Focus. Bdesk dispatches the first one once. Other ambiguous presses remain unavailable.
