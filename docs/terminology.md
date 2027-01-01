# Bdesk terminology

Use these names when choosing a desktop, interpreting a response or writing a
[feature guide](../CONTRIBUTING.md#documentation).

## Desktop control

| Term | Meaning |
| --- | --- |
| Agent Desktop | Shared workspace with its own windows and cursor. The default for agent work. CLI commands use `private`. |
| Human Desktop | The user's existing KDE desktop. Use `personal` for desktop commands on the primary display. Human Chrome uses `bdesk browser`. |
| Checkout | A session's claim to control one desktop. Releasing it leaves applications open. |
| Takeover | The human takes control. Wait for handback and check the live target before continuing. |
| Stop | The operator stops control. Check status and wait for the operator to allow control again. |

## Identifiers

An **application ID** names a catalog entry such as `org.kde.kfind`. Use it
to launch an app or look up its Map. A **target reference** identifies a live
app, window or browser task. A **control reference** identifies an observed
widget. Use the latest reference of the requested kind. A saved label alone
cannot establish which window or control is active.

## Reusable work

- An **Agent Guide** gives instructions and checks for a goal. Reading one runs nothing.
- An **Application Map** records observed native controls. Verify labels against the current app.
- A **Plan** batches predictable steps in one focused window.
- A **Recipe** runs a trusted local workflow that can span applications.
- A **Plugin** adds commands through a local executable.

See the [task index](README.md#plan-and-reuse-work) to choose a tool and try it.
