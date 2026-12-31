# Trust and incident response

Use Bdesk only with trusted clients in a trusted Linux login. The Agent Desktop isolates display and focus. Its processes run as you, share your files and can use your network. The local sockets trust the same user. A checkout coordinates operators and does not authenticate a remote user. Never expose the stdio server over an unauthenticated network.

Agent Desktop app profiles and Chrome data persist across restarts and are shared by subsequent operators. Use trusted apps and agents. The separate home is a convenience, not a security boundary. An app may open a web link in the signed-in Agent Desktop browser. As with other desktop link handlers, URLs can appear in process arguments and browser history. Keep sign-in links out of diagnostics. See [profile storage and reset](docs/native-controls.md#agent-desktop-app-data).

Bdesk 0.14.1 enables `browser_run_code_unsafe` for CLI and MCP clients on new installations and upgrades. Treat paired browser access as permission to run local code as your Linux user. No tab boundary, Stop or disconnect can confine arbitrary code once dispatched. Limit connections to trusted clients and review their access before upgrading. See [Playwright through Bdesk](docs/browser-tools.md).

The extension requests debugger, activeTab, tabs, tabGroups, storage and access to all URLs. A paired client may operate websites as the signed-in user. Keep the unpacked extension directory writable only by you. Inspect updates before loading them. A browser debugging banner is expected. Browser tasks on the Human Desktop can operate separately from desktop Stop.

Use the viewer's Stop for the affected desktop, disconnect the client, and cancel Chrome debugging or disable the extension if necessary. Stop cannot recall an already dispatched action. Revoke KDE sharing permissions in system settings. If pairing material escaped, disconnect existing clients, rotate the token in that profile and repeat enrollment. Inspect any uncertain effects before trying again.

Screenshots, accessibility results and clipboard data can contain sensitive content. Screenshots are explicit requests. Delete temporary images promptly. Never submit real profiles, screenshots of personal data, tokens, cookies, login paths or unredacted logs.

Report sensitive issues through GitHub's private vulnerability reporting feature when available. If unavailable, ask for a private contact in a minimal maintainer issue without describing the issue or posting sensitive details. Include affected versions, impact and a disposable reproduction privately.
