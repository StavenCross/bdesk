# Bdesk PR image

The three code PR jobs use a public Fedora image with the build packages
and pinned Rust toolchain already installed. A second layer includes
precompiled third-party Rust dependencies and their original source
archives in `/opt/deps/sources`. Cargo still fetches locked inputs and checks
fingerprints. Every code PR builds Bdesk and runs the tests. PR jobs need no
registry credentials. Changed Cargo manifests or locks skip the archive.
Manual checks and candidate builds install their tools from scratch.

## Refresh the tools base

A maintainer rebuilds after a toolchain or Fedora dependency change, for
security updates, or when updating the base digest. Keep the Fedora digest
in `packaging/hosted.sh` and `packaging/ci.Containerfile` identical.
Use a trusted checkout and Podman on Linux x86-64. Build only from the
three reviewed inputs. Never publish a contributor's build directly.

```sh
context=$(mktemp -d)
cp packaging/ci.Containerfile packaging/install-ci.sh rust-toolchain.toml "$context/"
podman build --pull=always --layers=false --identity-label=false \
    -f "$context/ci.Containerfile" -t localhost/bdesk-ci:refresh "$context"
podman run --rm localhost/bdesk-ci:refresh rustc --version
podman history --no-trunc localhost/bdesk-ci:refresh
```

Inspect the layers and metadata before publishing. Use an authenticated
maintainer session with package write access and a new tag for each build.

```sh
tag=$(date -u +%Y%m%d%H%M%S)
repo=ghcr.io/stavencross/bdesk-ci
podman push --digestfile "$context/digest" localhost/bdesk-ci:refresh "docker://$repo:$tag"
skopeo inspect --no-creds "docker://$repo@$(cat "$context/digest")"
```

Set `BASE` in `packaging/deps.Containerfile` to the verified tools digest.
Keep that base available for dependency refreshes.

## Refresh Rust dependencies

Use the existing tools base for changes to Cargo.toml or Cargo.lock. Build
from a trusted revision with only the recipe and public Cargo inputs.
The build uses an empty library, then removes its outputs. Check that
the archive contains no Bdesk artifacts and that crate checksums match
Cargo.lock. Review the locked sources and their licenses before publishing.

```sh
context=$(mktemp -d)
cp packaging/deps.Containerfile Cargo.toml Cargo.lock "$context/"
podman build --pull=always --layers=false --identity-label=false \
    -f "$context/deps.Containerfile" -t localhost/bdesk-ci:refresh "$context"
podman run --rm localhost/bdesk-ci:refresh tar -tf /opt/deps/target.tar
```

Repeat the inspection, push and anonymous check above with a new tag.
Update the GHCR digest in `packaging/hosted.sh` in the same PR as the
input changes. A mismatch in the installer or Rust declaration stops the
suite before compilation. Run `bash tests/pr-checks.sh` and verify all three
hosted jobs. For rollback restore the prior digest and matching inputs.
Keep the previous image available for pinned revisions. Never bypass the
required check or the production exclusion gate.
