# Run the two offline configurations. Never package, install or publish.
check: default-check packaged-check

# Verify the development configuration.
default-check:
    cargo fmt --check
    cargo clippy --locked --offline --all-targets -- -D warnings
    cargo test --locked --offline --quiet

# Verify the packaged feature without building a release.
packaged-check:
    cargo clippy --locked --offline --all-targets --features packaged -- -D warnings
    cargo test --locked --offline --quiet --features packaged
