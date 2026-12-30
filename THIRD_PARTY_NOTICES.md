# Third-party software

The MIT license covers original Bdesk contributions. Dependencies, upstream code in patches and third-party assets keep their own licenses. See Cargo.lock and the two package-lock.json files for the exact build inputs.

- **Microsoft Playwright and Playwright MCP**. Apache 2.0. Bdesk changes extension identification, tab selection, discovery, reconnect handling and provider routing. The original [license](extension/upstream/LICENSE) and [notice](extension/upstream/NOTICE) accompany the patches. The build copies them into the extension and includes a change notice. See extension/sources.sha256 and packaging/inputs.sh for the upstream revision.
- **React, React DOM and Scheduler**. MIT. The extension build includes their licenses. esbuild is a build tool.
- **Slint 1.19.1**. Bdesk uses the [Slint Royalty-Free 2.0 desktop application license](https://www.slint.dev/legal/royalty-free/). The viewer integrates the software and exposes no Slint development API.
- **Openbox and Openbox libraries**. GPL-2.0-or-later, separate programs and libraries from Fedora. Their COPYING files are included in the native tree. **Imlib2** uses the Imlib2 license. Its COPYING file is also included. Preserve notices and provide corresponding sources for the GPL components when redistributing binaries.
- **Node.js 22.23.4**. The Linux x64 runtime ships with its upstream LICENSE-node file, including constituent licenses. npm is a build tool only.
- **Xvfb**. Fedora xorg-x11-server, MIT and GPL-2.0-only components. See native/usr/share/doc/xorg-x11-server-common/COPYING in the package. The distribution includes source RPMs for the bundled Fedora software under sources and Rust attribution under licenses. The source RPMs contain the upstream sources, Fedora patches and build instructions.
- **System software**. Chrome, desktop services, system fonts and applications are supplied separately by the user. Chrome and Google account services are not part of this project.

Inspect resolved Rust licenses with `cargo metadata --locked --format-version 1 | jq -r '.packages[] | [.name,.version,.license] | @tsv'`. Review the licenses of the actual distributed build before repackaging.
