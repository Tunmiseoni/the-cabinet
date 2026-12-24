use super::registry::CartridgeRef;
use super::store::Store;
use cabinet_cartridge::addon::{self, InspectedAddon};
use cabinet_cartridge::archive;
use cabinet_cartridge::manifest::Manifest;
use cabinet_cartridge::protocol::ActiveAddon;
use cabinet_cartridge::{Publisher, Version};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const ADDONS_DIR: &str = "addons";

/// Where a held add-on came from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Origin {
    #[default]
    File,
    /// Packed from the game's own mods folder: `name` is the mod's subfolder (or loose-file name).
    Folder { name: String },
    /// Fetched from a room member.
    Room { from: String },
}

/// An earlier version of a held add-on; only the record is kept, not its files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Earlier {
    pub version: Version,
    pub digest: String,
    pub added_at: u64,
}

/// Add-ons in the same slot that carry the same files; the later one in the list wins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub slot: String,
    pub titles: Vec<String>,
    pub paths: Vec<String>,
}

fn relative_files(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            relative_files(&entry.path(), &format!("{prefix}{name}/"), out);
        } else if kind.is_file() {
            out.push(format!("{prefix}{name}"));
        }
    }
}

/// The files two or more of `addons` carry in the same slot, grouped by the add-ons involved.
pub fn conflicts(addons: &[ActiveAddon]) -> Vec<Conflict> {
    let mut owners: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for addon in addons {
        let mut files = Vec::new();
        relative_files(Path::new(&addon.path), "", &mut files);
        for file in files {
            let titles = owners.entry((addon.slot.clone(), file)).or_default();
            if !titles.contains(&addon.title) {
                titles.push(addon.title.clone());
            }
        }
    }
    let mut grouped: BTreeMap<(String, Vec<String>), Vec<String>> = BTreeMap::new();
    for ((slot, path), titles) in owners {
        if titles.len() > 1 {
            grouped.entry((slot, titles)).or_default().push(path);
        }
    }
    grouped
        .into_iter()
        .map(|((slot, titles), paths)| Conflict {
            slot,
            titles,
            paths,
        })
        .collect()
}

/// What a cleanup removed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleaned {
    pub addons: Vec<String>,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonEntry {
    pub addon: CartridgeRef,
    pub target: CartridgeRef,
    #[serde(default)]
    pub publisher_key: Option<Publisher>,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    pub slot: String,
    pub version: Version,
    pub digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<String>,
    pub size: u64,
    pub enabled: bool,
    #[serde(default)]
    pub private: bool,
    pub added_at: u64,
    #[serde(default)]
    pub origin: Origin,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<Earlier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used: Option<u64>,
    /// The player keeps it in the game outside sessions (slots with an `install` folder only).
    #[serde(default)]
    pub keep: bool,
}

pub fn target_of(inspected: &InspectedAddon) -> CartridgeRef {
    CartridgeRef {
        publisher: inspected.manifest.target.publisher.clone(),
        id: inspected.manifest.target.id.clone(),
    }
}

impl Store {
    pub fn addon_unpacked(&self, digest: &str) -> PathBuf {
        self.root.join(ADDONS_DIR).join(digest)
    }

    pub fn addon_archive(&self, digest: &str) -> PathBuf {
        self.root
            .join(ADDONS_DIR)
            .join(format!("{digest}.{}", addon::EXTENSION))
    }

    pub fn addon(&self, addon: &CartridgeRef) -> Option<&AddonEntry> {
        self.registry
            .addons
            .iter()
            .find(|entry| &entry.addon == addon)
    }

    pub fn addon_by_digest(&self, digest: &str) -> Option<&AddonEntry> {
        self.registry
            .addons
            .iter()
            .find(|entry| entry.digest == digest)
    }

    /// The target cartridge must be installed and its active build must declare the add-on's
    /// slot; every file must carry one of that slot's extensions.
    pub fn check_addon(&self, inspected: &InspectedAddon) -> crate::error::Result<()> {
        let target = target_of(inspected);
        let manifest = self
            .entry(&target)
            .ok()
            .and_then(|entry| entry.active.as_deref())
            .and_then(|digest| self.manifest(digest).ok())
            .ok_or_else(|| {
                format!(
                    "{} is an add-on for {target}, which is not on your shelf; add that cartridge first",
                    inspected.manifest.title
                )
            })?;
        let slot = manifest
            .addon_slot(&inspected.manifest.slot)
            .ok_or_else(|| {
                format!(
                    "{} does not take add-ons of the kind \"{}\"",
                    manifest.title, inspected.manifest.slot
                )
            })?;
        addon::fits(inspected, slot)?;
        Ok(())
    }

    /// Installs (or replaces) the add-on; a replaced build keeps its on/off and private flags, its
    /// origin and its last use, and is recorded as an earlier version.
    pub fn install_addon(
        &mut self,
        path: &Path,
        now: u64,
        enable: bool,
    ) -> crate::error::Result<AddonEntry> {
        self.install_addon_from(path, now, enable, Origin::File)
    }

    pub fn install_addon_from(
        &mut self,
        path: &Path,
        now: u64,
        enable: bool,
        origin: Origin,
    ) -> crate::error::Result<AddonEntry> {
        let inspected = addon::inspect(path)?;
        self.check_addon(&inspected)?;
        let digest = inspected.digest.clone();
        let dest = self.addon_unpacked(&digest);
        if !dest.exists() {
            std::fs::create_dir_all(self.root.join(ADDONS_DIR))?;
            addon::unpack(path, &dest, &inspected)?;
        }
        let kept = self.addon_archive(&digest);
        if !kept.exists() {
            let partial = kept.with_extension("partial");
            std::fs::copy(path, &partial)
                .and_then(|_| std::fs::rename(&partial, &kept))
                .map_err(|err| {
                    let _ = std::fs::remove_file(&partial);
                    format!("cannot keep the add-on file: {err}")
                })?;
        }
        let reference = CartridgeRef::new(inspected.publisher.as_ref(), &inspected.manifest.id);
        let previous = self
            .registry
            .addons
            .iter()
            .position(|entry| entry.addon == reference)
            .map(|index| self.registry.addons.remove(index));
        let entry = AddonEntry {
            target: target_of(&inspected),
            publisher_key: inspected.publisher.clone(),
            title: inspected.manifest.title.clone(),
            description: inspected.manifest.description.clone(),
            slot: inspected.manifest.slot.clone(),
            version: inspected.manifest.version.clone(),
            size: inspected.size(),
            enabled: previous
                .as_ref()
                .map_or(enable, |old| old.enabled || enable),
            private: previous.as_ref().is_some_and(|old| old.private),
            added_at: previous.as_ref().map_or(now, |old| old.added_at),
            origin: match (&origin, &previous) {
                (Origin::Folder { .. }, _) | (_, None) => origin,
                (_, Some(old)) => old.origin.clone(),
            },
            earlier: previous.as_ref().map_or_else(Vec::new, |old| {
                let mut earlier = old.earlier.clone();
                if old.digest != digest {
                    earlier.retain(|held| held.digest != digest);
                    earlier.push(Earlier {
                        version: old.version.clone(),
                        digest: old.digest.clone(),
                        added_at: old.added_at,
                    });
                }
                earlier
            }),
            last_used: previous.as_ref().and_then(|old| old.last_used),
            keep: previous.as_ref().is_some_and(|old| old.keep),
            addon: reference,
            digest: digest.clone(),
            files: Some(inspected.files_digest()),
        };
        self.registry.addons.push(entry.clone());
        self.save()?;
        if let Some(old) = previous.filter(|old| old.digest != digest) {
            self.remove_addon_files(&old.digest);
        }
        Ok(entry)
    }

    pub fn update_addon(
        &mut self,
        addon: &CartridgeRef,
        change: impl FnOnce(&mut AddonEntry),
    ) -> crate::error::Result<()> {
        let entry = self
            .registry
            .addons
            .iter_mut()
            .find(|entry| &entry.addon == addon)
            .ok_or_else(|| format!("the add-on {addon} is not installed"))?;
        change(entry);
        self.save()
    }

    pub fn remove_addon(&mut self, addon: &CartridgeRef) -> crate::error::Result<AddonEntry> {
        let index = self
            .registry
            .addons
            .iter()
            .position(|entry| &entry.addon == addon)
            .ok_or_else(|| format!("the add-on {addon} is not installed"))?;
        let entry = self.registry.addons.remove(index);
        self.save()?;
        self.remove_addon_files(&entry.digest);
        Ok(entry)
    }

    fn remove_addon_files(&self, digest: &str) {
        if self.addon_by_digest(digest).is_some() {
            return;
        }
        let dir = self.addon_unpacked(digest);
        if let Err(err) = archive::remove_tree(&dir) {
            log::warn!("cannot remove {}: {err}", dir.display());
        }
        if let Err(err) = std::fs::remove_file(self.addon_archive(digest)) {
            if err.kind() != std::io::ErrorKind::NotFound {
                log::warn!("cannot remove the add-on file {digest}: {err}");
            }
        }
    }

    pub fn active_addon(&self, entry: &AddonEntry) -> ActiveAddon {
        ActiveAddon {
            publisher: entry.addon.publisher.clone(),
            id: entry.addon.id.clone(),
            title: entry.title.clone(),
            version: entry.version.to_string(),
            digest: entry.digest.clone(),
            slot: entry.slot.clone(),
            path: self
                .addon_unpacked(&entry.digest)
                .join(archive::FILES_DIR)
                .to_string_lossy()
                .into_owned(),
            kept: false,
        }
    }

    /// The switched-on add-ons for a session of `cartridge`, limited to slots its build declares.
    pub fn session_addons(
        &self,
        cartridge: &CartridgeRef,
        manifest: &Manifest,
    ) -> Vec<ActiveAddon> {
        self.registry
            .addons
            .iter()
            .filter(|entry| entry.enabled && &entry.target == cartridge)
            .filter(|entry| manifest.addon_slot(&entry.slot).is_some())
            .map(|entry| ActiveAddon {
                kept: self.is_kept(entry),
                ..self.active_addon(entry)
            })
            .collect()
    }

    /// The files digest of a held add-on, read from its archive for entries kept before it was
    /// recorded.
    pub fn files_of(&self, entry: &AddonEntry) -> Option<String> {
        entry.files.clone().or_else(|| {
            addon::inspect(&self.addon_archive(&entry.digest))
                .ok()
                .map(|inspected| inspected.files_digest())
        })
    }

    /// A held add-on with the same digest, or else the same files.
    pub fn addon_matching(&self, digest: &str, files: Option<&str>) -> Option<&AddonEntry> {
        self.addon_by_digest(digest).or_else(|| {
            let files = files?;
            self.registry
                .addons
                .iter()
                .find(|entry| self.files_of(entry).as_deref() == Some(files))
        })
    }

    /// Moves the add-on one place earlier or later among its cartridge's add-ons, which is the
    /// order sessions load them in.
    pub fn move_addon(&mut self, addon: &CartridgeRef, up: bool) -> crate::error::Result<()> {
        let addons = &mut self.registry.addons;
        let index = addons
            .iter()
            .position(|entry| &entry.addon == addon)
            .ok_or_else(|| format!("the add-on {addon} is not installed"))?;
        let target = addons[index].target.clone();
        let mut siblings = (0..addons.len()).filter(|other| addons[*other].target == target);
        let other = if up {
            siblings.rev().find(|other| *other < index)
        } else {
            siblings.find(|other| *other > index)
        };
        if let Some(other) = other {
            addons.swap(index, other);
            self.save()?;
        }
        Ok(())
    }

    pub fn mark_addons_used(&mut self, used: &[ActiveAddon], now: u64) -> crate::error::Result<()> {
        if used.is_empty() {
            return Ok(());
        }
        for entry in &mut self.registry.addons {
            if used.iter().any(|active| active.digest == entry.digest) {
                entry.last_used = Some(now);
            }
        }
        self.save()
    }

    /// Removes the add-ons fetched from a room that are switched off and unused for `idle`
    /// milliseconds; add-ons the player added themselves are kept.
    pub fn clean_addons(
        &mut self,
        now: u64,
        idle: u64,
        keep: &[String],
    ) -> crate::error::Result<Cleaned> {
        let stale: Vec<AddonEntry> = self
            .registry
            .addons
            .iter()
            .filter(|entry| matches!(entry.origin, Origin::Room { .. }))
            .filter(|entry| !entry.enabled && !keep.contains(&entry.digest))
            .filter(|entry| now.saturating_sub(entry.last_used.unwrap_or(entry.added_at)) >= idle)
            .cloned()
            .collect();
        let mut cleaned = Cleaned::default();
        for entry in stale {
            cleaned.bytes += std::fs::metadata(self.addon_archive(&entry.digest))
                .map(|meta| meta.len())
                .unwrap_or(0)
                + entry.size;
            self.remove_addon(&entry.addon)?;
            cleaned.addons.push(entry.title);
        }
        Ok(cleaned)
    }

    pub fn shareable_addon(&self, digest: &str) -> Option<PathBuf> {
        let path = self.addon_archive(digest);
        self.addon_by_digest(digest)
            .filter(|entry| !entry.private)
            .and(path.is_file().then_some(path))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cartridge::testing::{build_cart, CartSpec, Scratch};
    use cabinet_cartridge::Platform;

    const NOW: u64 = 1_000_000;
    pub(crate) const SLOT: &str =
        "[[addons]]\nslot = \"paks\"\nlabel = \"Pak mods\"\nextensions = [\"pak\", \"sig\"]\n";

    pub(crate) fn build_addon(
        scratch: &Scratch,
        id: &str,
        version: &str,
        target: &str,
        files: &[(&str, &[u8])],
    ) -> PathBuf {
        let source = scratch.path(&format!("addon-{id}-{version}"));
        let _ = archive::remove_tree(&source);
        std::fs::create_dir_all(source.join("files")).unwrap();
        std::fs::write(
            source.join(addon::MANIFEST_PATH),
            format!(
                "format = 1\nid = \"{id}\"\nversion = \"{version}\"\ntitle = \"{id} add-on\"\nslot = \"paks\"\ntarget = {{ publisher = \"unsigned\", id = \"{target}\" }}\n"
            ),
        )
        .unwrap();
        for (path, content) in files {
            std::fs::write(source.join("files").join(path), content).unwrap();
        }
        let out = scratch.path(&format!("{id}-{version}.addon"));
        addon::pack(&source, &out, None).unwrap();
        archive::remove_tree(&source).unwrap();
        out
    }

    pub(crate) fn store_with_game(scratch: &Scratch, extra: &str) -> Store {
        let cart = build_cart(
            scratch,
            &CartSpec {
                id: "game",
                extra,
                ..CartSpec::default()
            },
        );
        let mut store = Store::open(scratch.path("app")).unwrap();
        let staged = store
            .stage(&cart, &Version::new(9, 0, 0), Platform::LinuxX86_64, NOW)
            .unwrap();
        store.register(&staged, NOW, false).unwrap();
        store
    }

    fn game() -> CartridgeRef {
        CartridgeRef::new(None, "game")
    }

    #[test]
    fn installs_switches_and_removes_an_addon() {
        let scratch = Scratch::new("addon-install");
        let mut store = store_with_game(&scratch, SLOT);
        let file = build_addon(&scratch, "ky", "1.0.0", "game", &[("Ky.pak", b"pak")]);
        let entry = store.install_addon(&file, NOW, true).unwrap();
        assert!(entry.enabled);
        assert_eq!(entry.target, game());
        assert_eq!(entry.size, 3);
        let manifest = store
            .manifest(&store.active_digest(&game()).unwrap())
            .unwrap();
        let session = store.session_addons(&game(), &manifest);
        assert_eq!(session.len(), 1);
        assert!(Path::new(&session[0].path).join("Ky.pak").is_file());
        assert!(store.shareable_addon(&entry.digest).is_some());

        store
            .update_addon(&entry.addon, |entry| entry.enabled = false)
            .unwrap();
        assert!(store.session_addons(&game(), &manifest).is_empty());

        let newer = build_addon(&scratch, "ky", "1.1.0", "game", &[("Ky.pak", b"pak2")]);
        let replaced = store.install_addon(&newer, NOW + 1, false).unwrap();
        assert!(!replaced.enabled);
        assert_eq!(store.registry().addons.len(), 1);
        assert!(!store.addon_unpacked(&entry.digest).exists());

        let reopened = Store::open(scratch.path("app")).unwrap();
        assert_eq!(reopened.registry().addons, store.registry().addons);
        store.remove_addon(&replaced.addon).unwrap();
        assert!(!store.addon_archive(&replaced.digest).exists());
        assert!(store.registry().addons.is_empty());
    }

    #[test]
    fn a_newer_build_keeps_its_history_origin_and_last_use() {
        let scratch = Scratch::new("addon-history");
        let mut store = store_with_game(&scratch, SLOT);
        let file = build_addon(&scratch, "ky", "1.0.0", "game", &[("Ky.pak", b"pak")]);
        let from = Origin::Room {
            from: "friend".to_string(),
        };
        let first = store
            .install_addon_from(&file, NOW, false, from.clone())
            .unwrap();
        let active = store.active_addon(&first);
        store.mark_addons_used(&[active], NOW + 5).unwrap();
        let newer = build_addon(&scratch, "ky", "1.1.0", "game", &[("Ky.pak", b"pak2")]);
        let replaced = store.install_addon(&newer, NOW + 10, false).unwrap();
        assert_eq!(replaced.origin, from);
        assert_eq!(replaced.last_used, Some(NOW + 5));
        assert_eq!(
            replaced.earlier,
            vec![Earlier {
                version: Version::new(1, 0, 0),
                digest: first.digest.clone(),
                added_at: NOW,
            }]
        );
        assert_ne!(replaced.files, first.files);
        let again = store.install_addon(&newer, NOW + 11, false).unwrap();
        assert_eq!(again.earlier.len(), 1);
    }

    #[test]
    fn cleaning_removes_only_idle_addons_fetched_from_rooms() {
        let scratch = Scratch::new("addon-clean");
        let mut store = store_with_game(&scratch, SLOT);
        let room = |name: &str| Origin::Room {
            from: name.to_string(),
        };
        let idle = build_addon(&scratch, "idle", "1.0.0", "game", &[("A.pak", b"a")]);
        let idle = store
            .install_addon_from(&idle, NOW, false, room("ky"))
            .unwrap();
        let on = build_addon(&scratch, "on", "1.0.0", "game", &[("B.pak", b"b")]);
        store
            .install_addon_from(&on, NOW, true, room("ky"))
            .unwrap();
        let used = build_addon(&scratch, "used", "1.0.0", "game", &[("C.pak", b"c")]);
        let used = store
            .install_addon_from(&used, NOW, false, room("ky"))
            .unwrap();
        store
            .mark_addons_used(&[store.active_addon(&used)], NOW + 90)
            .unwrap();
        let mine = build_addon(&scratch, "mine", "1.0.0", "game", &[("D.pak", b"d")]);
        store.install_addon(&mine, NOW, false).unwrap();
        let kept = build_addon(&scratch, "kept", "1.0.0", "game", &[("E.pak", b"e")]);
        let kept = store
            .install_addon_from(&kept, NOW, false, room("ky"))
            .unwrap();

        let cleaned = store
            .clean_addons(NOW + 100, 50, std::slice::from_ref(&kept.digest))
            .unwrap();
        assert_eq!(cleaned.addons, ["idle add-on"]);
        assert!(cleaned.bytes > 0);
        assert!(!store.addon_archive(&idle.digest).exists());
        let left: Vec<&str> = store
            .registry()
            .addons
            .iter()
            .map(|entry| entry.addon.id.as_str())
            .collect();
        assert_eq!(left, ["on", "used", "mine", "kept"]);
    }

    #[test]
    fn finds_files_two_addons_both_carry_and_keeps_their_order() {
        let scratch = Scratch::new("addon-conflicts");
        let mut store = store_with_game(&scratch, SLOT);
        let goth = build_addon(
            &scratch,
            "goth",
            "1.0.0",
            "game",
            &[("Ky.pak", b"goth"), ("Hat.pak", b"h")],
        );
        let goth = store.install_addon(&goth, NOW, true).unwrap();
        let blue = build_addon(&scratch, "blue", "1.0.0", "game", &[("Ky.pak", b"blue")]);
        let blue = store.install_addon(&blue, NOW, true).unwrap();
        let sol = build_addon(&scratch, "sol", "1.0.0", "game", &[("Sol.pak", b"sol")]);
        store.install_addon(&sol, NOW, true).unwrap();
        let manifest = store
            .manifest(&store.active_digest(&game()).unwrap())
            .unwrap();
        let found = conflicts(&store.session_addons(&game(), &manifest));
        assert_eq!(
            found,
            vec![Conflict {
                slot: "paks".to_string(),
                titles: vec!["goth add-on".to_string(), "blue add-on".to_string()],
                paths: vec!["Ky.pak".to_string()],
            }]
        );

        store.move_addon(&blue.addon, true).unwrap();
        let order: Vec<String> = store
            .session_addons(&game(), &manifest)
            .into_iter()
            .map(|addon| addon.id)
            .collect();
        assert_eq!(order, ["blue", "goth", "sol"]);
        store.move_addon(&blue.addon, true).unwrap();
        store.move_addon(&goth.addon, false).unwrap();
        let order: Vec<String> = store
            .session_addons(&game(), &manifest)
            .into_iter()
            .map(|addon| addon.id)
            .collect();
        assert_eq!(order, ["blue", "sol", "goth"]);
        let reopened = Store::open(scratch.path("app")).unwrap();
        assert_eq!(reopened.registry().addons, store.registry().addons);
    }

    #[test]
    fn refuses_addons_the_cartridge_does_not_take() {
        let scratch = Scratch::new("addon-refuse");
        let mut store = store_with_game(&scratch, SLOT);
        let missing = build_addon(&scratch, "ky", "1.0.0", "other", &[("Ky.pak", b"pak")]);
        let err = store.install_addon(&missing, NOW, true).unwrap_err();
        assert!(err.to_string().contains("not on your shelf"), "{err}");
        let wrong = build_addon(&scratch, "notes", "1.0.0", "game", &[("a.txt", b"hi")]);
        let err = store.install_addon(&wrong, NOW, true).unwrap_err();
        assert!(err.to_string().contains("takes only .pak, .sig"), "{err}");

        let scratch = Scratch::new("addon-noslot");
        let mut store = store_with_game(&scratch, "");
        let file = build_addon(&scratch, "ky", "1.0.0", "game", &[("Ky.pak", b"pak")]);
        let err = store.install_addon(&file, NOW, true).unwrap_err();
        assert!(err.to_string().contains("does not take add-ons"), "{err}");
    }
}
