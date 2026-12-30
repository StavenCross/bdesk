# Contributing to Bdesk

## Before you start

Open an issue for new capabilities or changes to desktop ownership, browser routing or packaging. Describe the task a person or agent should be able to finish and the smallest example that fails today. Small fixes can go straight to a pull request. Report sensitive problems [privately](SECURITY.md).

## Setup

Fork the project, clone your fork and create a short-lived branch off main. Follow the [build guide](docs/build.md) on x86-64 Bazzite KDE. Rustup reads rust-toolchain.toml. Install just if you want the combined checks. Use a separate user or virtual machine for graphical work.

## Making a change

- Add a failing test for the behavior first. Fix the shared Rust operation so CLI and MCP stay consistent.
- Keep errors short. Include a useful next step when the caller can recover.
- Use ordinary application behavior. Prefer a general shortcut or accessible action over a recipe for one program.
- Keep a human takeover authoritative. Never retry an uncertain click or submission automatically.
- Document changes to public commands, prerequisites and installation in the same PR.

## Tests

Run `just check` or use the Cargo commands in [Building](docs/build.md). For browser changes run the extension checks through staging. For launch or control changes exercise the packaged executable in a disposable graphical login. A passing unit test cannot demonstrate where a physical click landed.

## Try it on a desktop

Start with `bdesk health`. Open a throwaway note and try takeover, handback and fresh observation. Verify the stored result separately and release the checkout. Use a synthetic browser profile for browser changes. Never run the ignored graphical tests as a group on your own session. Some take foreground input.

## What reviews usually catch

Check for stale references after navigation, unexpected profile switches, repeated input, new host dependencies and errors that claim success before a window appears. Test both a normal result and recovery. Keep unrelated reformatting separate.

## Screenshots

For visible changes, include before and after images at the same scale. Use invented documents on a disposable desktop. Inspect tabs, labels, bookmarks, paths and image metadata. Do not include private screenshots, diagnostic dumps, wallet prompts or pairing values.

## Pull requests

Explain what changed, why, how to reproduce the previous behavior and which checks you ran. State untested configurations and any effect on upgrades or rollback. Include the desktop environment and package version for graphical issues. Keep generated builds, local notes and machine-specific tests out of Git.

## Review

Respond to feedback with a focused change or evidence. Re-run affected checks and describe the result. Contributions to original Bdesk code are made under the [MIT license](LICENSE). Preserve upstream notices.
