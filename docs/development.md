# Development — The Cabinet

How to build, test and release The Cabinet. The cartridge format is in
[`cartridge-format.md`](cartridge-format.md); agent-facing detail (the helper's behaviour per OS,
the opt-in tests that change a machine) is in [`AGENTS.md`](../AGENTS.md).

## 1. Prerequisites (once per machine)

Rust via the official installer (not Homebrew's keg-only `rustup`, which conflicts with the `rust`
formula), and Node/npm for the frontend and the Tauri CLI:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

npm install                      # root: Tauri CLI (@tauri-apps/cli, not a global cargo install)
npm install --prefix frontend    # frontend: React/Vite/Tailwind
```

Per-OS system dependencies (Cargo cannot fetch these):

| OS | Required |
|---|---|
| macOS | Xcode Command Line Tools |
| Windows | MSVC C++ Build Tools + WebView2 runtime (ships with Windows 10/11); NSIS only for installers |
| Linux | `libwebkit2gtk-4.1-dev`, `build-essential`, `libxdo-dev`, `libssl-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev` (`scripts/setup-linux.sh` installs them) |

Tauri does not cross-compile cleanly; each OS builds its own binary.

## 2. Run and test

| Command | What it does |
|---|---|
| `scripts/dev.sh` | Run the app (Vite on `:1420` + Rust backend) |
| `scripts/test.sh` | The local gate: frontend build, `cargo fmt --all --check`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -D warnings` |
| `scripts/build.sh` | A production bundle for this OS |
| `scripts/clean.sh` | Remove build output (`--deps` also removes `node_modules`), then run `scripts/clean.sh` in each cartridge checked out under `cartridges/` that has one |

The same gate runs on all three OSes in `.github/workflows/ci.yml`, which also installs the
privileged helper as a real service on the Linux and Windows runners and runs its tests there.

Two copies of the app can run on one machine for a loopback room: start the second with
`CABINET_INSTANCE=b` (it cannot bind the shelf listener, which a joiner does not need), and turn on
Settings → App → Developer mode to host on this computer only or join by address.

## 3. Releases

- Bump the version in `package.json`, `frontend/package.json`, `src-tauri/Cargo.toml` and
  `src-tauri/tauri.conf.json`, and add a `## <version>` section to [`CHANGELOG.md`](CHANGELOG.md)
  in the same change, written for players (CI fails until it exists;
  `scripts/release-notes.sh` prints it). Then tag `v<version>` on `main`. The section becomes the
  "What's new" part of the release page. `.github/workflows/release.yml`
  builds each OS with `tauri-action` and creates a **draft** GitHub Release; publishing it is a
  manual step.
- Each release carries the updater payloads (`.app.tar.gz`, AppImage, NSIS `-setup.exe`) and
  `latest.json`, so installed copies update themselves. The payloads are Minisign-signed with the
  updater key, which lives outside the repository (`~/.tauri/the-cabinet-updater.key` locally, and
  in GitHub Secrets for CI); a local `tauri build` needs it too.
- Cartridges are released from their own repositories (for SF3, `Tunmiseoni/the-cabinet-sf3-cartridge`),
  signed with the publisher key held in that repository's secrets.
- The macOS build is ad-hoc signed, not notarized.
- The landing page is `site/` (one static `index.html`, no build step), deployed to GitHub Pages by
  `.github/workflows/pages.yml` on every push to `main` that touches `site/`. Its download buttons
  read the latest release's assets from the GitHub API at load time and fall back to the releases
  page, so a release needs no change to the site. Open `site/index.html` in a browser to preview it.

## 4. Linux AppImage EGL workaround (temporary)

The Linux AppImage is post-processed by `scripts/patch-appimage.sh`, called by
`scripts/tauri-build.sh` (the `tauriScript` in `release.yml`) and by `scripts/build.sh`. It removes
the display-stack libraries from the built `*.AppDir` and repacks it.

- **Symptom:** on Mesa 25+ hosts the AppImage opens a blank window; `WebKitWebProcess` aborts with
  `Could not create default EGL display: EGL_BAD_PARAMETER`, and no `WEBKIT_*` flag helps.
- **Cause:** Tauri's bundler sweeps the build machine's Wayland/X11 client libraries
  (`libwayland-*`, `libxkbcommon*`, `libxcb-*`, `libXau`, `libXdmcp`) into the bundle ahead of the
  host's; the host's Mesa then fails to negotiate EGL. Upstream: tauri-apps/tauri#15976.
- **Updater:** repacking changes the AppImage's bytes, so the script re-signs it with
  `tauri signer sign` when `TAURI_SIGNING_PRIVATE_KEY` is present (CI), and drops the stale `.sig`
  otherwise.
- **Removal:** when `bundle.linux.appimage.excludeLibraries` lands upstream (PR #15662), bump
  `@tauri-apps/cli` and the `tauri` crate, add
  `"bundle": { "linux": { "appimage": { "excludeLibraries": ["libwayland-*.so*", "libxkbcommon*.so*", "libxcb-*.so*", "libXau.so*", "libXdmcp.so*"] } } }`
  to `src-tauri/tauri.conf.json`, and delete `scripts/patch-appimage.sh`. The guarded call sites
  become no-ops.

## 5. Publication rules

The repository is public. Its full history was scrubbed of real network identifiers on 2026-09-19
and the GitHub repository recreated, so no earlier objects survive. Use only the placeholders listed
in [`AGENTS.md`](../AGENTS.md) for addresses, host names and account handles; never commit secrets,
ROMs, emulator binaries, `.env*` or personal paths. Secret scanning and push protection are on.
