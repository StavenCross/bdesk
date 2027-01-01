# Bdesk documentation

Choose a task below. These guides describe the code in this checkout. For an
installed package, run `bdesk version` and use the source at its [release tag](https://github.com/StavenCross/bdesk/releases).
See [terminology](terminology.md) for desktop names, references and task types.

## Get started

- [Choose the Agent Desktop or Human Desktop](../README.md#two-desktops-one-computer)
- [Install Bdesk](../README.md#install) or [follow the agent setup steps](../README.md#agent-install-instructions)
- [Connect an MCP client](../README.md#6-connect-the-mcp-client) or [try a CLI task](../README.md#usage)
- [Give an agent the Bdesk skill](../packaging/skills/bdesk/SKILL.md)

Start with `bdesk health` and `bdesk --help`. MCP clients can call `health`
with `{}` and list tools. For desktop work, check out the intended desktop,
confirm the target and release it when finished. Respect Stop and human takeover.
Never repeat input when the first attempt may have taken effect.

## Use the examples

CLI examples use `bdesk`. For MCP, call the named tool with the JSON object
shown. Use `bdesk mcp --compact` for the compact catalog or `bdesk mcp` for
the standard catalog. Choose one interface per example. Both can change the
same desktop. Replace uppercase placeholders with current values.

| Desktop task | CLI | Compact MCP tool and arguments |
| --- | --- | --- |
| Check availability | `bdesk health` | `health` · `{}` |
| Claim the Agent Desktop | `bdesk private checkout` | `private_desktop` · `{"action":"checkout"}` |
| Find running apps | `bdesk private app list owned` | `private_app` · `{"action":"list","target":"owned"}` |
| Release your checkout | `bdesk private release` | `private_desktop` · `{"action":"release"}` |

If checkout is busy, wait or work on another task. Release only a checkout
you hold. To see an example of how to inspect results, try [native controls](native-controls.md#quick-start).

## Control an application

| Task | Where to start |
| --- | --- |
| Launch an app, read a field or enter text | [Native controls](native-controls.md) |
| Find a missing control or inspect its available actions | [Accessibility](accessibility.md) |
| Work inside Electron, Firefox or Zen | [Embedded documents](embedded-apps.md) |
| Automate paired Chrome, attach files or handle dialogs | [Browser tools](browser-tools.md) |
| Diagnose a Java Swing window with no controls | [Java accessibility](java-accessibility.md) |

## Plan and reuse work

| What do you know? | Choose |
| --- | --- |
| I know the goal and need a procedure. | [Find an Agent Guide](agent-guides.md) |
| I need the names of controls in a native app. | [Search an Application Map](application-maps.md) |
| I can predict the next steps in one focused window. | [Submit a Plan](native-plans.md) |
| I want to run a trusted workflow across apps. | [Install or write a Recipe](recipes.md) |
| I want to expose a command to the CLI and MCP. | [Create a Plugin](plugins.md) |

## Maintain and troubleshoot

- [Use the local diagnostics edition](diagnostics.md)
- [Understand local data](../README.md#privacy), [Map storage](application-maps.md#privacy-and-cleanup) and [app profiles](native-controls.md#agent-desktop-app-data)
- [Recover an interrupted Plan](native-plans.md#results-and-recovery) or [diagnose a missing Recipe](recipes.md#if-hello-world-is-missing)
- [Upgrade, roll back or uninstall](build.md#maintenance)
- [Get support](../SUPPORT.md) or [report a security concern](../SECURITY.md)

## Develop Bdesk
[Check release candidates](candidates.md)

[Build and test](build.md) · [Contribute](../CONTRIBUTING.md) · [Triage issues](issue-triage.md) · [Triage PRs](pr-triage.md) · [Request CodeRabbit](coderabbit.md) · [Request Qodo](qodo.md) · [Prepare a release](release.md)
