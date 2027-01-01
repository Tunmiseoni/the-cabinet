# Cartridge format — version 1

A **cartridge** is how The Cabinet runs a game: one signed file that carries the programs that
launch and own the game, the settings each friend fills in, the files to download and check, and
the privileged changes the game needs (if any). The Cabinet itself knows no game; everything
game-specific lives in a cartridge.

This document is the format a cartridge author writes against. The format crate is
`src-tauri/cartridge` (`cabinet-cartridge`), which also holds the `cabinet-pack` tool and the runtime
protocol types; it has no Tauri dependency, so a cartridge repository can depend on it by pinned
commit. Two public cartridges exist: the test cartridge in [`cartridges/test/`](../cartridges/test/)
and the SF3 cartridge (`Tunmiseoni/the-cabinet-sf3-cartridge`).

State at 2.2: everything below is implemented except the `wasm` program kind (reserved). The
`bottle` trust store works on macOS (CrossOver) only.

## 1. The file

A cartridge is one file, `<id>-<version>.cart` (the file name is cosmetic; identity is publisher +
id, §2): a zip archive.

```
cartridge.toml          the manifest
files/...               bundled files, referenced from the manifest by relative path
cartridge.sig           Minisign signature over the content digest (signed cartridges only)
publisher.pub           the publisher's Minisign public key (signed cartridges only)
```

- **Content digest** = sha256 over the sorted list of `(path, sha256)` for every entry in the archive
  except `cartridge.sig` and `publisher.pub`. The packing tool computes it; nothing is listed by hand.
- The digest is the cartridge's **content address** on the shelf and the value rooms compare for
  parity.
- `cartridge.sig` signs the digest with the **cartridge publisher key** (separate from the app
  updater key).
- **`publisher.pub` travels with the signature** so a receiver knows which key to check and remember
  (trust on first use). Both files or neither: one without the other is rejected. The publisher's
  identity is that key; its fingerprint (first 16 hex digits of the sha256 of the key) is what the UI
  shows. A swapped key is simply a different publisher, so leaving it outside the digest weakens
  nothing.
- A cartridge is unpacked read-only into the Cabinet's store; programs never write inside it.

## 2. Top level

```toml
format      = 1                       # format version; the Cabinet refuses an unknown major
id          = "sf3"                   # a plain name, stable across versions; not unique on its own
version     = "1.0.0"                 # semver; one version = one build (§8)
title       = "Street Fighter III: 3rd Strike"
description = "FBNeo netplay with sets and rotation."
publisher_name = "player-one"         # optional, since 2.1.2: the name the signer goes by
min_cabinet = "2.0.0"                 # oldest Cabinet that understands this cartridge
platforms   = ["macos-aarch64", "macos-x86_64", "linux-x86_64", "windows-x86_64"]
```

- **Platforms are OS + arch.** Installing on an unlisted platform fails with "not available for this
  machine".
- **A cartridge's identity is `(publisher key, id)`.** The `id` is just a name: "sf3 by player-one"
  and "sf3 by friend" are two different cartridges. Updates, settings, rooms and the registry all key
  on the pair, so a cartridge can only be updated by the key that signed it.
- **The publisher is always shown** wherever a cartridge appears (shelf, install and update prompts,
  rooms, settings): the trusted display name plus the key fingerprint, or an "unknown publisher" /
  "unsigned" badge.
- **`publisher_name` is the name the signer goes by** (1-40 characters, no control characters or
  surrounding spaces). It is covered by the digest, so only the key's holder can set it. When a
  Cabinet meets an untrusted key whose cartridge has one, it offers to trust the key under that name
  in one step instead of asking the player for a name (the player can rename it in Settings). The
  Cabinet also remembers the name each trusted key goes by, from that key's installed cartridges, so
  a rename never frees it. A name belongs to one key: if another trusted key already has it, as the
  player's name for it or as the name it goes by (ignoring case), the cartridge is shown as claiming
  that name with a different key and the player names it themselves. Unsigned cartridges'
  `publisher_name` is ignored. Cabinets before 2.1.2 refuse the field, so a cartridge that sets it
  needs `min_cabinet = "2.1.2"`.

## 3. `[room]`

```toml
[room]
max_members = 8          # the Cabinet refuses joins beyond this
late_join   = "always"   # "never" | "always" | "ask" (the session program answers a join.request)
```

When the host leaves, closes or stops answering, the room passes to the member who has been in it
longest among those whose Cabinet can host it (`RoomMember.host_port`, the port it would open the
room on; absent before 2.4 and when its helper or tailnet would not let it host). That member opens
a new room with the same build on its own Cabinet and everyone else joins it without being asked;
a member who cannot reach that host within 20 seconds tries the next one in the same order. Since
2.6 a running game survives this when the cartridge has no `[lifecycle.service]`: every member's
session program keeps running (it gets `room.changed` with the new room's members, and keeps the
`role` and `host` of its `session.start`), the new room is running from the start, and members of
the old room are let in whatever `late_join` says. A cartridge with a service, which left with the
old host, does not survive it: every member's programs get `stop` with `handover: true`, and the
room starts again from gathering under the new host, whose programs later get `session.start` with
`role: "host"`.
Add-ons the room needed stay needed if the new host uses them. Rooms whose members are all on
Cabinets before 2.4 still close with their host.

### 3.1 `[look]` (optional)

How the Cabinet draws the cartridge: its label on the shelf and the backdrop, and the marquee while
it is picked or in a room. No styling code; a room style is one of the styles built into the Cabinet.

```toml
[look]
label      = ["#e2553b", "#ffb02e"]   # label stripe and accent, #rrggbb
marquee    = ["#ff4d3a", "#ff9a3a"]   # optional; marquee glow, defaults to the label colours
room_style = "versus"                 # optional; a built-in room style, unknown names fall back to the plain cabinet
```

Without `[look]` the colours come from the cartridge id. The shelf advertises `look` with each build;
a cartridge from an untrusted publisher is drawn amber whatever its look says.

## 4. `[[settings]]` — what each friend fills in

Per-machine values the cartridge cannot know. Rendered in the cartridge's settings screen, stored per
machine **per cartridge (publisher + id)** (they carry across versions), never shared. A new version
that adds a `required` setting asks for it before the first launch.

```toml
[[settings]]
key      = "rom_dir"
label    = "ROM folder"
type     = "dir"         # dir | file | string | bool | choice (with options = [...])
required = true

[[settings]]
key    = "retroarch"
label  = "RetroArch"
type   = "file"
detect = "retroarch"     # optional built-in detector
```

A detector fills an unset setting from the usual install places, at install and before each
session. Built-in detectors: `retroarch`. New ones are added to the Cabinet with the cartridge that
needs them.

## 5. Programs and lifecycle

### 5.1 `[programs.<name>]`

```toml
[programs.controller]
kind = "native"                          # "wasm" is reserved
args = []

[programs.controller.run]
macos-aarch64  = "files/macos-aarch64/sf3-cart"
macos-x86_64   = "files/macos-x86_64/sf3-cart"
linux-x86_64   = "files/linux-x86_64/sf3-cart"
windows-x86_64 = "files/windows-x86_64/sf3-cart.exe"
```

The Cabinet supervises every running program and kills its **whole process tree** on stop or crash
(process group on macOS/Linux, Job Object on Windows).

### 5.2 `[lifecycle]`

```toml
[lifecycle.setup]               # once after install or update; failure fails the install
program = "controller"
args    = ["setup"]

[lifecycle.session]             # every member, for the room's lifetime: launches and owns the game
program = "controller"

[lifecycle.service]             # optional shared service: runs on the room host only, before members' sessions
program = "server"

[lifecycle.uninstall]           # optional, runs before the footprint restore
program = "controller"
args    = ["uninstall"]
```

On `stop`, a program gets **5 seconds** to exit before its tree is killed.

## 6. Assets and checks

### 6.1 `[[assets]]`

Bundled (`file`) or downloaded (`download`, per platform, hash-verified). Downloads land in
`${data}/assets/<id>` and are verified before `setup`; a mismatch fails the install.

```toml
[[assets]]
id = "fbneo-core"
[assets.download.macos-aarch64]
url    = "https://github.com/<owner>/<repo>/releases/download/cores-v1/fbneo_libretro.dylib"
sha256 = "<hex>"
[assets.download.windows-x86_64]
url    = "https://github.com/<owner>/<repo>/releases/download/cores-v1/fbneo_libretro.dll"
sha256 = "<hex>"

[[assets]]
id   = "ca-cert"
file = "files/ca/constrained-ca.pem"
```

### 6.2 `[[checks]]` — content parity

Run by the Cabinet before every session; a failure blocks the launch with `message`.

```toml
[[checks]]
label   = "SF3 ROM"
path    = "${setting:rom_dir}/sfiii3nr1.zip"
sha256  = "4ed142c90fc1a4632d20600d2f5b46caac813422caab62cce3fa9f85ee5cc4dc"
message = "Your sfiii3nr1.zip differs from the group's."

[[checks]]
label  = "FBNeo core"
path   = "${asset:fbneo-core}"
sha256 = "<hex>"
```

### 6.3 `[[addons]]` — add-on slots

A cartridge may take **add-ons**: signed packages of data files (a costume or audio mod, a ROM
patch) that anyone can make for it. A slot names one kind of add-on and the file extensions it
takes; the cartridge's own programs decide what to do with the files. Program and script
extensions (`exe`, `dll`, `so`, `dylib`, `sh`, `lua`, `js`, …) are refused. A cartridge with slots
needs `min_cabinet = "2.2.0"` or later.

```toml
[[addons]]
slot       = "paks"
label      = "Pak mods (costumes, audio)"
extensions = ["pak", "sig", "utoc", "ucas"]
scan       = "${setting:game_dir}/RED/Content/Paks/~mods"   # optional
install    = "${setting:game_dir}/RED/Content/Paks/~mods"   # optional, with `process`
process    = ["GGST-Win64-Shipping.exe"]                     # the game's program file names
```

`install` (optional, since 2.4) names the folder where the Cabinet itself puts the add-ons a player
**keeps in the game**, a per-add-on switch, so they also load when the game is started outside The
Cabinet. Like `scan` it starts with a `${setting:...}` folder, and it needs `process`: the game's
program file names (no paths); a cartridge using them needs `min_cabinet = "2.4.0"`. Kept add-ons are changed only while none of those programs runs
(matched by file name in any running program's command line, so a Windows game under CrossOver or
Proton counts) and no Cabinet session of the cartridge is running; otherwise the change is refused
with "Close the game first". Each kept add-on goes to `<install>/~cabinet-kept/<nn>-<id>/`, numbered
in the player's load order. The Cabinet records every file it puts there with its SHA-256 (in
`kept.json` in its data folder, written before the files are copied) and takes out exactly those
files when the add-on is no longer kept, is switched off or removed, when the cartridge is
uninstalled, or before putting a newer build in; a file that changed since is left in place and
named. Files it did not put there are never touched. Add-ons added from the game's own mods folder
are in the game already and cannot be kept. In a session, kept add-ons carry `kept: true` (§9) and
the program does not place them again. Before each session and at startup, the Cabinet brings the
folder in line with the kept add-ons when the game is closed.

`scan` (optional) names the folder where the game's own mods already live, starting with a
`${setting:...}` folder (only setting variables are allowed). The Cabinet lists what it finds there
under the cartridge's add-ons (**Find in game folder**): each subfolder is one mod, and loose files
at the top are grouped by their name before the extension; only files with the slot's extensions
are taken, and folders whose name starts with `~` or `.` are skipped (a cartridge's own session
folder belongs there). **Add** packs the mod as an unsigned add-on for this cartridge, titled with
the folder's name, version `1.0.0`, with an id made of the name and a short hash of the files (so
the same mod imported on two machines is the same add-on), and switches it on. The game folder is
not changed. The add-on remembers the folder it came from: when that folder's files change, the
list shows **Update**, which packs them as the next patch version under the same id (keeping its
on/off and sharing choices); unchanged files add nothing.

Each held add-on records where it came from (a file, the game's mods folder, or a room member),
the versions it replaced (the record only; their files are removed), and when a session last used
it. Add-ons fetched from a room that are switched off and unused for 30 days can be cleaned up in
one step; add-ons the player added themselves are never cleaned up.

An add-on is one file, `<id>-<version>.addon`: the same zip envelope as a cartridge (content
digest, `cartridge.sig` + `publisher.pub`), with `addon.toml` in place of `cartridge.toml` and its
payload under `files/`:

```toml
format  = 1
id      = "goth-ky"
version = "1.0.0"
title   = "Goth Ky"
description = "Black-and-silver Ky."          # optional
slot    = "paks"
target  = { publisher = "<fingerprint>", id = "ggst" }   # or publisher = "unsigned"
```

- An add-on has no programs, capabilities, settings or lifecycle, and every file must carry a
  data extension; `cabinet-pack pack-addon` and the Cabinet both check this.
- It installs only when its target cartridge is installed and that cartridge's active build
  declares the slot, and only if every file carries one of the slot's extensions.
- Its identity is `(publisher key, id)`; a newer build replaces the held one and keeps its on/off
  and sharing choices. Add-ons from unknown publishers and unsigned add-ons install too, with the
  publisher badge shown: they are data, and they are in the game only during sessions.
- **Switched on** add-ons go into the player's own sessions and are offered to the room; any
  member's offer can be used for that session by the others (§9). Nobody is made to use one.
  Offers with the same `files` digest are the same mod packed twice (say, imported from
  differently named folders): the room lists them once, a player holding one uses it, and a
  download takes either from whichever member holds one.
- A download from the room goes to the member whose Cabinet answers fastest, measured again before
  every request, and resumes with byte ranges after any drop. While nobody answers it waits; the
  part is kept (also across restarts) until it completes, is cancelled and resumed, or fails its
  digest check.
- Each member's Cabinet version travels with them (`Joiner.app`, `RoomMember.app`; absent before
  2.3), so the room can say who is on another version.
- Each member also tells the room which add-ons they are using now (`RoomMember.using`, each a
  `digest` and `files` digest). The host can mark offered add-ons as **needed**
  (`Room.required`); the host's start is refused while any member is not using one of them (the
  same build or the same files), naming who lacks what. A member already in a running game who
  lacks one is not removed.
- The player orders their add-ons (Settings, or ↑/↓ in the room for the current session); the
  Cabinet lists the files two add-ons in the same slot both carry, as a warning.

## 7. Capabilities and footprint

### 7.1 `[capabilities]` — the privileged menu

Performed by the Cabinet's privileged helper (or, for certificate trust on macOS and Windows, by the
app as the user), never by the cartridge. **Granted only to a trusted publisher's cartridge.** Shown
at install; **re-approved only when they change** between versions. Every applied change is
journaled and undone at its scope's end, and at helper startup after a crash.

```toml
[capabilities]
low_ports = [80, 443]                  # the service may bind these (Linux: granted by the helper)

[capabilities.hosts]
names  = ["api.example-game.net", "message.example-game.net"]
target = "service"                     # only allowed value: the room's service address (127.0.0.1 on the host)
scope  = "session"                     # applied on session start, removed on stop

[capabilities.trust_ca]
asset           = "ca-cert"
permitted_names = ["example-game.net"] # must equal the cert's name constraints; public suffixes rejected
scope           = "install"
stores          = ["system", "bottle"] # "bottle" needs bottle_setting
bottle_setting  = "bottle"             # a dir setting: the CrossOver bottle the game runs in

[capabilities.firewall]
scope    = "session"
inbound  = [{ proto = "tcp", port = 55435 }]               # the cartridge's own programs, these ports
programs = ["${setting:game_dir}/Binaries/Win64/Game.exe"]  # other programs (the game): any port
```

- `trust_ca` accepts only a root certificate whose critical name constraints permit exactly the
  declared DNS names and exclude every IP address; this is checked at pack, at install and before
  trusting.
- **Names and outside programs are approved by an administrator.** The helper redirects
  (`hosts`) and trusts certificate authorities for (`trust_ca`, Linux) only its test name
  `cabinet-test.invalid` plus the names approved when it was installed, and it allows a firewall
  `programs` entry only when that exact program was approved too. Installing the helper (one
  administrator prompt, which lists them per cartridge) approves the names and programs of every
  granted cartridge from a trusted publisher; a cartridge granted later needs the helper installed
  again. **Approvals belong to the cartridge (publisher + id) that declared them:** a name or
  program approved for one cartridge is refused to every other, so another cartridge cannot borrow
  a game's server names. Any program running as the user can talk to the helper, so the list
  cannot be widened without the administrator.
- `firewall.programs` are paths that start with a setting (the game's own executable). Each gets a
  session rule for any port from tailnet addresses (`100.64.0.0/10`) only. On macOS they are left
  to the system's own prompt (the game runs under CrossOver's wine, not as this program); on
  Linux they are not applied yet. `inbound` may be empty when `programs` is set.
- The `bottle` store (macOS) adds the certificate to the CrossOver bottle named by
  `bottle_setting`, as the user, with CrossOver's own `wine reg` (the bottle's
  `HKLM\Software\Microsoft\SystemCertificates\Root`), before each session; it is removed at
  uninstall. On Windows the `system` store is used and `bottle` is ignored.
- How each capability is applied per OS (the Application Firewall on macOS, `ufw`/`firewalld` on
  Linux, `netsh` rules on Windows, and so on) is described in [`AGENTS.md`](../AGENTS.md).
- There are no unprivileged declarations (`listen`, `connect`): native programs can't be held to
  them.

### 7.2 `[[touches]]` — the declared footprint

Snapshotted before `setup`, restored on uninstall. `${data}` is always removed and never needs
declaring.

```toml
[[touches]]
path = "${setting:game_dir}/config.ini"

[[touches]]
registry  = 'HKCU\Software\Example'
platforms = ["windows-x86_64"]
```

### 7.3 Variables

| Variable | Value |
|---|---|
| `${cartridge}` | the read-only unpacked cartridge |
| `${data}` | per-machine writable dir, `<app data>/cartridges/<publisher fingerprint>/<id>/` (shared by all versions) |
| `${setting:<key>}` | a user setting |
| `${asset:<id>}` | an asset's local path |
| `${platform}` | e.g. `macos-aarch64` |

Usable in `args`, `checks.path`, `touches.path`. No shell expansion; no other variables.

## 8. Versions (Cabinet side, not in the manifest)

The Cabinet keeps a **registry** per cartridge (publisher key + id):

| Field | Meaning |
|---|---|
| `versions` | held builds: `{version, digest, fetched_at, last_used_by_room_at}` |
| `active` | the digest that runs when you host |
| `pinned` | optional digest that stays active regardless of updates |
| `publisher` | trusted key + display name |
| `approved_capabilities` | the capability set last approved (compared on update) |
| `private` | "keep private": not advertised on the shelf |
| `settings` | the user's values |

Rules:

1. **Updates.** A higher `version` of the same cartridge from a trusted publisher, seen on a friend's
   shelf, is fetched in the background and activated when no session is running (unless pinned).
   It waits for approval only if its `capabilities` differ from `approved_capabilities`. Unsigned or
   unknown-publisher cartridges never update by themselves.
2. **Rooms pin the version.** A room advertises `publisher + id + digest`; joining uses exactly that
   build, fetched from the host if missing, even if older. Only a trusted publisher's build is
   fetched and installed by joining; an unsigned or unknown-publisher build opens the add screen
   first (who signed it, what it can do), since installing it means running its programs.
3. **Retention.** Keep `active`, the previous version, `pinned`, and any version a room used in the
   last 30 days.
4. **One version = one build.** A second digest under an already-seen `(id, version)` from the same
   publisher is rejected and flagged.
5. **Old builds are allowed** when a room needs them.
6. **The shelf** advertises every held, non-private `{id, version, digest, publisher}` at
   `GET /v2/shelf` and serves the file at `GET /v2/cart/<digest>` with byte ranges. A private
   cartridge is still served to members of a room that uses it. Add-ons are not on the shelf: a
   member's switched-on, non-private add-ons are offered in the room (`RoomMember.addons`, each
   with its `digest`, the `files` digest of its `files/` entries alone, the `package` size of
   the `.addon` file, and the member's shelf `port`) and served at `GET /v2/addon/<digest>` only while that room runs and only to its
   members' addresses.

## 9. Runtime protocol (stdin/stdout, JSON lines)

Not part of the manifest; every `session` and `service` program implements it. The types are in
`cabinet_cartridge::protocol`; the test cartridge's `echo-cart` implements all of it.

**Cabinet → program (stdin):**

| `type` | Payload |
|---|---|
| `session.start` | `{ role: "host"\|"member", self: {id,name}, host: <member id>, members: [{id,name,address}], service: {address}?, settings: {...}, paths: {cartridge,data}, platform, addons?: [addon] }`, always the first line |
| `room.changed` | `{ members: [...] }` |
| `member.state` | `{ member_id, state }`: another member's published state (opaque) |
| `join.request` | `{ member }`, only with `late_join = "ask"` |
| `addons.changed` | `{ addons: [addon] }`: the session's add-ons changed (the player used or dropped one); only to cartridges that declare slots |
| `action` | `{ id }`: the user pressed a cartridge button |
| `stop` | `{ handover?: true }`: exit within the grace period; `handover` (since 2.5) is set only when the room is passing to a new host, so the player has not left and the game may start again soon (a cartridge can keep what it opened, such as a launcher, running) |

**Program → Cabinet (stdout):**

| `type` | Payload |
|---|---|
| `ready` | `{}`: the game or service is up |
| `state` | `{ public: {...}, ui: [widgets] }`: `public` is relayed to other members as `member.state`; `ui` is drawn locally |
| `join.answer` | `{ member_id, allow, reason? }` |
| `error` | `{ message, fatal }` |
| `log` | `{ level, message }`, into the session log |

An `addon` is `{ publisher, id, title, version, digest, slot, path, kept? }`, where `path` is the
read-only folder holding the add-on's `files/` content; the program copies what it needs and
removes it again when the session ends. The list is in the player's load order, first to last: a
program applies the add-ons in that order, so where two carry the same file the later one wins
(for a game that loads mods by name, the program names its copies so they sort in list order).
`kept: true` means the Cabinet already put the add-on in the slot's `install` folder, so the program
leaves it alone.

Non-JSON stdout lines are logged at `info`; stderr is always logged. Member ids are the network
provider's node ids (+ an instance suffix on a shared machine).

**Widget vocabulary v1** (in `ui`): `seats {slots: [{label, occupant?}]}`, `score {left, right, label}`,
`queue {names: []}`, `prompt {text, target?}`, `text {value}`, `button {id, label}`.

## 10. Packing and signing

```sh
cd src-tauri
cargo run -p cabinet-cartridge --bin cabinet-pack -- pack <folder> [--out <file.cart>] [--key <secret.key>]
```

`cabinet-pack pack-addon <folder> [--out <file.addon>] [--key <secret.key>]` packs an add-on
(`inspect-addon` shows one).

`cabinet-pack` validates the manifest, checks every referenced file and certificate, computes the
digest and writes the `.cart`; with `--key` (a Minisign secret key) it also writes `cartridge.sig` and
`publisher.pub`. Keep the publisher key outside the repository (in GitHub Secrets for CI). A friend
installs a `.cart` with "Add from file", or pulls it from another friend's shelf.

## 11. Examples

### 11.1 Test cartridge (in this repository)

```toml
format      = 1
id          = "test"
version     = "0.1.0"
title       = "Test cartridge"
description = "Exercises the whole cartridge contract: service, session, widgets, settings, footprint."
min_cabinet = "2.0.0"
platforms   = ["macos-aarch64", "linux-x86_64", "windows-x86_64"]

[room]
max_members = 4
late_join   = "always"

[look]
label   = ["#3d8bd4", "#7fd3ff"]
marquee = ["#3ee8ff", "#1b6dd8"]

[programs.echo.run]
macos-aarch64  = "files/macos-aarch64/echo-cart"
linux-x86_64   = "files/linux-x86_64/echo-cart"
windows-x86_64 = "files/windows-x86_64/echo-cart.exe"

[lifecycle.setup]
program = "echo"
args    = ["setup", "${setting:scratch_dir}/touch-test.txt"]

[lifecycle.session]
program = "echo"

[lifecycle.service]
program = "echo"
args    = ["--service", "--bind", "987"]

[lifecycle.uninstall]
program = "echo"
args    = ["uninstall"]

[capabilities]
low_ports = [987]

[capabilities.hosts]
names  = ["cabinet-test.invalid"]
target = "service"
scope  = "session"

[capabilities.firewall]
scope   = "session"
inbound = [{ proto = "tcp", port = 987 }]

[[touches]]
path = "${setting:scratch_dir}/touch-test.txt"

[[settings]]
key      = "scratch_dir"
label    = "Scratch folder"
type     = "dir"
required = true
```

This is [`cartridges/test/cartridge.toml`](../cartridges/test/cartridge.toml). It exercises the
service on the host binding a low port, a room-scoped hosts entry (on an `.invalid` name), the
firewall, setup and uninstall, footprint snapshot/restore, the full event protocol and settings.

### 11.2 SF3

`programs.controller` = `sf3-cart`; settings `rom_dir`, `retroarch` (detected) and the room options;
asset = the frozen FBNeo core download; checks = ROM + core hashes; no `service`, no capabilities;
`late_join = "always"` (joiners queue as spectators). Seats, score, queue and the coin prompt go out
as `state.ui`; rotation goes out as `state.public`, read by joiners as `member.state`.
