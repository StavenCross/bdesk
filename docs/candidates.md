# Manual release candidates

A maintainer can check main or prepare immutable candidates. Actions has read-only repository access. Dispatch **Bdesk checks** on main with the default inputs for checks. To prepare, also select prepare and enter the exact main commit and package version. Hosted builds use Fedora 45 and public locked inputs. Only archives, checksums and build manifests are retained for seven days. A passing hosted run is insufficient for release.

## Local reproduction

Use the [build prerequisites](build.md) and a clean clone. Populate the caches as in the build guide. Set BDESK_INPUTS if the input directory differs from ~/.cache/bdesk-inputs. Use separate clean clones for separate builds and an empty external output directory. Run these commands from the repository root.

```sh
just check
just extension-check
just package production "$out"
# From the second clean clone of the same revision, using the same output directory
just package diagnostics "$out"
just verify-release "$out"
```

## Mandatory production exclusion gate

The verifier checks artifact identity, checksums, inventory, CLI, MCP and installation. Finish these checks locally in a disposable desktop on the exact archives before attesting. A missing, failed, stale or inconclusive result blocks the entire release.

- Confirm independent review of changes to build features, packaging and exclusion checks. Compare the loaded dependencies with the approved source and confirm there is no Bdesk diagnostic instrumentation in production.
- Exercise private and personal desktop operations, a synthetic paired browser, viewer, takeover, invalid requests and controller restarts. Test an idle upgrade and rollback. Check that production collects no events, changes no diagnostic files and attempts no telemetry connections. Use local file and network observation. Keep private data local.
- Record the commit, editions, manifest digest, archive hashes, run and attempt if applicable, review and pass/fail locally. Enter the requested digest only for those exact candidates. Requalify any changed bytes.

## Create an unpublished draft

Use a trusted clean checkout of the approved main commit, an authenticated local GitHub CLI and an interactive terminal. Prepare an external notes file with the release title on line one and the [seven release sections](release.md) below it. Use the exact SHA-256 heading and backtick-delimited digest from that template once per archive. Missing, mismatched or repeated entries block drafting. Run `just draft-release RUN_ID NOTES` or `just draft-release local OUT NOTES` for locally built packages. This invokes full verification before writing and compares downloaded draft assets with the qualified files. No runner creates a release.

Inspect partial failures by draft ID before retrying. Never replace assets or move a tag. Before manual publication verify the exact target, asset set and downloaded hashes against the local decision again. Obtain explicit publication approval. Documentation-only releases may reference an existing qualified package.

## Two editions

Build `just package diagnostics "$out"` in a separate clean clone of the same revision alongside the production archive before local verification. Hosted preparation does this in separate jobs. Run the [local diagnostics checks](diagnostics.md) before attesting. Include both edition names and hashes in the notes. Keep normal installation commands production-only. Missing or inconclusive evidence for either edition blocks the draft and publication.

The verifier compares resolved dependency sets, feature selection, notices, binary markers, identity and packaging. Marker scans supplement compile-time review. The installed development edition must produce local synthetic events and the standard installation must remain silent even with development settings present. The files tested locally must match the downloads byte for byte.
