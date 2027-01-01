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
- [ ] Confirm the archive name, SHA-256 file, executable version and commit agree. Keep test records and the previous working package locally.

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

- [ ] Prepare a draft using the template below. Check the proposed tag target against the tested commit. Attach the archive and checksum together for binary releases.
- [ ] After approval, publish manually. Verify the public tag, release notes and download links. Download both files into a clean directory and run `sha256sum -c` with the downloaded checksum filename.
- [ ] If verification fails, stop recommending the affected build. Document the issue, point users to the last verified package and prepare a corrected release under a new version. Keep [maintenance and rollback instructions](build.md#maintenance) accessible.

## Release notes template

Use all seven headings in order. Replace the prompts with concise, version-specific notes.
For a small release, say when a category has no changes. Keep installation warnings,
known limitations and recovery steps visible. Include benchmark results only when
measurements are available.

Replace the example with one line per included PR, even for repeat authors.
If there were no PRs, say so.

```markdown
## Features

Highlight the main improvements and give a practical example when useful.

## What's changed

- List smaller changes to behavior, defaults, documentation or compatibility.

## Bugfixes

- Describe the symptom and what now works. Identify fixes found during development.

## Install or upgrade

Link the versioned instructions and name the platform and installer version.
Point to the archive and checksum or the existing installer for a docs-only release.
Explain changes to permissions, browser pairing or data handling.

**SHA-256** for `<exact installer archive filename>`

`<64 lowercase hexadecimal characters from sha256sum>`

## Verification

Summarize recorded checks, environments and limitations. If benchmarked, show
the versions, actual values, units, workload and setup costs or exclusions.
Distinguish measured results from checks readers can run themselves.

## Recovery

Link the previous working release and document rollback steps or limitations.

## Contributors

- [#123](https://github.com/StavenCross/bdesk/pull/123) Exact PR title — Thanks @author for your contribution!
```
