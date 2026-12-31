# Manual Bdesk release checklist

Use this checklist for an approved release from a clean checkout on the [build platform](build.md). It keeps the tested source, published files and installation instructions together. A merged pull request does not authorize publication.

## Before packaging

- [ ] Read the merged changes since the previous tag. Apply the [versioning rules](../CONTRIBUTING.md#release-versioning). Record the exact merged commit and check the version, release links and supported platform.
- [ ] Review the public diff, metadata, examples, licenses and screenshots for private material. Check documentation links and release notes.
- [ ] For a documentation-only release, identify the existing application and link its installer. Skip the binary steps.
- [ ] For software changes, run `just check` locally after preparing [build prerequisites](build.md). Record the test results and limitations. Follow [Build and verify](build.md#build-and-verify) at the release revision, including extension checks.

## Verify the package

- [ ] Follow [Create a distributable archive](build.md#create-a-distributable-archive). Check the staged checksums, identity, notices and distribution test in a disposable environment.
- [ ] Exercise the changed behavior on the packaged build. Check takeover and handback for desktop changes. Use a synthetic profile for browser checks. Verify upgrade and rollback instructions against the last working package.
- [ ] Confirm the archive name, SHA-256 file, executable version and commit agree. Keep test records and the previous working package locally.

## Publish and check

- [ ] Prepare a draft using the template below. Check the proposed tag target against the tested commit. Attach the archive and checksum together for binary releases.
- [ ] After approval, publish manually. Verify the public tag, release notes and download links. Download both files into a clean directory and run `sha256sum -c` with the downloaded checksum filename.
- [ ] If verification fails, stop recommending the affected build. Document the issue, point users to the last verified package and prepare a corrected release under a new version. Keep [maintenance and rollback instructions](build.md#maintenance) accessible.

## Release notes template

Copy the relevant sections into the release draft. Replace the prompts and remove unused sections.

```markdown
## What changed
Describe the user-visible improvement and who benefits.

## Install or upgrade
Link the versioned installation guide. Name the supported platform and installer version.
Explain any changes to permissions, browser pairing or data handling.

## Verification
List checks run, tested environments and known limitations.
Link the archive and checksum or the previous installer for a docs-only release.

## Recovery
Link the previous verified version and describe any special rollback steps.

## Contributors
Credit contributors and link the relevant pull requests.
```
