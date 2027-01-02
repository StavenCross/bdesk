<p align="center"><img src="assets/banner.png" width="450" alt="Bdesk"></p>

# Bdesk

[![Latest release](https://img.shields.io/github/v/release/StavenCross/bdesk?color=6254ef)](https://github.com/StavenCross/bdesk/releases/latest)
[![License](https://img.shields.io/github/license/StavenCross/bdesk?color=6254ef)](LICENSE)
[![Release asset downloads](https://img.shields.io/github/downloads/StavenCross/bdesk/total?label=release%20asset%20downloads&color=6254ef)](https://github.com/StavenCross/bdesk/releases)
[![Listed on mcpservers.org](https://mcpservers.org/badge.svg)](https://mcpservers.org/servers/stavencross/bdesk)

**Give your AI agent its own Linux desktop. Keep yours.**

You ask your agent to look up a hiking route and put together a packing list. You go back to writing an email. Three words in, Chrome jumps to the front and now you’re typing into a search box.

That’s the part of computer use that still feels half-baked on Linux. The promise is familiar if you’ve seen agents work in the background on Mac or Windows. You should be able to hand off a task **without handing over your computer**.

Bdesk gives your agent a second desktop on the same Linux machine. It can browse, type and switch between apps over there while you keep working over here.

[Website](https://bdesk.pages.dev/) · [Get Bdesk](#install) · [Documentation](docs/README.md) · [See it in action](#screenshots) · [Agent install instructions](#agent-install-instructions) · [Contribute](CONTRIBUTING.md)

![The Agent Desktop with a hiking guide open in Chrome and a packing list taking shape in KWrite](assets/demos/hero.png)

*The agent has the trail guide and a text editor open. You still have the keyboard.*

## Two desktops, one computer

**Agent Desktop** is where your agent works by default. It has its own windows and cursor, and its apps stay open between tasks. Ask it to save the packing list in your Documents folder and you can open it from your own desktop. No file transfer required.

**The Agent Desktop runs its own instance of Chrome.** Give your agent a profile of its own, or sign in with your Google account just as you would on a second computer. You can sync your bookmarks and saved passwords. Some sites will still ask you to sign in again.

**Human Desktop** is the one you’re using right now. Already found the route? Ask your agent to work with the tab you have open in Chrome. It can also help in an app on your main screen. When it uses the mouse or keyboard here, you’ll be sharing them.

Bdesk goes deeper than pointing at pixels. Your agent can ask an app which buttons and text fields are on screen, read a page through Playwright or request a screenshot when it needs to see the layout.

For apps built with web technology, agents can also [look inside an embedded document](docs/embedded-apps.md) for buttons and text.

## Screenshots

### Watch from the corner of your screen, or jump in

| Follow progress | Step in |
| --- | --- |
| ![Compact preview](assets/demos/preview.png) | ![Green handback indicator while the user controls the desktop](assets/demos/takeover.png) |
| Activity brings up the preview. Open it from the tray at any time. | The first click takes control. The next click goes to the app. |

Want to add something to the list yourself? Expand the preview, click in and make your edit. Click back into your own work to hand control back. After 45 seconds of inactivity, control can also return automatically.

<details><summary>See the Control Center</summary>

![Control Center with desktop controls and local setup status](assets/demos/panel.png)

Open **⋯** to stop or resume either desktop. Chrome setup appears here when a profile needs attention.

Only the Stop button in the viewer or tray puts the Human Desktop in **Stopped**. After a screen lock or display change, the agent may need to check out the desktop again. You can leave Play alone.

</details>

## Compatibility

| Environment | What to expect |
| --- | --- |
| Bazzite KDE on x86-64, Wayland with XWayland | Tested platform for both desktops. See the [requirements](#requirements). |
| [Fedora 45 KDE](#fedora-45-kde) on x86-64, Wayland with XWayland | Both desktops, viewer handoff and Chrome pairing in both profiles tested in a single-display Plasma VM. |
| Native Google Chrome Stable with the Bdesk extension | Tested browser integration. Desktop control also works without Chrome pairing. |
| Other Linux distributions and desktop environments | Untested. If you experiment, include your distribution, desktop and app versions in [your report](https://github.com/StavenCross/bdesk/issues/new/choose). |

See [version support and upgrades](SUPPORT.md) before choosing a build.

## Install

**Local learning** — Agents can save a working route as an [Agent Guide](docs/agent-guides.md) and look up previously seen controls in [Application Maps](docs/application-maps.md). Map learning is on by default. Labels can include private names. Run `bdesk map disable` to stop learning and `bdesk map clear-all` to remove saved maps.

**Browser access** — Agents can [upload files, handle dialogs and use Playwright](docs/browser-tools.md) from the same browser task. Before installing or upgrading, review which clients you trust. **Browser CLI and MCP access includes local code execution** through `browser_run_code_unsafe`, enabled by default.

On **Bazzite KDE (x86-64)**, follow the steps below. On **Fedora 45 KDE (x86-64)**, [check the Fedora dependencies](#fedora-45-kde) first. Bring your own AI agent with terminal or MCP support.

**Want your agent to set it up?** Give it [these instructions](#agent-install-instructions) and tell it which desktop you want to use. You’ll handle any Chrome pairing secrets and KDE permission prompts yourself.

**Doing it yourself?** [Download v0.16.0](https://github.com/StavenCross/bdesk/releases/tag/v0.16.0) and follow the [terminal steps](#install-the-package). The installer runs under your account and includes the desktop software, Playwright and the Chrome extension. Chrome is optional.

Once connected, try asking for a packing list.

> On the Agent Desktop, read the trail guide I linked and make a packing list in a new note. Leave it open so I can add a few things.

## Teach Bdesk a routine

Ever walked an agent through the same task twice? Save the working steps as a
[local recipe](docs/recipes.md). Another agent can find and run it tomorrow,
even in a fresh conversation. Your recipes stay on your computer.
[Application Maps](docs/application-maps.md) learn native controls locally **by default**, including after upgrades. Run `bdesk map disable` to opt out and `bdesk map clear-all` to remove existing maps. Saved labels can include names, channels and recent filenames. Programs running as your OS user can read them. Your agent may share retrieved hints with its model provider.

For tasks that need judgment, agents can share [Agent Guides](docs/agent-guides.md) and look them up by goal.

Try the included **Hello world** recipe. It opens example.com in Chrome, checks
the page and writes a greeting in KWrite on the Agent Desktop. Both windows
stay open so you can see what happened.

## Extend Bdesk

Want to give your agent a new command? [Build a plugin](docs/plugins.md) in any language. Plugins are optional. Review each one before enabling it because it runs with your user permissions.

See [Discord for Bdesk](https://github.com/StavenCross/bdesk-discord) for a Rust example that finds conversations and reads visible messages through desktop accessibility. Its guide includes simulated screenshots, installation steps and Discord’s account restrictions.

## Contributing

We welcome contributions! If you’ve tested Bdesk on another Linux distribution, found a bug or spotted a confusing step in the docs, we’d love to hear from you.

Small fixes can go straight to a pull request. For new features, please open an issue first so we can discuss the idea. The [contributing guide](CONTRIBUTING.md) explains how to set up Bdesk, run the tests and submit your changes.

Browse [good first issues](https://github.com/StavenCross/bdesk/labels/good%20first%20issue), join the [welcome discussion](https://github.com/StavenCross/bdesk/discussions/1) or share your priorities on the [roadmap](https://github.com/StavenCross/bdesk/discussions/7). Please follow our [code of conduct](CODE_OF_CONDUCT.md).

## Privacy

**Your work is between you and your agent. You can leave us out of it.** The standard production edition runs locally, with no Bdesk account and no telemetry. We don’t receive or store your screenshots, keystrokes, files or browsing activity. Your agent provider and the services you use have their own data practices.
The separate [development edition](docs/diagnostics.md) records local performance and error data after explicit installation. Bdesk never sends these records anywhere.

The Agent Desktop separates windows and keyboard focus. **It shares your Linux account and files.** Only connect agents you trust. Clipboard text can move between desktops, and a paired browser can use signed-in accounts. Stopping desktop input doesn’t disconnect browser control. Read [Security](SECURITY.md) before pairing.

## License

[MIT](LICENSE) for original Bdesk code. Dependencies retain their own [licenses and notices](THIRD_PARTY_NOTICES.md).

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" width="148" alt="Made with Slint"></a>

---

## AGENT INSTALL INSTRUCTIONS

Set up Bdesk as the logged-in desktop user. Default to the **Agent Desktop** (`private` in commands). Use the **Human Desktop** (`personal`) when requested. Browser commands for the Human Desktop omit the prefix.

Review [browser tool access](docs/browser-tools.md) before connecting any client. Browser clients can run host code with your user permissions. Save work in all Agent Desktop windows and tabs and coordinate with other agents before a controller restart. An idle checkout may still have an unsaved form.

### Requirements

- A Bazzite KDE or Fedora 45 KDE Wayland session with XWayland, a systemd user manager, KDE desktop portals, PipeWire and a working Secret Service.
- Agent Desktop host tools include xauth, dbus-daemon and AT-SPI. The installer needs Bash, coreutils, grep, jq, flock, diff, ldd and xargs. Install KWrite for the note example.
- Agent Desktop Chrome also needs xdg-dbus-proxy. Browser control uses native Google Chrome Stable, secret-tool and the supplied extension. You can use desktop controls without pairing Chrome.
- The workspace uses host applications, fonts, XKB data and system libraries including libXfont2, OpenSSL and GL.

### Fedora 45 KDE

Use the same `bazzite-x86_64` archive as Bazzite. We tested v0.16.0 on Fedora 45 Cloud Edition with Plasma 6.8.4 installed, including an upgrade from v0.15.0. Your KDE installation may already include some dependencies.

Run these commands in a terminal in your Plasma session. Only the package manager needs root privileges.

```bash
sudo dnf install dbus-daemon
# For Human Desktop screenshots
sudo dnf install gstreamer1 pipewire-gstreamer
# For Chrome pairing and the Agent Desktop Chrome proxy
sudo dnf install libsecret xdg-dbus-proxy
# For the note example
sudo dnf install kwrite
```

Continue with the [environment check](#1-check-the-environment) and [package installation](#install-the-package). Verify [Agent Desktop checkout](#2-start-an-agent-desktop-session) even if `bdesk health` succeeds. A working desktop bus alone can still leave the private workspace without `/usr/bin/dbus-daemon`. If checkout reports `private_dbus_unavailable`, check that executable first. After installing the missing package, retry checkout.

For the Human Desktop, run `bdesk personal probe` after installation. If it reports `primary_display_unavailable`, check `kscreen-doctor -o`. Bdesk needs exactly one enabled output with priority 1. On our single-display VM the only output had priority 0. After confirming the output name, we ran `kscreen-doctor output.Virtual-1.priority.1`. Substitute your intended primary output. In KDE’s screen sharing dialog, select the monitor tile. Verify the capture plugin with `gst-inspect-1.0 pipewiresrc`.

If Bdesk finds a window but reports `accessibility_unavailable`, check `busctl --user get-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled`. If it returns `b false` and you want desktop accessibility enabled, run `busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true` and inspect the window again.

### 1. Check the environment

Run the following **as the desktop user**. Keep the same terminal through setup. Do not start a second copy of an existing installation.

```bash
type -a bdesk || true
systemctl --user is-active graphical-session.target
for path in /usr/bin/{xauth,dbus-daemon,xdg-dbus-proxy,kwrite,secret-tool,google-chrome-stable,kscreen-doctor,gio,setsid,gst-launch-1.0} /usr/libexec/{at-spi-bus-launcher,at-spi2-registryd}; do
  test -x "$path" || echo "Missing $path"
done
```

Resolve missing prerequisites for the requested features. Use a real graphical login. If Bdesk is absent, run the [installer](#install-the-package) or [build from source](docs/build.md). Verify `bdesk version` reports a packaged build. Run `bdesk health`. Offline services before first use are normal.

### Install the package

From a new directory in the desktop user’s terminal, download and verify the archive before running the installer. For an existing installation, [prepare for an upgrade](docs/build.md#maintenance) first.

```bash
(
  set -euo pipefail
  base=https://github.com/StavenCross/bdesk/releases/download/v0.16.0
  name=bdesk-0.16.0-bazzite-x86_64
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

### 2. Start an Agent Desktop session

A client that already supplies a supported session ID should keep it. For a standalone Bash terminal assign a unique ID once per session.

```bash
export BDESK_SESSION_ID="$(cat /proc/sys/kernel/random/uuid)"
bdesk private checkout
bdesk view &
```

Wait for the Agent Desktop. If busy, wait for the current operator. If stopped, ask the owner to press Play. For a tray icon start `bdesk tray` once, then use its right-click menu for optional login startup.

#### Before signing into an Agent Desktop app

Agent Desktop apps have a persistent home. Ordinary HTTP and HTTPS links open in Agent Desktop Chrome by default. Check the destination in the viewer before signing in. See [app data and reset instructions](docs/native-controls.md#agent-desktop-app-data).

1. If the app signs in through a browser, install native Google Chrome Stable and `xdg-dbus-proxy`. With the checkout active, run `bdesk private chrome`. Confirm Chrome appears inside the viewer. Opening links alone does not require extension pairing.
2. If Bdesk reports `login_secret_service_required`, ask the user to unlock their existing login keyring on the Human Desktop. Retry the Chrome check. **Do not create a second wallet.** If another program or a wallet setup wizard appears, cancel the wizard, check which app opened and confirm the installed and running versions with `bdesk health`. Leave the Human Desktop default browser alone.
3. Open a harmless web link from the intended app and verify it appears inside Agent Desktop Chrome. If it fails, check the viewer before retrying. An app with its own browser preference can override the desktop default.
4. Let the user sign in through the viewer. Confirm the native app itself shows the expected account. Chrome sync, extension pairing and app sign-in are separate. Never copy a sign-in link, code or token into chat, shell history or logs.
5. Quit the app normally, reopen it on the Agent Desktop and check whether it retained the account. App data is shared across checkouts. Bdesk does not import an earlier temporary home or the user's Human Desktop profile. See [profile storage and reset](docs/native-controls.md#agent-desktop-app-data).

### 3. Load the supplied browser extension

Skip this step for desktop-only use. For Chrome on the Agent Desktop, run `bdesk private chrome` and expand the viewer. For Chrome on the Human Desktop, open the regular Default profile separately. Repeat the following in **each profile you intend to control**.

1. Prepare a stable copy once per installation. Run this on the host in Bash, outside the viewer.
   ```bash
   root="$HOME/.local/share/bdesk"
   if [[ ! -e "$root/extension" ]]; then
     cp -RT "$root/current/provider/extension" "$root/extension"
   fi
   realpath "$root/extension"
   ```
2. In the intended Chrome profile open `chrome://extensions`. Enable **Developer mode** and choose **Load unpacked**.
3. Press **Ctrl+L** in the folder picker. Enter the absolute directory printed above. The Agent Desktop file picker can show a different home folder. Select the folder containing manifest.json.
4. Confirm **Bdesk for Playwright** is enabled. Review its [permissions](SECURITY.md). Pin it from the extensions menu. This build uses its own extension, separate from the stock Playwright extension.
5. Sign into desired sites in Chrome on the Agent Desktop as needed. Browser sync does not guarantee that existing website sessions carry over.

### 4. Pair one profile at a time

Open the Bdesk extension from Chrome's toolbar. On its management page locate **Token**. Have the user run the enrollment command in an interactive local terminal and enter just the value at the hidden prompt. Omit the variable name, equals sign and quotes. Keep tokens out of chat, shell history, source files and logs. Close the token tab. Unlock the login keyring if prompted.

| Profile | Save pairing | Test connection |
| --- | --- | --- |
| Agent Desktop | `bdesk private browser enroll` | `bdesk private browser check` |
| Human Desktop | `bdesk browser enroll` | `bdesk browser check` |

Return control from the viewer before checking. Each check opens a disposable Example Domain tab. A stored entry alone does not verify the connection. If a check fails, verify the selected profile, enabled extension and unlocked wallet before replacing the entry. Chrome may display a debugging banner during automation.

### 5. Verify desktop control and release it

For predictable actions on one focused window, use [native plans](docs/native-plans.md). Send up to 12 steps in one CLI or MCP call. If a step fails, inspect the reported effect before retrying.

Run `bdesk private app list available` and the [note example](#usage) under the current checkout. Finish with `bdesk private release`. Applications remain open. To use the Human Desktop, run `bdesk personal probe`, then `bdesk personal checkout`. With the user ready, request `bdesk personal screenshot desktop`. The first capture and first foreground action can require separate KDE dialogs. Have the user select the main screen and remember their choices if desired. Delete the temporary image when done. Run `bdesk personal release`.

### 6. Connect the MCP client

Use the **absolute path** printed by `command -v bdesk` in the client's stdio MCP configuration. Replace `/absolute/path/to/bdesk` in this example with that path.

```json
{
  "mcpServers": {
    "bdesk": {
      "command": "/absolute/path/to/bdesk",
      "args": ["mcp", "--compact"]
    }
  }
}
```

Pass a unique BDESK_SESSION_ID from the launcher for each independent conversation if the client does not already supply session identity. Never hard-code one shared ID. Restart the client, list tools, and call `health`. Confirm the session is available. To install the optional [usage skill](packaging/skills/bdesk/SKILL.md), link the entire `~/.local/share/bdesk/current/skills/bdesk` directory into your client's skills folder. Keep any bundled `references/` directory beside `SKILL.md`.

When a reply includes `data.skill`, resolve that path relative to the installed skill directory. CLI help, MCP tool descriptions and errors can point to the same files. If your package includes only `SKILL.md`, use that file and the [documentation index](docs/README.md).

### Usage

For shorter replies, try `bdesk private app controls APP_REF --compact`. The [accessibility guide](docs/accessibility.md) covers searching, browsing unfamiliar widgets and invoking native actions.

In an existing Agent Desktop checkout, create a disposable note from a Bash terminal.

```bash
note="$(mktemp -d)/Walk.txt"
ref=$(bdesk private new "$note" | jq -er '.data.ref')
printf '%s' 'Pack a camera and a trail map.' | bdesk private type "$ref"
bdesk private observe
```

This leaves the draft open. Save it in the viewer or use the fresh reference with `bdesk private save`. To check paired Chrome on the Agent Desktop, run this example.

```bash
tab=$(printf %s https://example.com/ | bdesk private browser open | jq -er '.data.ref')
bdesk private browser observe "$tab"
bdesk private browser tools "$tab"
bdesk private browser close "$tab"
```

After human navigation, observe again and retain the new reference. Never repeat an uncertain action blindly. See `bdesk --help` and the [usage skill](packaging/skills/bdesk/SKILL.md) for more examples.
