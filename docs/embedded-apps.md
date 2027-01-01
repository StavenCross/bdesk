# Browser and embedded app controls

Some Linux applications render their controls inside a web document. Ordinary
`app controls` skips those documents. Use `app web` to request their visible
accessibility controls on one selected surface. This requires neither a browser
extension nor a screenshot. It uses the same checkout and control references as
other native operations.

For predictable sequences, start an [app plan](native-plans.md#embedded-apps-and-shortened-text)
with a `web` query. The plan uses this document for each subsequent step.

## Existing window on the Human Desktop

Run each line separately, replacing the example ID, title and references.
`bdesk personal app find` includes `window_class` from KWin when available (null otherwise). Use it to distinguish applications with similar titles. A class is descriptive metadata, not proof of identity.
Use a window on the primary display. If minimized, restore it with
`bdesk personal app focus WINDOW_REF` first.

```sh
bdesk personal checkout
bdesk personal app find "Example"
bdesk personal app web WINDOW_REF button "Show details"
```

**MCP** · For the same query after checkout and window selection, call
`personal_app` with the observed window reference.

```json
{"action":"web","target":"WINDOW_REF","role":"button","name":"Show details"}
```

Check for one matching button. Use its fresh reference only if opening the
details is intended. Query again and read the resulting label, then release
your checkout even if you cannot find the button.

```sh
bdesk personal app press CONTROL_REF
bdesk personal app web WINDOW_REF label
bdesk personal app read LABEL_REF
bdesk personal release
```

## Results and troubleshooting

Reobserve after each action. A partial scan sets `truncated`, so an empty
filtered result may be inconclusive. Web scans visit at most 1024 nodes and
64 children per container, with a two-second traversal budget. Results show
up to 64 matches. Password fields and hidden branches are skipped. Other
visible text can be private. Keep the results out of logs.

For long web labels, discovery shows a preview of up to 100 UTF-8 bytes
and sets `name_truncated`. Use `app read REF` to retrieve the label (up to
1,024 characters). Query by role to locate these references. Exact name
filters do not match a shortened preview. Longer labels are omitted.

Some Chromium fields expose text without accepting direct replacement.
Read the field after an uncertain result. On the Agent Desktop, a focused
field can also receive a key via `bdesk private shortcut APP_REF c`.
Check focus first. Bdesk does not retry ambiguous input automatically.

A Flatpak may expose its controls through a separate accessibility proxy.
Bdesk checks the installed instance and proxy scope, then rechecks the
selected window and title. Unmatched or ambiguous targets remain unavailable.
On the Agent Desktop, web queries require a single top-level client for the application. Close extra windows or use an ordinary native control if the target is ambiguous.
A unique visible web frame can expose semantic controls without keyboard
focus. This does not make that frame the target of global keystrokes.
For Human Desktop shortcuts when the active flag is missing, XWayland can independently establish keyboard focus. Bdesk checks the keyboard-focused window’s XRes process and full title against the selected KDE window. Without either proof of focus, keyboard input stays unavailable.

## New Electron process

Use `bdesk private app launch-electron ID`, then `bdesk private app web APP_REF`.
On the Human Desktop, use `bdesk personal app launch-electron ID` and find
the window after launch. Both accept direct executables and exported
Flatpaks with one installed ref. The Flatpak
route uses the default app entry point without desktop-file arguments.
Use the ordinary launcher for other applications.

The new process receives the Linux accessibility bridge setting and the
renderer accessibility flag. Running applications may reuse their old
process. Save work and quit the application normally before relaunching if
needed. Bdesk does not close existing apps or change global settings. Some
versions expose only part of the document or no accessible controls.

Both MCP catalogs accept the same actions on `private_app` and `personal_app`.
Pass `action` and `target`. For `web`, optionally add `role` and `name`.
Use [browser tools](browser-tools.md) for paired Chrome.

## Firefox and Zen

Use the ordinary launcher or select an existing window. Start with
`app web WINDOW_REF` for the visible page, then use `app controls WINDOW_REF`
for browser buttons and tabs. If the accessibility provider is absent, a
web query briefly registers and removes a focus listener on the session
accessibility bus. This can wake other accessibility providers in the same
session. Bdesk leaves desktop preferences unchanged.

Use the returned references for `app press` and text operations. Query again
to observe the effect. A first-run dialog may be the only visible document.
A custom widget or canvas may expose no usable controls. This path uses
Linux accessibility and offers no Playwright connection or background tab
selection for Firefox or Zen.

## Nested editor text

An explicit whole-field `app read` on a web entry can return
`source: nested`. Some editors expose a single object replacement character
at the top level and the actual draft in one visible paragraph or section.
Bdesk reads that block when it contains only visible static text and fits
within 1,024 characters. A remaining object placeholder is **not proof of an
empty field**. Rich and multi-block content may require manual inspection.
Nested results omit offsets and caret data. Explicit ranges still use the
original provider's offsets. Discovery does not expand drafts.
