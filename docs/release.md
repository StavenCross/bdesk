# Manual Bdesk release checklist

Use this checklist for an approved release from a clean checkout on the [build platform](build.md). It keeps the tested source, published files and installation instructions together. A merged pull request does not authorize publication.
For every binary release follow the [mandatory candidate gate](candidates.md) before drafting and publishing. Use the local draft command for the steps below.

## Before packaging

- [ ] Read the merged changes since the previous tag. Apply the [versioning rules](../CONTRIBUTING.md#release-versioning). Record the exact merged commit and check the version, release links and supported platform.
- [ ] Review the public diff, metadata, examples, licenses and screenshots for private material. Check documentation links and release notes.
- [ ] For a documentation-only release, identify the existing application and link its installer. Skip the binary steps.
- [ ] For software changes, run `just check` locally after preparing [build prerequisites](build.md). Record the test results and limitations. Follow [Build and verify](build.md#build-and-verify) at the release revision, including extension checks.

## Verify the package

- [ ] Follow [Create a distributable archive](build.md#create-a-distributable-archive). Check the staged checksums, identity, notices and distribution test in a disposable environment.
- [ ] Exercise the changed behavior on the packaged build. Check takeover and handback for desktop changes. Use a synthetic profile for browser checks. Verify upgrade and rollback instructions against the last working package.
- [ ] For each edition, confirm the archive name, SHA-256 file, executable version, edition and commit agree. Keep test records and the previous working package locally.

## Release consistency check

Run these checks on the draft and confirm the published result after release.

- [ ] Use `Bdesk MAJOR.MINOR.PATCH · Short summary` for the title. Keep the
  `v` prefix on the Git tag only. Retain any prerelease suffix in both.
- [ ] Match the tag to the tested commit. For binaries, compare the version in
  `Cargo.toml`, `bdesk version`, the README download commands, the build guide
  and the archive name. Check the installation links at the tagged revision.
- [ ] Check all seven headings against the template below. Compare the PR credits
  with the changes since the previous published tag, including squash and rebase
  merges. Verify each linked PR, current title and author on GitHub.
- [ ] For each binary archive, compare the filename and full output of
  `sha256sum ARCHIVE` with the attached `.sha256` file and the notes.
  For a docs-only release verify the linked installer and label its checksum
  with its actual version. For source only, state that no installer was published.

## Publish and check

- [ ] Prepare a draft using the template below. Check the proposed tag target against the tested commit. For a binary release, check that the draft includes both archives and their matching checksum files.
- [ ] After approval, publish manually. Verify the public tag, release notes and download links. Download all four files into a clean directory and run `sha256sum -c` for each checksum file.
- [ ] If verification fails, stop recommending the affected build. Document the issue, point users to the last verified package and prepare a corrected release under a new version. Keep [maintenance and rollback instructions](build.md#maintenance) accessible.

## Release notes template

For a binary release, copy the block below into the [local draft notes file](candidates.md#create-an-unpublished-draft).
The first line supplies the title. Replace `VERSION` throughout with the package version
without the tag prefix, fill in `SUMMARY` and replace both checksum placeholders with
the corresponding 64 lowercase hexadecimal digits. Keep the exact checksum labels.

Keep the seven headings in order. Replace bracketed prompts with release-specific
details and say when a category has no changes. Keep the standard download first
and the development warning visible above the expandable walkthrough.
Credit each included PR separately, even for repeat authors. If there were none, say so.
Include benchmark results only when measured, with versions, units, workload and limitations.

For documentation-only or source-only notes, retain the headings but remove
inapplicable binary claims, instructions and checksums. Link the actual existing
installer for documentation updates or say that no installer was published.

```markdown
Bdesk VERSION · SUMMARY

## Features

[Describe the main user-facing change and give one practical example.]

**For contributors**, this release includes a separate diagnostics build. Use it to find slow operations, investigate failures, or check whether a change improves performance. It measures CLI, MCP, desktop controller and viewer activity.

## What's changed

- [Describe changes to defaults, permissions, pairing or compatibility. Say when none changed.]

## Bugfixes

- [Describe the symptom and the corrected behavior, or state that there are no fixes.]

## Install or upgrade

### Standard build for everyday use

**For everyday use, download [Bdesk VERSION for Bazzite KDE, x86-64](https://github.com/StavenCross/bdesk/releases/download/vVERSION/bdesk-VERSION-bazzite-x86_64.tar.gz)** and its [SHA-256 file](https://github.com/StavenCross/bdesk/releases/download/vVERSION/bdesk-VERSION-bazzite-x86_64.tar.gz.sha256). This standard build leaves out Bdesk’s diagnostic logging and telemetry code. No setting can turn it on.

Follow the [installation instructions for VERSION](https://github.com/StavenCross/bdesk/blob/vVERSION/README.md#install-the-package). Save both files in the same empty directory. Run as your desktop user without sudo. For upgrades or edition changes, follow the idle shutdown steps below first.

~~~sh
name=bdesk-VERSION-bazzite-x86_64
sha256sum -c "$name.tar.gz.sha256" &&
  tar -xzf "$name.tar.gz" &&
  bash "$name/install.sh"
~~~

Run `bdesk version` and confirm the edition is `production`. Run `bdesk health` before starting work.

### Before upgrading or changing editions

Finish tasks and release both desktops. Save your work, close Agent Desktop apps, quit the tray and viewer, and close Bdesk MCP clients. Stop the controllers only when idle.

~~~sh
systemctl --user stop bdesk-v2-private.service bdesk-v2-personal.service
~~~

### Development edition for contributors

> [!WARNING]
> **DEVELOPMENT-LOGGING · DEVELOPMENT ONLY · LOCAL LOGGING AND TELEMETRY ENABLED**
>
> Skip this download unless you’re developing Bdesk or deliberately reproducing a bug. It runs the same Bdesk version with extra measurement code. It adds no everyday features, can affect timing, and writes activity records that can reveal when and how often you use Bdesk. Installing it switches your active copy until you switch back.
>
> **Bdesk keeps these records on your machine.** Bdesk never transmits diagnostic records. Use an unsynced local home, exclude the diagnostics folder from backups and sync, and never upload the files or paste them into an issue or chat.

<details>
<summary>How to investigate a slow Bdesk operation</summary>

1. **Choose a small test.** For example, if checking desktop status feels slow, repeat the same operation with the same workload. Keep the standard package for recovery.
2. **Switch deliberately.** Complete the idle shutdown above. From the release assets download the `DEVELOPMENT-LOGGING` archive and its matching `.sha256` file into a clean directory. The installer requires explicit consent.

~~~sh
name=bdesk-VERSION-DEVELOPMENT-LOGGING-bazzite-x86_64
sha256sum -c "$name.tar.gz.sha256" &&
  tar -xzf "$name.tar.gz" &&
  bash "$name/install.sh" --accept-local-diagnostics
~~~

3. **Confirm the build.** Run `bdesk version` and `bdesk health`. Expect `diagnostics` and the development warning. Restart any MCP clients you need. If collection is degraded, records may be missing.
4. **Reproduce and inspect locally.** For the status example, run `bdesk private status` several times. This command shows the last ten matching records on your machine.

~~~sh
jq -c 'select(.operation == "status") |
  {trace, source, outcome, duration_us}' \
  ~/.local/state/bdesk/diagnostics/bdesk.jsonl | tail -n 10
~~~

5. **Test a fix.** Match client and controller records by `trace`. If both are slow, investigate the controller first. If only the client is slow, look at work outside the controller. Durations are in microseconds and can overlap, so don’t add them. Repeat the same test on the same machine with your [modified packaged build](https://github.com/StavenCross/bdesk/blob/vVERSION/docs/candidates.md#local-reproduction). Switch back using **Recovery** below and confirm the improvement with the standard build.

**What stays on disk.** Records include timestamps, operation categories, outcomes, timings, available sizes and counts, and CPU, memory and rendering samples. They exclude typed text, arguments, URLs, clipboard contents, screenshots and UI trees. Timing alone can reveal activity patterns.

Bdesk keeps up to two 50 MiB files in `~/.local/state/bdesk/diagnostics/`. Files older than seven days expire on subsequent writes. Inactive files can remain longer. [Read the diagnostics guide](https://github.com/StavenCross/bdesk/blob/vVERSION/docs/diagnostics.md) for storage requirements and field definitions.

</details>

### Download checksums

**SHA-256** for `bdesk-VERSION-bazzite-x86_64.tar.gz`

`PRODUCTION_SHA256`

**SHA-256** for `bdesk-VERSION-DEVELOPMENT-LOGGING-bazzite-x86_64.tar.gz`

`DIAGNOSTICS_SHA256`

## Verification

[State what was tested on these exact archives, the platform, results and limitations. Include production exclusion, development recording, and switching back. Report only completed checks. Keep diagnostic records and derived measurements private.]

## Recovery

**To turn off development logging**, repeat the idle shutdown above. From the unpacked **standard** directory for VERSION, run `bash install.sh` without the consent flag. Confirm `bdesk version` reports `production`, run `bdesk health`, then reopen your clients.

Switching back stops new collection and leaves existing files in place. To clear your history after closing all diagnostics processes, delete only `bdesk.jsonl` and `bdesk.jsonl.1` from `~/.local/state/bdesk/diagnostics/`.

[Link the previous working release and explain any version-specific rollback limitations.]

## Contributors

- [#NUMBER](https://github.com/StavenCross/bdesk/pull/NUMBER) Exact PR title — Thanks @author for your contribution!
```
