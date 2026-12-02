# The Cabinet

A cross-platform desktop app for playing games with friends over a **Tailscale** tailnet. Traffic
stays peer-to-peer on the tailnet, so it gets past ISP CGNAT with no port forwarding and no paid VPN.

The Cabinet itself knows no game. Each game is a **cartridge**: one signed file holding the programs
that launch and run it, the settings each friend fills in, the files it downloads and checks, and any
system changes it needs. Friends see each other's cartridges on their **shelves**, pull them
peer-to-peer, and open **rooms** to play together.

## What it does (2.0)

- **Shelf and friends.** Your cartridges, your friends' shelves, who is online and how good the
  connection is (round-trip time, direct or relayed). A friend's open room shows on their shelf;
  joining is one press.
- **Cartridges.** Add one from a file or a friend's shelf. Each shows its publisher; the first time
  you see a publisher you choose whether to trust it. Updates from a trusted publisher arrive in the
  background and switch over when nothing is running; an update that asks for new system changes
  waits for your OK.
- **Rooms.** The host's build is the room's build; a joiner who lacks it fetches it from the host.
  The cartridge draws the room (seats, score, queue, prompts, buttons).
- **Privileged helper.** For cartridges that need system changes (a hosts entry, a firewall
  allowance, a low port, a trusted certificate), a small helper service makes them for the session
  only and undoes them afterwards, even after a crash. Only a trusted publisher's cartridge gets them.
- **Cabinet mode** (opt-in, not yet on macOS): places the game window inside the app's frame.
- Keyboard, gamepad and mouse all drive the app.

Street Fighter III: 3rd Strike, the game 1.x had built in, is now the SF3 cartridge
([`Tunmiseoni/the-cabinet-sf3-cartridge`](https://github.com/Tunmiseoni/the-cabinet-sf3-cartridge)).
Updating from 1.x keeps your name and app settings; a note on the shelf points you to SF3. 1.x and
2.0 cannot share a room, so the group updates together.

## Download

Installers are published to [GitHub Releases](https://github.com/Tunmiseoni/the-cabinet/releases): a
`.dmg` for Apple Silicon macOS, a `-setup.exe` (NSIS) for Windows, and `.AppImage`/`.deb` for Linux.
No GitHub account is needed. Installed copies update themselves.

The builds are **not notarized**:

- **macOS**: the app is ad-hoc signed, but Apple has not notarized it. A freshly downloaded copy
  shows **"unidentified developer"**: right-click the app and choose **Open**, or go to System
  Settings → Privacy & Security → **Open Anyway**. If you see "damaged and can't be opened", run
  `xattr -cr "/Applications/The Cabinet.app"` and open it again.
- **Windows**: SmartScreen may warn; choose **More info → Run anyway**.

## Build from source

See [`docs/development.md`](docs/development.md) for prerequisites, the test gate and releases. In
short:

```sh
npm install && npm install --prefix frontend
scripts/dev.sh        # run
scripts/test.sh       # the full local gate
```

### Linux — build from source

Tauri does not cross-compile cleanly, so build on the Linux machine. The helper
script installs the Tauri system dependencies, the Rust toolchain, and JS deps,
then builds:

```sh
git clone https://github.com/Tunmiseoni/the-cabinet.git && cd the-cabinet   # or copy the folder over
./scripts/setup-linux.sh                 # deps + production bundle
./scripts/setup-linux.sh --dev           # deps + run in dev mode
```

The bundle is written under `src-tauri/target/release/bundle/`. Ensure Tailscale
is running.

Host tools are spawned with the AppImage's bundled `LD_LIBRARY_PATH` stripped, so
they load the system libraries rather than the bundle's copies.

Bundling applies a Linux-only post-build step: `scripts/patch-appimage.sh`
strips over-bundled Wayland/X11 libraries that break EGL on Mesa 25+ hosts
(`EGL_BAD_PARAMETER`) and repacks the AppImage. It is a no-op once upstream Tauri
excludes those libraries; the removal steps live in the script's header and in
[`docs/development.md`](docs/development.md) §4.

If the window opens blank/white, the app disables the WebKitGTK DMA-BUF
renderer automatically. If it still fails, run it from a terminal to see the
error and try the compositing fallback:

```sh
WEBKIT_DISABLE_COMPOSITING_MODE=1 ./The.Cabinet_*_amd64.AppImage
```

If you would rather not diagnose it by hand, run the one-shot script — it tries
each workaround and writes a single report to send back:

```sh
curl -fsSLO https://raw.githubusercontent.com/Tunmiseoni/the-cabinet/main/scripts/diagnose-linux.sh
bash diagnose-linux.sh
```

The report is written to the directory you run the command from (`the-cabinet-report.txt`,
plus `the-cabinet-report-shots/` if a screenshot tool is available), and the exact
path is printed at the end.

A second, distinct blank-window cause is the AppImage bundler sweeping the build
machine's Wayland/X11 stack into the bundle. On Mesa 25+ systems (for example
CachyOS) `WebKitWebProcess` then aborts with
`Could not create default EGL display: EGL_BAD_PARAMETER` before any window
appears, and no `WEBKIT_*` flag helps. The script tests the fix for this too
(running the bundled app with those libraries removed). Upstream: tauri
[#15976](https://github.com/tauri-apps/tauri/issues/15976).

#### Switching a Linux source build to a release

Once released installers are available, the source build's toolchain is no
longer needed. `scripts/uninstall-linux.sh` removes only what the build
installed (it reconstructs that from `/var/log/pacman.log`, and leaves Rust
alone if it predates the run).

```sh
curl -fsSLO https://raw.githubusercontent.com/Tunmiseoni/the-cabinet/main/scripts/uninstall-linux.sh
bash uninstall-linux.sh              # dry run: report what would go
bash uninstall-linux.sh --apply      # remove repo dir, added deps, Rust
bash uninstall-linux.sh --apply --install-appimage   # ...and install the release
```

If the repo directory is already gone, the script cannot infer when the build
ran; pass `--since <when>` (an ISObasic timestamp such as
`2026-09-19T03:00:00+0100`) so it will remove the Rust toolchain too, or
`--keep-rust` to leave Rust in place. Re-runs are safe: packages that are
already gone are skipped.

On Arch/CachyOS the release `.deb` does not apply — use the `.AppImage`. If
FUSE2 is missing, install `fuse2` or run the AppImage with
`--appimage-extract-and-run`.

## Repository layout

```
the-cabinet/
├─ frontend/            Vite + React + TypeScript + Tailwind (the cabinet UI)
├─ src-tauri/           Rust backend (Tauri v2): shelf, rooms, cartridge runtime, helper client
│  ├─ cartridge/        cabinet-cartridge: the cartridge format, cabinet-pack, the runtime protocol
│  └─ helper/           cabinet-helper: the privileged helper service
├─ cartridges/test/     the test cartridge (echo-cart), the public example
├─ scripts/             build, test and Linux helper scripts
└─ docs/                cartridge format, development, and history/
```

## Notes

- The repository is **public**. Its full history was scrubbed of network addresses and account
  handles on 2026-09-19, so the docs use placeholders.
- Never commit `target/`, `node_modules/`, emulator binaries, ROMs, or `.env*`.
