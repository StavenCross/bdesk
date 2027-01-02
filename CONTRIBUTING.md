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
- Follow the [documentation requirements](#documentation) for every feature change.

## Documentation

Every PR that adds or changes a feature **must update the relevant documentation
in the same PR**. Include changes to defaults, outputs, errors, permissions,
installation and recovery. Check both CLI and MCP. Update the README, help and
[packaged skill](packaging/skills/bdesk/SKILL.md) or its references where affected.

Write for someone using the implementation in this checkout. This applies to
the [documentation index](docs/README.md) too. Explain what works, what it
requires and how to verify the result. Put release history in release notes.
Keep version numbers only where needed to select a build, protocol or compatible
dependency. Link to the owning guide instead of copying instructions.

Use one topic per page and the [shared terminology](docs/terminology.md).
Follow this order where it helps the reader. Skip sections that do not apply.

1. Explain the task, when to choose this feature and what must be ready.
2. Give the smallest useful example. Show equivalent CLI and MCP inputs together
   where supported. Name the tool, desktop and any values the reader must supply.
3. Describe the expected response, how to check the actual effect and common
   workflows. Use fictional examples and put warnings before risky steps.
4. Explain limits, troubleshooting, recovery and any data retained. Link related
   tasks and add every new guide to the index.

Run changed examples in a disposable environment. Check both the normal result
and relevant failure cases. Verify paths and heading links. Report what you
tested and any untested steps in the PR.

## Tests

Every pull request reports **Bdesk PR checks**. Only [listed prose files](.github/ci/route.py) can take the short path. It checks whitespace, conflict markers and relative Markdown file links. External sites and section anchors are outside its scope. Deletions, renames, release instructions, packaged files, mixed changes and uncertain diffs run the full suite.

Full PR checks run three jobs in parallel. The default job also runs formatting
and release contracts. The packaged job includes extension tests. The third
job checks the packaged build with diagnostics enabled. All three must pass.
PR jobs start the Rust tests first so Clippy can run while the tests execute.
Both results count even when their output interleaves.
These jobs use the [prebuilt PR image](docs/ci-image.md).
Only these temporary PR builds disable incremental compilation and debug
symbols. Debug assertions stay enabled. To reproduce a job after setup, run
`bash packaging/pr-check.sh default`, replacing `default` with `packaged`
or `diagnostics` as needed.
Manual checks and release candidates always use the full suite. To test routing locally, run `python3 -B -m unittest discover .github/ci` from the repository root.

Run `just check` or use the Cargo commands in [Building](docs/build.md). For browser changes run the extension checks through staging. For launch or control changes exercise the packaged executable in a disposable graphical login. A passing unit test cannot demonstrate where a physical click landed.

## Try it on a desktop

Start with `bdesk health`. Open a throwaway note and try takeover, handback and fresh observation. Verify the stored result separately and release the checkout. Use a synthetic browser profile for browser changes. Never run the ignored graphical tests as a group on your own session. Some take foreground input.

## What reviews usually catch

Check for stale references after navigation, unexpected profile switches, repeated input, new host dependencies and errors that claim success before a window appears. Test both a normal result and recovery. Keep unrelated reformatting separate.

## Screenshots

For visible changes, include before and after images at the same scale. Use invented documents on a disposable desktop. Inspect tabs, labels, bookmarks, paths and image metadata. Do not include private screenshots, diagnostic dumps, wallet prompts or pairing values.

## Pull requests

Use a short, imperative title in sentence case. Start with a verb and name the
effect, for example, `Keep the Agent Desktop cursor visible while typing`.
Omit category prefixes, issue numbers and trailing periods. Reserve version
numbers for release PRs, such as `Release Bdesk 0.15.0 with Agent Guides and Application Maps`.
Release notes credit each contributor using the PR title.

Explain what changed, why, how to reproduce the previous behavior and which checks you ran. State untested configurations and any effect on upgrades or rollback. Include the desktop environment and package version for graphical issues. Keep generated builds, local notes and machine-specific tests out of Git.

## Automated checks

GitHub runs **Bdesk PR checks** when you open or reopen a pull request or
push new commits to it. The latest run replaces any unfinished run for that
PR. GitHub may ask a maintainer to approve runs from forks.

The check is required for merges into main. Open the failed job in the PR
to see the first error. To reproduce it locally, follow the [build setup](docs/build.md)
and run `just check` and `just extension-check`. These checks have read-only
repository access. [Release preparation](docs/candidates.md) remains manual.

## Review

Respond to feedback with a focused change or evidence. Re-run affected checks and describe the result. Contributions to original Bdesk code are made under the [MIT license](LICENSE). Preserve upstream notices.

## Release versioning

Use `MAJOR.MINOR.PATCH` for Bdesk releases and prefix Git tags with `v`.
Group related commits into a release. The highest-impact change determines
the bump. Reset lower numbers to zero and classify dependency updates by
their actual impact.

- **Patch** (`0.3.0` → `0.3.1`) for README and other documentation changes,
  bug fixes, cosmetic changes and compatible dependency fixes. A docs-only
  release needs no binary rebuild. State which application version still applies.
- **Minor** (`0.3.1` → `0.4.0`) for compatible new functionality, including
  new MCP tools and desktop capabilities.
- **Major** for breaking changes, incompatible interfaces or required major
  migrations (`1.x.x` → `2.0.0`). Reserve `1.0.0` for the first stable release
  after verifying clean installation, dependable upgrades and stable CLI
  and MCP interfaces. Before 1.0, flag breaking changes in your PR so the project owner can decide the version bump.

Use `0.4.0-alpha.1` for experiments, `0.4.0-beta.1` for feature-complete
testing and `0.4.0-rc.1` for release candidates. Increment the suffix number
within each stage. Drop the suffix for the final release.

Write a concise changelog for every release. Commits do not automatically
trigger releases. Maintainers publish approved releases manually. Users choose when to update.

## Maintainer workflow

All application changes land through pull requests, including maintainer changes.
Run checks locally and include their results. For visible changes, add a sanitized
screenshot when it helps explain the behavior. Use disposable data and omit
account names, local paths, real conversations and browser profiles. A merge can
ship alongside other changes in a later release.

See the [local release checklist and notes template](docs/release.md) when preparing a release. Read the [code of conduct](CODE_OF_CONDUCT.md) before participating.

Use [manual candidate checks](docs/candidates.md) for release builds. Changes to packaging and production exclusion require independent review.

Keep [diagnostic instrumentation](docs/diagnostics.md) behind Rust conditional compilation, including timing and argument construction. Never enable it by default or through the packaged feature. Changes to these boundaries, dependency choices and edition switching require independent review. Treat any production inclusion as a critical release blocker.
