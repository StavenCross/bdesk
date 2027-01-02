# Run the offline configurations. Never package, install or publish.
check: default-check packaged-check diagnostics-check release-check

release-check:
    bash tests/release.sh

# Verify the development configuration.
default-check: format-check default-lint default-test

format-check:
    cargo fmt --check

default-lint:
    cargo clippy --locked --offline --all-targets -- -D warnings

default-test:
    cargo test --locked --offline --quiet

# Verify the packaged feature without building a release.
packaged-check: packaged-lint packaged-test

packaged-lint:
    cargo clippy --locked --offline --all-targets --features packaged -- -D warnings

packaged-test:
    cargo test --locked --offline --quiet --features packaged

diagnostics-check: diagnostics-lint diagnostics-test

diagnostics-lint:
    cargo clippy --locked --offline --all-targets --features packaged,diagnostics -- -D warnings

diagnostics-test:
    cargo test --locked --offline --quiet --features packaged,diagnostics

extension-check:
    bash packaging/release.sh extension

package edition out:
    bash packaging/release.sh package {{quote(edition)}} {{quote(out)}}

verify-release out:
    bash packaging/verify.sh full {{quote(out)}}

draft-release source notes local_notes="":
    bash packaging/draft.sh {{quote(source)}} {{quote(notes)}} {{quote(local_notes)}}
