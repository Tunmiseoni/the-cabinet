# AGENTS.md

Guidance for agents working in this repository.

## About this project

Tooling for playing games with friends over a **Tailscale** tailnet, bypassing ISP CGNAT by keeping the traffic peer-to-peer. The app is a cross-platform Tauri v2 app named **The Cabinet** (slug `the-cabinet`; Rust backend + Vite/React/Tailwind frontend). **Since 2.0 the app knows no game: every game is a cartridge** — one signed `.cart` file with the programs that run it, per-machine settings, downloaded assets and parity checks, and any privileged capabilities (format: [`docs/cartridge-format.md`](docs/cartridge-format.md)). Friends advertise their cartridges on an always-on **shelf** listener and pull them from each other; a **room** is hosted on the same listener and pins the host's build; system changes a cartridge needs go through the **privileged helper**. SF3 (the game 1.x had built in) is the public `Tunmiseoni/the-cabinet-sf3-cartridge`. The 1.x RetroArch launcher, dev pair, ROM scan and core download were **removed at 2.0** (2026-12-02); a 1.x config is migrated once at startup (`config.rs`: the RetroArch nickname becomes the handle, the ROM folder and RetroArch path survive only as `legacyHint`, a one-time SF3 note on the shelf). Distribution: `.github/workflows/ci.yml` (3-OS gate) and `release.yml` (tag `v*` → per-OS build → draft GitHub Release with `tauri-plugin-updater` payloads and `latest.json`, Minisign-signed by a key held outside the repo in `~/.tauri/the-cabinet-updater.key` and GitHub Secrets; local `tauri build` needs it too); see [`docs/development.md`](docs/development.md). The frozen FBNeo cores ship from the SF3 repo's `cores-v1` release (this repo's old `retroarch-cores-v1` was retired 2026-12-02).

## Important: this repository is public

**`Tunmiseoni/the-cabinet` is a public GitHub repository** (since 2026-09-19, after a full-history scrub; see `docs/development.md` §5). Everything committed, including full history, is world-readable. Before writing or committing anything, check it for leaks:

- No secrets or credentials of any kind (tokens, API keys, signing/updater keys, passwords). Put those in **GitHub Secrets, never in the repo**.
- No real network identifiers: tailnet IPs/hostnames, public IPs, LAN IPs, router/admin addresses, MagicDNS names, or account handles. Use only these sanctioned placeholders:
  - Tailnet: `100.64.0.1` (this Mac), `100.64.0.2` (CachyOS peer), `100.64.0.3` (Windows peer), or the generic `100.x.x.x`
  - LAN/router: `192.0.2.1`, `192.0.2.100`, `192.0.2.101`
  - ISP private hops: `198.51.100.2`–`198.51.100.4`
  - Public/STUN (TEST-NET-3): `203.0.113.x`
  - MagicDNS suffix: `example-tailnet.ts.net`
  - Host aliases: `mac-host`, `cachyos-host`, `windows-host`
  - Account handle: `player-one` (and `me@`/`friend@`)
- No ROMs, emulator binaries, `.env*`, or local machine paths/config with personal data.
- Code and docs are fine — `sfiii3nr1` and other public MAME identifiers are kept.

Secret scanning and push protection are enabled on GitHub, so a detected secret will be blocked on push (and if one ever lands, rotate it immediately — scrubbing history is not enough). Do not change repository visibility without the user's explicit request.

## Important: the user uses speech-to-text

The user dictates prompts via speech-to-text transcription. Expect and tolerate:

- Homophones and near-miss words (e.g. "retro arc" = RetroArch, "guilty gear's Drive" = Guilty Gear Strive, "lan scripts" = LAN scripts).
- Dropped or repeated words, run-on sentences, and inconsistent casing/punctuation.
- Product names spelled differently across messages.

**Do not silently guess when a term is ambiguous.** If a mis-transcription would change the technical decision, state the interpretation you are using and ask for confirmation. Prefer confirming intent over building on a guessed meaning.

## Changes to the host machine (always ask first)

Downloads, installs, and large or long-term changes to the host machine are **allowed, but never without asking first**. This is a consent-and-awareness requirement, not a hard boundary — it is not meant to stop the work, only to make sure the user knows about it.

Ask before doing any of these:

- Downloading or installing software, toolchains, or packages (Rust, Tauri, system libraries, Homebrew/npm/cargo installs).
- Changes that persist beyond the session (services, launch agents, scheduled jobs, shell profile / `PATH` edits, mounted drives).
- Modifying files outside this repository (e.g. installed emulators, system config).
- Anything large in size, network-heavy, or slow to reverse.

State what you intend to do, why, and how to undo it, then wait for confirmation. Prefer reversible, repo-local changes; when a global change is genuinely needed, say so explicitly.

## Repository layout

- `docs/` — [`cartridge-format.md`](docs/cartridge-format.md) (the public cartridge spec), [`CHANGELOG.md`](docs/CHANGELOG.md) (player-facing notes per version, add one with every version bump), [`development.md`](docs/development.md) (build, test, release, the AppImage workaround, publication rules), and `history/` (everything before 2.0: the CGNAT investigation, the FightCade-era spec, the RetroArch/lobby spikes, the abandoned transport-driver re-scope; none of it describes the current app). The current internal design and phase plan live in the untracked `docs/private/` (never commit it).
- `frontend/` — Vite + React + TypeScript + Tailwind v4 (the UI is `frontend/src/cabinet/`; alias `@/*` -> `frontend/src/*`).
- `src-tauri/` — Rust backend (`config`, `net` (the network provider; Tailscale is the first, over the `tailscale` parsers), `contracts` (`LaunchSpec`), `beacon` (the always-on HTTP listener on the beacon port, loopback plus the tailnet address, routing the shelf and the one hosted room), `supervisor` (process trees), `tasks` (the per-session cancellable task tree), `cartridge` (the cartridge store/registry, install with assets, setup and footprint snapshot, setting detectors (`cartridge/detect.rs`: `retroarch` fills an unset setting from the usual install places, at install and before each session), publisher trust (trust on first use under a name the user picks; privileged capabilities are granted only to a trusted publisher's cartridge and re-approved only when they change), room v2 and the session runtime, and the shelf (`cartridge/shelf.rs`: every Cabinet advertises its held, non-private cartridges at `/v2/shelf` and serves them at `/v2/cart/<digest>` with resumable ranges; a fetch resumes from another holder and installs through the normal path; a trusted publisher's newer build is fetched in the background and activated when no session runs, or waits for approval when its capabilities changed; a joiner missing the room's build fetches it from the host); dev-only `cartridge_*` and `shelf_*` commands, no UI yet), `windowing`, `commands`). `src-tauri/cartridge/` is a second workspace crate, `cabinet-cartridge`: the game-free cartridge format (manifest, digest, `.cart` archive, signature check, runtime protocol types) and the `cabinet-pack` tool (`cargo run -p cabinet-cartridge --bin cabinet-pack -- pack <folder>`); it has no Tauri dependency so cartridge repositories can use it. `src-tauri/helper/` is a third workspace crate, `cabinet-helper`: the privileged helper (macOS, Linux and Windows), a privileged service (a launchd daemon on macOS, a systemd service on Linux, a LocalSystem service on Windows) that accepts a fixed menu of changes over a Unix socket owned by the installing user (on Windows a named pipe whose access list admits only SYSTEM and the installing user, without the right to open more pipe instances, and refuses remote clients; the client checks the pipe is held by the service's own process), journals each one before making it and undoes it when the caller releases it, disconnects or crashes, and at its own start. Its menu (protocol version 3) is `hosts` (a fenced block in `/etc/hosts`, or in Windows' own hosts file with its CRLF line endings and a DNS cache flush; until proven, it redirects only `cabinet-test.invalid`) and `firewall` (the macOS Application Firewall is per program, not per port, so the helper allows the cartridge's own program, which must be a regular file of the installing user inside the app's cartridge store, for the session and never removes an allowance it did not add; the declared ports are informational on macOS; on Linux it opens the declared ports in whichever of `ufw` and `firewalld` is active (neither active: no change), in `ufw` on the tailnet interface only, in `firewalld` as one runtime-only rich rule per port for source `100.64.0.0/10` in the tailnet interface's zone or else the default zone (removed by exact match), and never closes a port that was already open; on Windows each journal entry gets its own `netsh` rule named `The Cabinet <id>` for the program, its declared ports and remote `100.64.0.0/10`, and undoing the entry removes only that rule), `low_ports` (Linux: the host's service program gets the right to bind ports below 1024 for the session, as a file capability) and `trust_ca` (Linux: install-scoped, the certificate goes into the distribution's anchors folder as `the-cabinet-<id>.crt` and the store is refreshed; limited to `cabinet-test.invalid` like `hosts`); the helper re-checks every request itself. The server is split into a shared part (`server.rs`) and transports (`server/unix.rs`, `server/windows.rs`); Windows FFI helpers live in `win.rs`. Bump `protocol::VERSION` when the menu changes: an installed helper with another version is refused until it is installed again. It ships as the app package's second binary (`src/bin/cabinet-helper.rs`, bundled beside the app). On macOS it is installed as a classic launchd daemon with one administrator prompt, not through `SMAppService`, because the app is ad-hoc signed; on Linux the app copies it out of the AppImage first (root may not read inside the AppImage's mount) and installs it with one `pkexec` prompt as `com.the-cabinet.helper.service` (binary in `/usr/local/libexec/the-cabinet/`, journal in `/var/lib/com.the-cabinet.helper/`); on Windows the app runs the bundled copy with one UAC prompt (`install --sid <user SID>`), which copies itself to `C:\Program Files\The Cabinet Helper\` (never run from the user-writable `%LOCALAPPDATA%`) and registers the `com.the-cabinet.helper` service (pipe `\\.\pipe\com.the-cabinet.helper`, journal and log in `C:\ProgramData\com.the-cabinet.helper\`, created for SYSTEM and administrators only); uninstall runs from the bundled copy, since a running program cannot delete itself on Windows. `cartridge/privileged.rs` is the app side: a session applies its cartridge's capabilities through the helper only when they are granted, and is blocked when they are withheld or the helper is missing. Two capabilities do not go through the helper on macOS or Windows (on Linux both do): `low_ports` needs no change (on macOS an unprivileged program may bind ports below 1024 on the wildcard address, not on a specific one, so the service binds the wildcard; Windows has no privileged ports), and `trust_ca` cannot be done by a daemon (macOS wants an interactive authorisation for any trust change), so `cartridge/catrust.rs` does it as the user: the certificate goes into the login keychain with a user trust setting for the SSL policy, recorded in the cartridge's registry entry before it is applied, at install (one macOS prompt), and is removed at uninstall, when the grant is withdrawn or when an update changes it; on Windows the same flow puts it into the current user's Root store, where Windows asks the user itself (not the machine store, not the helper); a session is blocked until its certificate authority is trusted. `cabinet_cartridge::ca` checks the certificate at pack, at install and before trusting: a root whose critical name constraints permit exactly the declared DNS names, nothing else, and exclude every IP address. The `bottle` store is not built (a cartridge declaring it is blocked); dev-only `helper_status`/`helper_install`/`helper_uninstall` and `cartridge_trust_ca` commands, no UI yet.
- `cartridges/test/` — the test cartridge: `cartridge.toml` plus `echo-cart` (Rust, a workspace member depending on `src-tauri/cartridge` for the protocol), which implements the whole cartridge protocol. The public example cartridge; no game cartridge lives in this repo (the SF3 cartridge is the public `Tunmiseoni/the-cabinet-sf3-cartridge`, which depends on `cabinet-cartridge` from here by pinned commit).
- `scripts/` — helper scripts (`dev.sh`, `build.sh`, `test.sh`, `clean.sh`, `setup-linux.sh`, `uninstall-linux.sh`, `diagnose-linux.sh`, `tauri-build.sh`, `patch-appimage.sh`, `release-notes.sh` (prints a version's `docs/CHANGELOG.md` section for the release page; CI fails while the current version has none), `retroarch-spike.sh`, `ram-probe.py`, `ram-window.py` (1.x research tools, see `docs/history/`)).
- The Tauri app is the implementation.
- **Temporary workaround — remove when upstream lands:** `scripts/patch-appimage.sh` strips the over-bundled Wayland/X11 client libraries from the Linux AppImage to fix the `EGL_BAD_PARAMETER` blank window on Mesa 25+ hosts (tauri-apps/tauri#15976). It runs from `scripts/tauri-build.sh` (the `tauriScript` used by `release.yml`) and `scripts/build.sh`, and no-ops off Linux or when those libraries are already absent. **To remove it:** once Tauri supports `bundle.linux.appimage.excludeLibraries` (PR #15662), set that in `tauri.conf.json` and delete `scripts/patch-appimage.sh`; the guarded call sites become no-ops. Full steps are in the script header and `docs/development.md` §4.
- **Linux host-tool subprocesses:** `src-tauri/src/process.rs` strips `LD_LIBRARY_PATH`/`LD_PRELOAD` from every spawned host tool (`tailscale`, the emulator, future streamers). The AppImage's AppRun prepends its bundled libraries to `LD_LIBRARY_PATH`; leaving it set made a host tool load the bundle's glib against the system libraries and exit non-zero. Keep the strip for any new host-tool spawn. Long-running programs go through `supervisor::spawn` (built on `process::command`), which owns the process tree: its own process group on macOS/Linux, a kill-on-close Job Object on Windows; background work for a session runs as tasks in the session's `TaskTree`, not detached threads. Network identity and addresses come from `net::provider`, never from `tailscale` directly; the room beacon binds the provider's tailnet address plus `127.0.0.1`, not `0.0.0.0`.

## Environment facts (observed)

- Primary machine: Apple M1 (arm64), 8 GB RAM, macOS 26.x.
- Emulator for SF3: RetroArch (native), driven by the SF3 cartridge, which downloads the frozen FBNeo core as a cartridge asset.
- Tailnet is currently **direct, <100 ms** between peers after a router restart (earlier DERP-relay notes are stale; see amended `01`/`02`).
- Other machines: a CachyOS friend and a Windows friend, both on the tailnet.

## Conventions

- Keep documentation in `docs/`; do not create new top-level notes.
- Prefer editing existing docs over creating new ones; `docs/history/` is frozen.
- Do not add comments to code unless asked.
- Match the existing shell-script style and the docs' use of tables.
- Log through the `log` crate (`log::info!`/`warn!`/`error!`/`debug!`), which `tauri-plugin-log` routes to `app_log_dir`; do not use `eprintln!`/`println!` outside `#[cfg(test)]`.
- Lock mutexes with `sync::MutexExt::lock_or_recover` (recovers from a poisoned lock) rather than `.lock().unwrap()`.
- Shared magic values (timeouts, intervals) live in `constants.rs`; time helpers in `time.rs`.
- Fallible functions return `crate::error::Result<T>` (`CabinetError`), so `?` works across modules; convert to `String` only at the `#[tauri::command]` boundary via `crate::error::CommandResult<T>` (`CommandError` serializes its `Display`). Use `CabinetError::Message`/`From<String>` for user-facing text; `home_dir`/PATH probes live in `env.rs`.

## Environment setup

Rust via the official installer (not Homebrew's keg-only `rustup`, which conflicts with the `rust` formula):

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

Node/npm (already present via nvm) runs the Vite frontend. The Tauri CLI is a root `package.json` devDependency (`@tauri-apps/cli`), **not** a global `cargo install`.

```sh
npm install                      # root: Tauri CLI
npm install --prefix frontend    # frontend: React/Vite/Tailwind
npm run tauri dev                # Vite on :1420 + Rust backend
```

Project layout: `frontend/` (Vite + React + TS + Tailwind v4; alias `@/*` -> `frontend/src/*`; the UI is `frontend/src/cabinet/`) and `src-tauri/` (Rust backend). Per-OS system dependencies: see [`docs/development.md`](docs/development.md) §1.

## Testing

- There is no automated test suite yet.
- Frontend typecheck/build: `npm run build` (root, delegates to `frontend/`). Rust checks in `src-tauri/` cover the whole workspace: `cargo fmt --all --check`, `cargo test --workspace`, and `cargo clippy --workspace --all-targets`. The same gate runs on all three OSes in `.github/workflows/ci.yml`.
- Rust unit tests cover the Tailscale parsers, the config migration, the cartridge format, store, runtime, room and shelf, and the helper. Opt-in live tests require local hardware: `cargo test -- --ignored --nocapture` (Tailscale status/ping, macOS window placement, and the helper/certificate tests below).
- A room can be tested on one machine over loopback: run a second copy with `CABINET_INSTANCE=b` and use Settings → App → Developer mode (host on this computer only, join by address).
- The test cartridge runs end to end on loopback in `cargo test --workspace` (`the_test_cartridge_runs_end_to_end_on_loopback`), using the `echo-cart` binary that the workspace test build produces; run alone, build it first with `cargo build -p echo-cart`. On macOS and Linux that test also runs a real helper server against a temporary hosts file. On Linux, CI installs the helper as a real systemd service on the runner, runs `the_installed_helper_redirects_the_test_name_for_a_session` (hosts, low ports, firewall) with no firewall active (`CABINET_EXPECT_FIREWALL=none`), switches `ufw` on and runs it again with `the_installed_helper_trusts_a_cartridge_certificate_authority_while_it_is_installed` (a throwaway certificate authority checked with `openssl verify`) under `CABINET_EXPECT_FIREWALL=ufw`, then switches `ufw` off, installs and starts `firewalld` and runs the session test under `CABINET_EXPECT_FIREWALL=firewalld`, uninstalls the helper, and checks nothing is left; both tests change the machine, so never run them on a friend's machine without the user's OK. The opt-in `the_installed_helper_redirects_the_test_name_for_a_session` (`--ignored`, macOS) does the same against the installed helper, the real `/etc/hosts` and the real firewall app list (its store lives under the app's data folder for the run); installing the helper changes the machine, so ask first. The opt-in `the_login_keychain_trusts_a_cartridge_certificate_authority_while_it_is_installed` (`--ignored`, macOS) trusts a throwaway certificate authority limited to `cabinet-test.invalid` in the login keychain and removes it again; macOS asks for the password twice, so ask first. On Windows, CI installs the helper as a real service on the runner (twice, to cover a reinstall), runs the opt-in `the_installed_helper_*` tests (service pipe, hosts, firewall rules, and the test cartridge's whole session) and `the_user_store_trusts_a_cartridge_certificate_authority_while_it_is_installed` (a throwaway certificate authority in a separate test store of the runner's user, which does not prompt, checked with a chain engine that trusts only that store), uninstalls it, and checks no service, folder, pipe, firewall rule or hosts change is left; the same tests change the machine, so never run them on a friend's machine without the user's OK. The Windows user-store prompt itself cannot be answered on a headless runner. CI also packs the three-platform `.cart`, signed with a throwaway key, as the `test-cartridge` artifact.
- The friend kit (`src-tauri/src/kit.rs`, behind the `friend-kit` feature, run as the `friend-kit` example) checks the helper on a friend's machine through the app's own code paths: it installs the helper with the real prompt, applies the test cartridge's session changes while `echo-cart listen 987` runs and the other machine runs `friend-kit probe <address>` (it must answer during the session and not after), trusts and removes a throwaway certificate authority limited to `cabinet-test.invalid` in the real store (`ca.pem`, `inside.pem`, `outside.pem` beside the program), uninstalls the helper and writes `report.txt`. CI builds it per OS as the `friend-kit-<platform>` artifact (debug build, beside `cabinet-helper` and `echo-cart`). It changes the machine, so it is run only with the user's and the friend's OK. Windows run 2026-11-28: everything passed except "not after": Tailscale's own `Tailscale-In` rules (Domain and Private profiles, any program, any port) already admit all tailnet traffic, and Tailscale sets its adapter to Private, so the helper's firewall rule is redundant there (harmless; it matters if the adapter is Public or the network is not Tailscale) and the blocked-after check cannot pass. Before the next run (Linux, deferred), the kit needs a probe before the session as a baseline and should report Tailscale's own rules as a note, not a failure.
- For manual end-to-end tests, at least two peers must be online on the tailnet.
- Helper scripts: `scripts/test.sh` runs the full local gate (frontend build + `cargo fmt --all --check` + `cargo test --workspace` + clippy); `scripts/dev.sh` runs the app; `scripts/clean.sh` removes regenerables (`--deps`).
- `.github/workflows/smoke.yml` is a manual (`workflow_dispatch`) smoke-launch: it builds each OS with `--debug --no-bundle`, starts the app under a virtual display, and uploads a screenshot. It is not called by `ci.yml` or `release.yml`.

## Git

- The repository is **`Tunmiseoni/the-cabinet`**, **public** since 2026-09-19 (see "this repository is public" above). Its full history was scrubbed of tailnet/public/LAN addresses and account handles (see `docs/development.md` §5).
- **Distribution is GitHub Actions → GitHub Releases** (`docs/development.md` §3). Build workflows belong in `.github/workflows/`. Any signing/updater keys or tokens go in **GitHub Secrets, never in the repo**.
- Keep the scrub intact. Do not reintroduce real addresses/handles — prefer placeholders (see `docs/development.md` §5).
- When committing: commit `Cargo.lock` (this is an application, not a library); never commit `target/`, `node_modules/`, emulator binaries, ROMs, or `.env*`.
