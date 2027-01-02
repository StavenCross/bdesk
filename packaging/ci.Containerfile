FROM registry.fedoraproject.org/fedora@sha256:e6211d5eccca3efae455f5935b36c2a359b3e4a0d2350287f261786f84f13a2e
LABEL org.opencontainers.image.source="https://github.com/StavenCross/bdesk"
COPY install-ci.sh rust-toolchain.toml /opt/ci/
RUN bash /opt/ci/install-ci.sh
# Resolve the repository pin once. Keep only the compiler and tools, no builder home.
RUN cd /opt/ci && curl -fsSL https://sh.rustup.rs -o rustup.sh && \
    sh rustup.sh -y --no-modify-path --default-toolchain none && \
    /root/.cargo/bin/rustc --version && \
    mv "$(/root/.cargo/bin/rustc --print sysroot)" /opt/rust && \
    rm -r /root/.cargo /root/.rustup rustup.sh
ENV PATH="/opt/rust/bin:/usr/local/bin:/usr/bin:/bin"
RUN cargo fmt --version && cargo clippy --version
# Remove build-specific identifiers and mirror logs in the same squashed layer.
RUN truncate -s 0 /etc/machine-id && rm -f /var/lib/dbus/machine-id /var/log/dnf5.log*
