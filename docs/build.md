# Building Bdesk on Bazzite KDE

Build from a clean Git clone on **x86-64 Fedora 45 based Bazzite KDE**. A source archive lacks the Git revision used to identify a package. This guide produces a versioned directory in your home folder. Live agents should use only the installed package.

## Prerequisites

Use an ordinary graphical user session. You need Git, Bash, coreutils, curl, jq, a C compiler and linker, pkg-config, rustup, RPM tools, cpio, tar, xz, Node 22 and npm. The host must trust the Fedora 45 signing key. Never disable verification. The stager uses /usr/bin/npm and the default ~/.npm cache. Check the [runtime requirements](../README.md#requirements) separately.

```bash
git clone https://github.com/StavenCross/bdesk.git
cd bdesk
git switch --detach v0.14.2
rustup show
for tool in git cc pkg-config curl jq rpmkeys rpm2cpio cpio cargo npm node; do
  command -v "$tool" || echo "Missing $tool"
done
```

Resolve missing programs before proceeding. Use your system's supported installation process. Do not run the build as root.

## Build and verify

Run this block from the clone in Bash. Keep the same terminal for the next step. Downloads use public npm, GitHub, Fedora and Cargo sources. The first build can take several minutes.

```bash
(
  set -euo pipefail
  umask 077
  cache="$HOME/.cache/bdesk-inputs"
  dest="$HOME/.local/share/bdesk/packages"
  mkdir -p "$dest"
  bash packaging/inputs.sh "$cache"
  export BDESK_PLAYWRIGHT_SOURCE="$cache/playwright"
  for part in provider extension; do
    (cd "$part" && /usr/bin/npm ci --ignore-scripts --no-fund --no-audit --cache "$HOME/.npm")
  done
  cargo fetch --locked
  cargo fmt --check
  cargo clippy --locked --offline --all-targets -- -D warnings
  cargo test --locked --offline
  cargo clippy --locked --offline --all-targets --features packaged -- -D warnings
  cargo test --locked --offline --features packaged
  unset CARGO_TARGET_DIR
  BDESK_REVISION="$(git rev-parse HEAD)" \
    RUSTFLAGS="--remap-path-prefix=$PWD=/src --remap-path-prefix=$HOME=/build --remap-path-prefix=$(realpath "$HOME")=/build" \
    cargo build --release --features packaged --offline --locked
  cargo run --example stage --offline --locked -- "$cache/rpms" "$dest"
)
```

The stager verifies and copies Node.js 22.23.4 and the Fedora Xvfb server. Node and npm are still needed on the build machine. The last line prints a directory name. The stager checks signed RPM hashes, patches a copy of the locked browser provider, runs extension tests and creates SHA256SUMS. If a file fails verification stop and investigate. A second build of the same revision refuses to replace the existing package. Reuse an intact package or move the unused failed output aside.

## First installation

Use an empty installation location. The links below refuse existing files. Check `type -a bdesk` first. If another tool owns that name, resolve the collision before continuing. ImageMagick supplies the optional launcher icon conversion.

```bash
(
  set -euo pipefail
  root="$HOME/.local/share/bdesk"
  version=$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[0].version')
  package="$root/packages/$version-$(git rev-parse HEAD | cut -c1-12)"
  (cd "$package" && sha256sum --quiet -c SHA256SUMS && bin/bdesk version)
  mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications"
  ln -sT "$package" "$root/current"
  ln -sT "$root/current/bin/bdesk" "$HOME/.local/bin/bdesk"
  ln -sT "$root/current/bdesk.desktop" "$HOME/.local/share/applications/bdesk.desktop"
  icons="$HOME/.local/share/icons/hicolor/256x256/apps"
  mkdir -p "$icons"
  if command -v magick >/dev/null && [[ ! -e $icons/bdesk.png ]]; then
    magick "$package/bdesk.png" -resize 256x256 "$icons/bdesk.png"
  fi
)
export PATH="$HOME/.local/bin:$PATH"
bdesk version
bdesk health
```

Ensure ~/.local/bin is also on the graphical session PATH. Follow [agent installation](../README.md#agent-install-instructions) to configure the desktop and Chrome.

## Create a distributable archive

Install ImageMagick. From the same clean checkout, pass the staged directory and a separate existing output folder to `bash packaging/archive.sh STAGE OUTPUT`. This gathers license files from the Rust cache and corresponding source RPMs from Fedora, then creates a tarball and SHA-256 checksum. The release script targets GNU tools on x86-64 Bazzite. Check the unpacked directory with `bash tests/distribution.sh UNPACKED_DIRECTORY` on a disposable account with KWrite installed. Use `bash tests/identity.sh STAGE/bin/bdesk` for the CLI and MCP name checks.

## Maintenance

Updates are manual. Stage and verify the next version alongside the old one. Finish tasks, release both desktops, save documents and close apps on the Agent Desktop and quit the tray and viewer. Stop only idle Bdesk units with `systemctl --user stop bdesk-v2-private.service bdesk-v2-personal.service` if running. For a downloaded upgrade, run the new install.sh after shutdown. An existing, different extension directory causes the installer to stop. Close affected browsers, preserve that directory outside the installation, repeat installation and reload the new extension in Chrome. If prompted, review new permissions before continuing. The installer refuses to overwrite unrelated commands, icons or launchers.

For a source upgrade or manual rollback, change the current symlink with `ln -sfnT "$package" "$root/current"` after setting both variables to the desired absolute paths. Verify the CLI and running revisions after checkout. Roll back the same way to the previous verified directory. Keep the unpacked browser extension synchronized on both profiles when its contents change.

To uninstall, turn off Start at login, remove the extension in each profile, remove the MCP entry and skill, exit Bdesk as above and unlink only the bdesk.desktop and bdesk-tray.desktop launchers under ~/.local/share/applications, the ~/.local/bin/bdesk command and the ~/.local/share/bdesk/current link created here. Remove the installed icon and unused packages after checking their paths. The Agent Desktop profile under ~/.local/share/bdesk-release and keyring entries are separate. Keep them unless you intend to erase that data.
