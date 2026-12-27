# Changelog — The Cabinet

What changed in each version, written for players. The release workflow puts a version's section on
its GitHub Release page, and CI fails while the version in `src-tauri/tauri.conf.json` has no section
here, so add the entry in the same change as the version bump.

## 2.5.0 — 2026-12-27

- **Cartridges on your desktop.** Switch on Settings → App → **Put cartridges on the desktop** and every cartridge on your shelf gets a desktop shortcut. Opening one brings up The Cabinet with that game picked on the shelf, and if a friend has a room open for it you join straight away. Shortcuts come and go as you add and remove cartridges, and switching the setting off takes them all away again. The Cabinet only touches the shortcuts it made: one you rename, change or delete yourself is left alone.
- Opening The Cabinet while it is already running brings the open window forward instead of starting a second copy.
- When a room passes to a new host, a cartridge can now keep what it opened for the game running (a launcher, a CrossOver bottle), so the next match starts faster. Cartridges have to support it.

## 2.4.0 — 2026-12-24

- **The room outlives its host.** When the host leaves, quits or drops off the tailnet, the room is not closed any more: whoever has been in the room longest becomes the new host, and everyone else moves over to their room on their own. A game in progress stops, and the new host presses Start when everyone is back. If the host simply vanishes, this takes up to about half a minute. It needs everyone on The Cabinet 2.4; someone who couldn't host (no tailnet address, or their helper is missing) is skipped.
- A host whose room will carry on sees **Leave room** instead of **Close room**.
- **Keep a mod in the game.** For games that support it, each mod in Settings → Cartridges → *the game* → Add-ons has a **Keep in the game** switch. A kept mod stays in the game's mods folder, so it also loads when you start the game yourself (from Steam, say), not only during Cabinet sessions. The Cabinet keeps track of every file it put there: switching it off, removing the mod or removing the cartridge takes out exactly those files, and an update swaps them for the new version. Your own mods in that folder are never touched. Mods you got from a friend's room can be kept too. The game has to be closed while you change a kept mod.

## 2.3.0 — 2026-12-22

- **Mod downloads pick up where they stopped.** If the connection drops, Tailscale goes off or you quit The Cabinet, the part already downloaded is kept and the download carries on from there next time. Big mods and cartridges are no longer cut off after 10 minutes.
- **Downloads come from the fastest friend.** When several people in the room have the mod, The Cabinet downloads from whoever answers quickest and moves on to someone else if they drop out. If nobody can be reached it waits, and you can cancel at any time.
- **Mods are shared only with your room.** Mods no longer appear on your shelf; your Cabinet sends them only to the people in your current room. "Share it" is now **Offer to my room**.
- **No more duplicate mods.** The same mod offered by two people, even from differently named folders, shows once in the room, and if you already have the same files nothing is downloaded.
- **Your mod library.** Settings → Cartridges → Add-ons shows where each mod came from, which version it replaced and when you last used it. When a mod in your game's mods folder changes, **Update** makes it the next version of the same mod instead of a second copy. Partly downloaded mods can be discarded, and **Clean up** removes mods you got from rooms that have been off and unused for 30 days (only when you press it).
- **Get the room's mods before the match.** **Get all** downloads every mod offered in the room, one after another, with progress shown on each.
- **Mods the room needs.** The host can mark mods as **Needed**; the room shows who is still missing them, and the game can't be started until everyone has them.
- **Load order and conflicts.** Put your mods in the order they should load (↑/↓), and The Cabinet warns when two mods carry the same file; the lower one wins.
- When someone in the room is on another version of The Cabinet, the room says so.

## 2.2.0 — 2026-12-12

- **Add-ons.** A cartridge can now take add-ons: small packages of files (for example a costume or audio mod) that anyone can make for it. Add one under Settings → Cartridges → *the game* → Add-ons, switch it on or off, or get one from a friend's shelf. Add-ons hold files only, never programs, and each cartridge only takes the kinds of files it lists. An add-on belongs to one cartridge: two cartridges for the same game (say, from different publishers) each have their own.
- **Add-ons in rooms.** The add-ons you have switched on are offered to everyone in your room, whether you host or join. Each friend sees "*name* offers *add-on*" and presses **Use** to fetch it and put it in their game for that session, or **Stop using** to take it out again. Nobody is forced to use one.
- Add-ons are in the game only while you play through The Cabinet; outside it the game runs as usual.
- **Mods you already have.** A cartridge can point at the game's own mods folder: **Find in game folder** lists the mods there, and **Add** makes one an add-on in a click, ready to offer to your room. Your mods folder is left as it is.

## 2.1.2 — 2026-12-10

- **Fixed:** adding a friend's cartridge from a publisher you trust failed with "needs these settings first" or "approve them to install it" when the game needed a setting (like SF3's ROM folder) or asked for new privileged changes. It now opens the add screen so you can fill in the setting or approve the changes; it still adds in one step when nothing is needed.
- **Cartridges say who made them.** A cartridge can now carry its maker's name, signed with their key. The first time you add one of their cartridges you see "Trust *name* and add" instead of having to make up a name for them (rename them any time in Settings → Publishers, which now has a **Rename** button and shows the name each publisher goes by). If a cartridge claims the name of someone you already trust, even one you renamed, but is signed with a different key, The Cabinet warns that it may not be them and asks you to name it yourself.
- The list of special changes a cartridge asks for names the game's program by its file name instead of showing a raw `${setting:…}` path.

## 2.1.1 — 2026-12-08

- When a game needs the helper installed, or installed again (it's missing, out of date, or hasn't approved what that game needs yet), The Cabinet now tells you as soon as you pick the game: the button on your shelf (or "Join their room" on a friend's shelf) becomes **Install helper** / **Reinstall helper**, and Settings → Helper names the game. Before, the room just failed with "not approved".
- Settings → Helper has a **Reinstall** button whenever the helper is installed, so you no longer have to remove it and install it again.
- **Installing this version asks you to install the helper again** (one administrator prompt).

## 2.1.0 — 2026-12-05

- Cartridges can now ask for a few more system changes, for games that go online through a friend's machine: pointing a game's server names at the room host, trusting a certificate inside a CrossOver bottle on the Mac, and letting the game itself through the Windows firewall for players on your tailnet.
- The helper now only makes those changes for names and programs an administrator approved. When a cartridge needs them, The Cabinet asks to install the helper again, and the administrator prompt lists exactly what it will allow.
- Each approval belongs to the cartridge that asked for it: names and programs approved for one game can't be used by another cartridge.
- Joining a friend's room no longer installs a cartridge from a publisher you don't trust (or an unsigned one) by itself. You see who made it and what it can do first, add it, then join.
- Fixed: copying a cartridge from a friend's shelf, or getting the room's version from the host, failed with "the host did not say how large the cartridge is". It works now, as long as the friend you copy from is on 2.1.0 too.
- **Installing this version asks you to install the helper again** (one administrator prompt).

## 2.0.1 — 2026-12-02

- The versus room screen has been redrawn as an arcade attract-mode screen. Player names appear as neon signs, the score is a big pixel counter, and "Waiting for X to coin in" blinks at the bottom.

New to 2.0? See the [2.0.0 notes](https://github.com/Tunmiseoni/the-cabinet/releases/tag/v2.0.0) for everything that changed since 1.x (cartridges, shelves, rooms, the helper). **1.x and 2.0 can't play in the same room, so everyone needs to update.**

## 2.0.0 — 2026-12-02

**The big change: games are now "cartridges."**
In 1.x, The Cabinet had Street Fighter III built in. In 2.0 the app doesn't contain any game itself. Each game is a **cartridge**, a single signed file with everything the game needs: how to launch it, the settings you fill in, the files it downloads and checks, and any system changes it needs. New games can be added without updating the app.

- **A new look.** The whole window is now an arcade cabinet: a marquee across the top, a CRT-style screen and an A/B/X/Y button panel. You can use a keyboard, a gamepad or a mouse.
- **Shelves.** Every Cabinet shows the cartridges it holds on a "shelf." You can browse your friends' shelves, see who's online and how good the connection is (ping, direct or relayed), and copy a cartridge straight from a friend, with no website involved. If a download stops partway, it carries on from another friend who has the same cartridge.
- **Rooms.** A friend's open room shows on their shelf and you join with one press. The room always uses the host's version of the game. If you don't have that version, you get it from the host automatically, so there are no more version mismatches.
- **Trusted publishers.** The first time you see a cartridge from a new publisher, you decide whether to trust it. Updates from publishers you trust download in the background and switch over when you're not playing. If an update asks for new system access, it waits for your OK.
- **The helper.** Some games need small system changes, such as a firewall allowance or a hosts entry. A small helper service makes them only while you're playing and undoes them afterwards, even if something crashes. Only cartridges from publishers you trust can use it, and it runs on macOS, Windows and Linux.
- **Settings → Playing → "Minimise The Cabinet while I play"** (off by default). The app gets out of the way while a match runs.
- **Cabinet mode** (optional, not on macOS yet) puts the game window inside the cabinet frame.

### Street Fighter III
SF3 is now its own cartridge ([the-cabinet-sf3-cartridge](https://github.com/Tunmiseoni/the-cabinet-sf3-cartridge)). It finds your RetroArch install by itself and downloads the right emulator core, so ROM scans and core downloads are no longer part of the app.

### Coming from 1.x
- Your name and app settings carry over automatically.
- A note on your shelf points you to the SF3 cartridge. It goes away once SF3 is installed.
- ⚠️ **1.x and 2.0 can't play in the same room, so everyone needs to update.**


## 0.1.x

The 1.x line (built-in Street Fighter III over RetroArch) kept no changelog; see `docs/history/`.
