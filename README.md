<p align="center"><img src="assets/banner.png" width="450" alt="Bdesk"></p>

# Bdesk

**Give your agent a Linux desktop of its own.** Keep working while it uses Chrome, opens apps and edits documents. Watch from a small preview, expand it to see the details, or click inside to take over.

[Install](#install) · [Agent install instructions](#agent-install-instructions) · [Usage](#usage) · [Screenshots](#screenshots) · [Privacy](#privacy) · [Contribute](CONTRIBUTING.md)

![Bdesk showing a trail guide in Chrome and the agent pointing inside KWrite](assets/demos/hero.png)

*An agent turns a hiking itinerary into a packing note. The browser and editor run on the private desktop while your keyboard stays on yours.*

## Features

- **Two desktops.** Start in a persistent 1920 × 1080 workspace. Explicitly switch to the primary KDE display to help with something already open.
- **Chrome in either workspace.** Keep profiles separate, find a particular tab and use native Playwright operations on it.
- **Work by reference.** Read accessible controls, enter text, use shortcuts or request a screenshot and point at a location. The calling agent interprets the image.
- **Take over and return.** Click into the viewer, use the app, then click away. The agent reads the current state before continuing. Choose Stop to keep a desktop paused.
- **One interface for scripts and agents.** Run the Rust CLI or connect a local MCP client. No Bdesk cloud account is required.

## Screenshots

| Follow progress | Step in |
| --- | --- |
| ![Compact preview](assets/demos/preview.png) | ![Green handback indicator while the user controls the desktop](assets/demos/takeover.png) |
| Activity brings up the preview. Open it from the tray at any time. | The first click takes control. The next click goes to the app. |

<details><summary>Control Center and browser setup status</summary>

![Control Center with desktop controls and local setup status](assets/demos/panel.png)

Open **⋯** to control each desktop independently. This disposable demo has no personal service or account keyring. In normal use, stored enrollments hide their setup rows.
</details>

## Install

Download the [v0.3.0 release](https://github.com/StavenCross/bdesk/releases/tag/v0.3.0) for **x86-64 Bazzite KDE**. It includes the app, Node.js, Xvfb, Openbox, Playwright and the Chrome extension. The installer works offline once you have both files. It runs as your user and leaves your browser profiles alone.

From a new directory in your desktop terminal, download and verify the archive before running the installer. Existing users should [prepare for an upgrade](docs/build.md#maintenance) first.

```bash
(
  set -euo pipefail
  base=https://github.com/StavenCross/bdesk/releases/download/v0.3.0
  name=bdesk-0.3.0-bazzite-x86_64
  curl -fLO "$base/$name.tar.gz"
  curl -fLO "$base/$name.tar.gz.sha256"
  sha256sum -c "$name.tar.gz.sha256"
  tar -xzf "$name.tar.gz"
  bash "$name/install.sh"
)
export PATH="$HOME/.local/bin:$PATH"
bdesk health
```

Check the digest against the release notes as well. A checksum detects damaged downloads. Get both files from the official release. For source builds, see [Building Bdesk](docs/build.md).

## Requirements

- A Fedora 45 based Bazzite KDE Wayland session with XWayland, a systemd user manager, KDE desktop portals, PipeWire and a working Secret Service.
- Private desktop host tools include xauth, D-Bus, xdg-dbus-proxy and AT-SPI. The installer needs Bash, coreutils, grep, jq, flock, diff, ldd and xargs. Install KWrite for the note example.
- Browser control uses native Google Chrome Stable, secret-tool and the supplied extension. You can use desktop controls without pairing Chrome.
- The workspace uses host applications, fonts, XKB data and system libraries including libXfont2, OpenSSL and GL. Other Linux distributions are untested.

## AGENT INSTALL INSTRUCTIONS

### 1. Check the environment

Run the following **as the desktop user**. Keep the same terminal through setup. Do not start a second copy of an existing installation.

```bash
type -a bdesk || true
systemctl --user is-active graphical-session.target
for path in /usr/bin/{xauth,dbus-daemon,xdg-dbus-proxy,kwrite,secret-tool,google-chrome-stable,kscreen-doctor,gio,gst-launch-1.0} /usr/libexec/{at-spi-bus-launcher,at-spi2-registryd}; do
  test -x "$path" || echo "Missing $path"
done
```

Resolve missing prerequisites for the requested features. Use a real graphical login. If Bdesk is absent, run the [installer](#install) or [build from source](docs/build.md). Verify `bdesk version` reports a packaged build. Run `bdesk health`. Offline services before first use are normal.

### 2. Start a private session

A client that already supplies a supported session ID should keep it. For a standalone Bash terminal assign a unique ID once per session.

```bash
export BDESK_SESSION_ID="$(cat /proc/sys/kernel/random/uuid)"
bdesk private checkout
bdesk view &
```

Wait for the private desktop. If busy, wait for the current operator. If stopped, ask the owner to press Play. For a tray icon start `bdesk tray` once, then use its right-click menu for optional login startup.

### 3. Load the supplied browser extension

Skip this step for desktop-only use. For private Chrome, run `bdesk private chrome` and expand the viewer. For personal Chrome, open the regular Default profile separately. Repeat the following in **each profile you intend to control**.

1. Prepare a stable copy once per installation. Run this on the host in Bash, outside the viewer.
   ```bash
   root="$HOME/.local/share/bdesk"
   if [[ ! -e "$root/extension" ]]; then
     cp -RT "$root/current/provider/extension" "$root/extension"
   fi
   realpath "$root/extension"
   ```
2. In the intended Chrome profile open `chrome://extensions`. Enable **Developer mode** and choose **Load unpacked**.
3. Press **Ctrl+L** in the folder picker. Enter the absolute directory printed above. The private file picker can show a different home folder. Select the folder containing manifest.json.
4. Confirm **Bdesk for Playwright** is enabled. Review its [permissions](SECURITY.md). Pin it from the extensions menu. This build uses its own extension, separate from the stock Playwright extension.
5. Sign into desired sites in private Chrome as needed. Browser sync does not guarantee that existing website sessions carry over.

### 4. Pair one profile at a time

Open the Bdesk extension from Chrome's toolbar. On its management page locate **Token**. Have the user run the enrollment command in an interactive local terminal and enter just the value at the hidden prompt. Omit the variable name, equals sign and quotes. Keep tokens out of chat, shell history, source files and logs. Close the token tab. Unlock the login keyring if prompted.

| Profile | Save pairing | Test connection |
| --- | --- | --- |
| Private | `bdesk private browser enroll` | `bdesk private browser check` |
| Personal | `bdesk browser enroll` | `bdesk browser check` |

Return control from the viewer before checking. Each check opens a disposable Example Domain tab. A stored entry alone does not verify the connection. If a check fails, verify the selected profile, enabled extension and unlocked wallet before replacing the entry. Chrome may display a debugging banner during automation.

### 5. Verify desktop control and release it

Run `bdesk private app list available` and the [note example](#usage) under the current checkout. Finish with `bdesk private release`. Applications remain open. To use the existing desktop, run `bdesk personal probe`, then `bdesk personal checkout`. With the user ready, request `bdesk personal screenshot desktop`. The first capture and first foreground action can require separate KDE dialogs. Have the user select the main screen and remember their choices if desired. Delete the temporary image when done. Run `bdesk personal release`.

### 6. Connect your agent

Use the **absolute path** printed by `command -v bdesk` in the client's stdio MCP configuration. A typical client entry looks like this.

```json
{
  "mcpServers": {
    "bdesk": {
      "command": "bdesk",
      "args": ["mcp", "--compact"]
    }
  }
}
```

Pass a unique BDESK_SESSION_ID from the launcher for each independent conversation if the client does not already supply session identity. Never hard-code one shared ID. Restart the client, list tools, and call `health`. Confirm the session is available. The optional [usage skill](packaging/skills/bdesk/SKILL.md) can be linked from the installed current/skills/bdesk directory into the client's local skills folder.

## Usage

Try asking a connected agent to read a public webpage and draft a summary in a new KWrite note on the private desktop. Expand the preview to edit the draft. Click back into chat when finished. Ordinary idle takeover can return after 45 seconds.

In an existing private checkout, create a disposable note from a Bash terminal.

```bash
note="$(mktemp -d)/Walk.txt"
ref=$(bdesk private new "$note" | jq -er '.data.ref')
printf '%s' 'Pack a camera and a trail map.' | bdesk private type "$ref"
bdesk private observe
```

This leaves the draft open. Save it in the viewer or use the fresh reference with `bdesk private save`. For a paired private Chrome task.

```bash
tab=$(printf %s https://example.com/ | bdesk private browser open | jq -er '.data.ref')
bdesk private browser observe "$tab"
bdesk private browser tools "$tab"
bdesk private browser close "$tab"
```

After human navigation, observe again and retain the new reference. Never repeat an uncertain action blindly. See `bdesk --help` and the [usage skill](packaging/skills/bdesk/SKILL.md) for more examples.

## Privacy

**A private desktop is a separate display, not a sandbox.** It shares your Linux user account and files. Only connect trusted agents. Personal foreground input follows focus. The clipboard can carry private text. A browser task may use your signed-in accounts. Desktop Stop and browser disconnection are separate. Read [Security](SECURITY.md) before pairing.

## Development

Start with [Contributing](CONTRIBUTING.md). The Rust application lives in src, the Chrome changes in extension, the locked Playwright dependency in provider and the staging tools in packaging and examples. File issues with a minimal disposable reproduction.

## License

[MIT](LICENSE) for original Bdesk code. Dependencies retain their own [licenses and notices](THIRD_PARTY_NOTICES.md).

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" width="148" alt="Made with Slint"></a>
