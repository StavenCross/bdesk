ARG BASE=ghcr.io/stavencross/bdesk-ci@sha256:324bcab9262de6535625f134583bf54447527a7af6beee02563caf49fccb6275
FROM ${BASE} AS build
COPY Cargo.toml Cargo.lock /seed/
WORKDIR /seed
# Only the locked dependency graph is real. Never build a checkout here.
RUN mkdir src && touch src/lib.rs && useradd -m -u 1001 builder && install -d -o builder /export
USER builder
ENV HOME=/home/builder CARGO_TARGET_DIR=/home/builder/target CARGO_BUILD_JOBS=4
ENV CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
RUN cargo fetch --locked --target x86_64-unknown-linux-gnu && \
    cargo clippy --locked --offline --all-targets -- -D warnings && \
    cargo test --locked --offline --no-run && \
    cargo clean --offline -p bdesk && \
    test -z "$(find "$CARGO_TARGET_DIR" -iname '*bdesk*' -print -quit)" && \
    cp Cargo.toml Cargo.lock /export/ && \
    cp -r "$HOME"/.cargo/registry/cache/* /export/sources && \
    tar -C "$HOME" -cf /export/target.tar target

FROM ${BASE}
COPY --from=build /export/ /opt/deps/
