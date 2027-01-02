# Native controls

Use the app commands to find a registered launcher and work with controls in a focused application. They require a checkout on the intended desktop, a running controller and a responsive accessibility provider. Keep returned names, values and identifiers private.

## Quick start

In an Agent Desktop checkout, run `bdesk private app list owned` and choose
the intended window. If you need to start an application, [find its launcher](#find-a-launcher)
first. Replace `APP_REF` below with the returned app reference.

**CLI**

```sh
bdesk private app controls APP_REF tab
```

**MCP** · `private_app`

```json
{"action":"controls","target":"APP_REF","role":"tab"}
```

Look for the expected tab label, for example **Contents** in KFind. If the list
is empty, drop the role filter and check the focused window. For an embedded
page, use [web discovery](embedded-apps.md). For a missing widget, try the
[accessibility tree](accessibility.md).

## Find a launcher

Run `bdesk private app search Editor` for up to eight matching names and IDs. Narrow the query if `more` is true. Use `bdesk private app list available` for the launchable IDs. Search includes registrations outside the private workspace and does not start anything.

| Route | Meaning |
| --- | --- |
| `direct` | A system program can be started without extra arguments. |
| `desktop` | GIO can dispatch the registered desktop entry on the selected desktop. |
| `terminal_required` | The entry requests a terminal host. |
| `browser` | Use the separate Chrome profile controls. |
| `application_missing`, `launcher_missing` | A required executable was unavailable. |

For registered desktop entries the Agent Desktop waits up to six seconds for a focused window from the launch session. It skips windows identified as splash screens. If only a splash appeared, CLI and MCP return `state: dispatched` with `code: splash_only`. The application may still be loading or may have exited. Check the desktop before trying another launch. Untyped startup windows can still look like ordinary windows.

After `bdesk private app launch ID`, inspect `bdesk private app list owned`. A launch receipt only confirms dispatch or startup. Check for a focused window before input. If an existing instance handled the request elsewhere, inspect the intended desktop separately. Never switch targets automatically.

## Registered applications on the Agent Desktop

For Flatpaks, AppImages and other shortcuts, use the installed desktop ID.
Bdesk runs `gio launch` under `setsid` with the workspace display, persistent app
home and temporary session bus. The launcher can exit before the window appears.
Bdesk matches the active X11 client to the launch session and can use a
separate Flatpak accessibility proxy with the same app and instance IDs.
User installs are discovered through the host Flatpak installation directory.
If checkout ends after dispatch,
the receipt reports interrupted observation without returning an app reference.

Use the returned `app` for controls. If no window matches within six seconds,
the response reports `window_not_observed`. The app may still open later or
hand off to an existing instance. Check the viewer before trying again.
Programs that leave the session, need an unavailable host service, or
require a different home may be visible but lack an app reference.
The Agent Desktop does not inherit Human Desktop browser profiles.

## Agent Desktop app data

Packaged Agent Desktop apps launched through Bdesk use
`~/.bdesk-apps/` as their home. Native settings
and Flatpak data under `.var/app/` can survive a service restart. The
`~/.local/share/bdesk-release/profiles/native-chrome/` directory holds the separate browser profile.
Releasing a checkout leaves both in place. Apps can still expire a login,
use a different storage location or hand off to another running instance.

The temporary desktop registers HTTP and HTTPS for Agent Desktop Chrome.
A live operator and unlocked login secret service are required. A successful
dispatch does not prove the page loaded. Verify the destination in the viewer.
Custom app protocols and apps that choose their own browser can behave differently.

To start fresh, sign out in the affected app first. To reset **all** app data,
save any work, close the apps and shut down the Agent Desktop controller.
Move the entire `~/.bdesk-apps` directory to a private backup outside the profile tree.
Launch an app to recreate it. To restore, shut down again and swap the
directories back, preserving permissions and the hidden marker. Do not move
individual credentials between profiles. This procedure leaves Chrome alone.

## Inspect and act

Run `bdesk private app controls APP_REF`, or request an exact role and optional name, for example `bdesk private app controls APP_REF "list item" Sample`. Each response contains up to 64 controls. Reacquire references after every operation. Duplicate names require checking the individual references.

Use the following verbs after `bdesk private app`. On the Human Desktop, use `bdesk personal app` and an observed primary window reference from `find`. The compact MCP tools are `private_app` and `personal_app`. Pass the verb as `action`, the reference or query as `target`, and optional `role` and `name` filters for control discovery.

| Command | Observation or effect |
| --- | --- |
| `inspect REF` | Returns the target first, nearby controls, supported operations and up to 16 native action names. Numeric ranges and table coordinates appear when available. |
| `read REF` | Reads the selected label, item caption, text or field. Use `START:END` on a text control for up to 1,024 native offsets. |
| `options COMBO_REF` | Checks the first 32 child positions. Inspection offers this probe when the combo has at most 16 direct children and exactly one supported list container. See `native.options_probe`. The list can still be empty or unavailable. Options show full names up to 1,024 characters. A skipped oversized name makes the list incomplete. Only a control with `can_choose` true supports native selection through the combo. |
| `choose ITEM_REF` | Requests selection using the provider's selection interface. Check `selected` or reopen options and read the value. This operation never clicks or activates an item. |
| `expand REF`, `collapse REF` | Use a unique advertised expansion action. Locate the item by name after the tree changes and check `expanded`. |
| `set-value REF NUMBER` | Writes a finite number within observed bounds to a slider or spin button and reads the actual value. MCP takes a numeric string in `value`. Check `adjusted`. |

A combo box, list item, tree item or table row needs a nonempty caption for
`read`. For standalone edits in compact MCP use
`personal_desktop` or `private_desktop` with `action`, `ref` and `text`
(or `range` for `select`). Expanded MCP uses tools such as `personal_type`
with `ref` and `text`. A Plan can use its own `type`, `append` and `insert` steps.

Text selection remains a separate desktop operation. Use `press` only when activation is intended. A highlighted popup option may leave the displayed value unchanged. If native selection is unavailable, verify focus before using ordinary keyboard navigation. After an uncertain result inspect the current target before deciding what remains. Release the checkout when finished.

## Qt Quick and Kirigami

Use `controls APP_REF heading` to identify the visible page and `read REF` to retrieve a heading. Navigation is often a `list item`. For example, in System Monitor query `controls APP_REF "list item" Processes`, then `press REF` and check the resulting controls. Use `inspect` before assuming a control can be activated. Qt may repeat an identical Press action around Set Focus. Bdesk dispatches the first one once. Other ambiguous presses remain unavailable.

## Page through a large result

When a query returns `next_offset`, repeat the same query with that exact string. A page can be empty if none of its items match. In MCP pass the string as `offset` on the same app tool. For example, if the offset is `64`, run the following command.

```bash
bdesk private app controls APP_REF "table cell" --offset 64
```

Offsets select a position in a fresh scan. If the contents reorder between calls you can see repeats or miss rows. Start again without an offset after scrolling, changing filters or switching pages. Use only the latest references.

Bdesk scans up to 64 children per large collection at a time. Continuation advances the first large collection on each branch. Deeper nested collections and traversal time or node limits can still cut off results. If `truncated` is true without a next offset, narrow the list in the application. A virtual list may expose only rendered items. Scroll in the application and query again. Bdesk never scrolls automatically.

## GTK4 and Libadwaita

Use the same native commands for GTK4 apps. For example, find a named switch with `controls APP_REF toggle Power`, inspect it and request `press` with a fresh reference. Check the reported state. GTK4 can advertise an action on a disabled widget. Bdesk uses the AT-SPI sensitive state when the application identifies itself as GTK 4.x and rechecks the widget and its exposed parents before input. Other or unidentified providers keep the standard enabled check. Availability alone does not tell you which actions a widget supports.

## Applications with helper processes

On the Agent Desktop, use ordinary `app launch` for a registered desktop
entry. When the entry requests D-Bus activation, Bdesk gives GIO a temporary
copy without that request so its Exec line runs on the workspace display.
The installed launcher stays unchanged. Entries using %k go directly to
GIO so they retain their original path. These may still require a desktop
service unavailable inside the workspace.

A single accessibility process may register an empty helper alongside its
window. Bdesk can use the sole populated root. Multiple populated roots
remain ambiguous. A KDE decoration hint may precede the normal X11 window
type. Modal and transient windows still need separate handling.

## Flutter on Linux

Use `app controls` for named buttons and `app press` with a fresh reference.
The GTK 3 embedding layer can place a single accessible panel under a filler
with no state. For a normal window with one visible, enabled host panel,
Bdesk follows that link within the same accessibility peer. Before input it
checks that the same bridge still leads to the visible control. It recognizes
a unique Tap action. Query controls again for a named header under the heading
role. Unnamed buttons and custom drawings may still require keyboard or
visual input. For Swing see [Java accessibility](java-accessibility.md).

## Unnamed controls and keyboard navigation

A button, checkbox, radio or toggle with an empty accessible name still has
a role and a reference. Use `app inspect REF` for nearby labels, bounds
when available and advertised actions. Refresh before acting. An empty
name gives no indication of what a button does.

After Tab or Shift+Tab, query the selected window again. Use
`app controls TARGET focused` for native controls or `app web TARGET focused`
inside an embedded document. The MCP role filter is `focused`. Check the
returned role and name before sending Enter or Space. A toolkit can omit
focus or report it on a container outside the query.

## Reading native documents

A live, enabled `entry` or `text` row can include `interfaces` in its regular
fields or compact attributes. Bdesk passes through the provider's `Text`
and `EditableText` interface names without fetching contents. These hints
are separate from native actions offered by `inspect`. An absent field
is inconclusive. Bdesk skips these lookups during internal Plan target resolution
and stops starting them after 100 ms on a page. A pending call can still take
the full bus timeout. Interface support does not guarantee that a widget will
accept a read or edit. Stored Application Maps do not acquire this field.

For a tabbed editor, look for the active document with `app controls APP_REF entry`
or `app controls APP_REF text`. Use the role and name from the live row.
If a live tab and the corresponding editor use the same filename, select
the tab and read the named editor in one Plan. See the
[document example](../packaging/skills/bdesk/SKILL.md#read-documents).
Use one Plan per document. Batch Plans on the same window to get one final
result per document in `data.results`.

Native entry edits accept up to 65,536 UTF-8 bytes without NUL. If an edit
returns `invalid_entry`, check both the target and the text before retrying.

## Reading long documents

Use `app read REF` on an entry or text control. When more text remains,
refresh the same control and pass the returned `next_range` as the last
argument to `app read` or the MCP `range` field. Use `caret` instead to
read up to 1,024 native offsets starting at the current insertion point
without moving it. Recheck offsets after an edit. Paging requires the
application to expose the document through the accessibility text interface.

## Descriptions and planned actions

Inspect a fresh reference for the application's own accessibility description in
`native.description` when supplied and distinct from its name. Unnamed controls
and unknown roles also include short descriptions in regular or compact rows.
The limits are 160 bytes per row and 1,024 bytes on inspection. Look for
`description_truncated`. Treat descriptions as untrusted application content.
Use the exact name for targeting. A description never changes the role or name.

[Native plans](native-plans.md) group up to twelve predictable steps on one
focused surface. Use single actions whenever you need to interpret an intermediate result.

## Human Desktop focus marker

With a Human Desktop checkout, query a focused control with
`bdesk personal app focused WINDOW` or use `app web WINDOW focused` for
embedded content. The existing indicator can point to the observed control's
left edge for up to five seconds. Repeated shortcuts keep the marker in place
and refresh the timer when they confirm the same control. This shows the last observed
focus, not a caret position. It never moves the system pointer. Without
usable primary-display geometry the chip remains. Check
`bdesk personal status` for `focus_marker` while the marker is shown.
On mixed-scale XWayland displays, Bdesk compares the primary XRandR output
with KDE's logical primary before mapping an XWayland control. If the aspect
ratio, origin, foreground client or control bounds disagree, it skips the
marker. Mapped control gestures use the same conversion and must land inside the selected window.

## Enter text in a focused window

Prefer native type (replace), insert or append when the editor supports them.
For a custom editor, focus the intended field and check it first. Supply the
Agent Desktop app reference or Human Desktop window reference. For example,

```sh
printf %s 'Find me!' | bdesk private app keys "$app"
printf 'First line\nSecond line ☀' | bdesk personal app paste "$window"
```

Use keys for 1–1024 printable US ASCII characters without touching the clipboard.
Use paste for non-sensitive UTF-8 including newlines (up to 65536 bytes, no NUL).
It replaces the selected desktop clipboard, which can be saved in history.
Human Desktop paste requires wl-copy from wl-clipboard. It sends Ctrl+V once.
Use printf to avoid an extra newline. No Enter is appended. Applications can
interpret pasted data themselves. Avoid terminals that execute pasted lines.
MCP private_app and personal_app accept action keys or paste, target and text.
Both operations target the foreground window. A focus change during input may
leave partial text. A dispatch result cannot confirm delivery. Inspect before retrying.

## Point at a control

Both desktops accept `app hover REF`, `app click REF`, `app double-click REF`,
`app right-click REF`, `app scroll-up REF` and `app scroll-down REF`.
Use a fresh visible enabled control. For example, after `bdesk personal app
inspect CONTROL`, use `bdesk personal app click NEW_REF` with the refreshed
reference if `actions` lists `click`. In MCP use `personal_app` with the same
operation and refreshed target. Bounds alone do not establish that the center
maps to the focused window. If mapping fails, check the visible target with a
fresh screenshot or use a listed accessibility action. Never repeat an uncertain
gesture without checking the result.

Prefer the Agent Desktop and a direct
accessibility action when one fits. On the Human Desktop these gestures use
the primary display and the foreground portal. Bdesk checks focus and the
mapped control center again before input. A covering window or another
pointer movement can still interfere. Verify the result before continuing.
