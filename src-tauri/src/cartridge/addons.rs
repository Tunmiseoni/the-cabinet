use super::registry::CartridgeRef;
use super::store::Store;
use cabinet_cartridge::addon::{self, InspectedAddon};
use cabinet_cartridge::archive;
use cabinet_cartridge::manifest::Manifest;
use cabinet_cartridge::protocol::ActiveAddon;
use cabinet_cartridge::{Publisher, Version};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const ADDONS_DIR: &str = "addons";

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
    pub size: u64,
    pub enabled: bool,
    #[serde(default)]
    pub private: bool,
    pub added_at: u64,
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

    /// Installs (or replaces) the add-on; a replaced build keeps its on/off and private flags.
    pub fn install_addon(
        &mut self,
        path: &Path,
        now: u64,
        enable: bool,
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
            addon: reference,
            digest: digest.clone(),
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
            .map(|entry| self.active_addon(entry))
            .collect()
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
