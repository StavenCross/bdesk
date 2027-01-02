# Bdesk PR image

The three code PR jobs use a public Fedora image with the build packages
and pinned Rust toolchain already installed. This saves setup time on each
standard runner. The repository still supplies all application code, locked
dependencies and tests at job time. PR jobs need no registry credentials.
Manual checks and candidate builds install their tools from scratch.

## Refresh the image

A maintainer rebuilds after a toolchain or Fedora dependency change, for
security updates, or when updating the base digest. Keep the Fedora digest
in `packaging/hosted.sh` and `packaging/ci.Containerfile` identical.
Use a trusted checkout and Podman on Linux x86-64. Build only from the
three reviewed inputs. Never publish a contributor's build directly.

```sh
context=$(mktemp -d)
cp packaging/{ci.Containerfile,install-ci.sh} rust-toolchain.toml "$context/"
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

Update the GHCR digest in `packaging/hosted.sh` in the same PR as the
input changes. A mismatch in the installer or Rust declaration stops the
suite before compilation. Run `bash tests/pr-checks.sh` and verify all three
hosted jobs. For rollback restore the prior digest and matching inputs.
Keep the previous image available for pinned revisions. Never bypass the
required check or the production exclusion gate.
