use super::addons::{AddonEntry, Origin};
use super::registry::CartridgeRef;
use super::store::Store;
use cabinet_cartridge::archive;
use cabinet_cartridge::manifest::AddonSlot;
use cabinet_cartridge::validate::MAX_ID_LEN;
use cabinet_cartridge::vars::{self, Var};
use cabinet_cartridge::{addon, Version};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

const IMPORT_DIR: &str = "import";
const HASH_LEN: usize = 6;

/// A mod found in a slot's scan folder: one subfolder, or the loose files sharing one name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundAddon {
    pub slot: String,
    pub name: String,
    pub files: Vec<String>,
    pub size: u64,
    pub added: bool,
    /// Added before, but the folder's files have changed since: adding it again makes a new version.
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundFolder {
    pub slot: String,
    pub label: String,
    pub folder: Option<String>,
    pub problem: Option<String>,
    pub found: Vec<FoundAddon>,
}

fn extension(name: &str) -> Option<String> {
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| extension.to_ascii_lowercase())
}

fn skipped(name: &str) -> bool {
    name.starts_with('~') || name.starts_with('.')
}

fn takes(slot: &AddonSlot, name: &str) -> bool {
    extension(name).is_some_and(|extension| slot.extensions.contains(&extension))
}

/// The slot's files under `dir`, as paths relative to it with `/` separators; symlinks are skipped.
fn collect(slot: &AddonSlot, dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf, u64)>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = read.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        let relative = format!("{prefix}{name}");
        if meta.is_dir() && !skipped(&name) {
            collect(slot, &entry.path(), &format!("{relative}/"), out);
        } else if meta.is_file() && takes(slot, &name) {
            out.push((relative, entry.path(), meta.len()));
        }
    }
}

type Group = Vec<(String, PathBuf, u64)>;

/// Each subfolder of `folder` is one mod; loose files at the top are grouped by their name before the extension.
fn groups(slot: &AddonSlot, folder: &Path) -> std::io::Result<BTreeMap<String, Group>> {
    let mut found: BTreeMap<String, Group> = BTreeMap::new();
    for entry in std::fs::read_dir(folder)?.flatten() {
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        if skipped(&name) {
            continue;
        }
        if meta.is_dir() {
            let mut files = Vec::new();
            collect(slot, &entry.path(), "", &mut files);
            if !files.is_empty() {
                found.insert(name, files);
            }
        } else if meta.is_file() && takes(slot, &name) {
            let stem = name
                .rsplit_once('.')
                .map_or(name.as_str(), |(stem, _)| stem);
            found.entry(stem.to_string()).or_default().push((
                name.clone(),
                entry.path(),
                meta.len(),
            ));
        }
    }
    Ok(found)
}

/// A name for the add-on id: lowercase letters, digits and dashes, then a short hash of the files, so the
/// same mod imported on two machines is the same add-on.
fn addon_id(name: &str, hash: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let room = MAX_ID_LEN - HASH_LEN - 1;
    let mut slug: String = slug.chars().take(room).collect();
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("mod");
    }
    format!("{slug}-{hash}")
}

/// The digest the files would have as an add-on's `files/` entries (`InspectedAddon::files_digest`).
fn files_digest(files: &Group) -> crate::error::Result<String> {
    let mut entries = Vec::new();
    for (relative, path, _) in files {
        let sha256 = cabinet_cartridge::digest::sha256_file(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        entries.push((format!("{}/{relative}", archive::FILES_DIR), sha256));
    }
    Ok(cabinet_cartridge::digest::content_digest(
        entries
            .iter()
            .map(|(path, sha256)| (path.as_str(), sha256.as_str())),
    ))
}

fn hash_files(files: &Group) -> crate::error::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    for (relative, path, _) in files {
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        let mut file = std::fs::File::open(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        loop {
            let read = file
                .read(&mut buffer)
                .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
    }
    let digest = hasher.finalize();
    Ok(digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()[..HASH_LEN]
        .to_string())
}

fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Store {
    /// The slot's scan folder with the cartridge's settings filled in.
    fn scan_folder(
        &self,
        cartridge: &CartridgeRef,
        slot: &AddonSlot,
    ) -> crate::error::Result<Option<PathBuf>> {
        let Some(template) = &slot.scan else {
            return Ok(None);
        };
        self.setting_folder(cartridge, template).map(Some)
    }

    /// A slot folder template (`scan`, `install`) with the cartridge's settings filled in.
    pub(super) fn setting_folder(
        &self,
        cartridge: &CartridgeRef,
        template: &str,
    ) -> crate::error::Result<PathBuf> {
        let settings = &self.entry(cartridge)?.settings;
        let folder = vars::expand(template, |var| match var {
            Var::Setting(key) => settings
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .ok_or_else(|| format!("set \"{key}\" first")),
            _ => Err("only settings are allowed in an add-on folder".to_string()),
        })?;
        Ok(PathBuf::from(folder))
    }

    /// The mods in each scanning slot's folder, each marked when an add-on of the same name and size is on.
    pub fn find_addons(&self, cartridge: &CartridgeRef) -> crate::error::Result<Vec<FoundFolder>> {
        let manifest = self.manifest(&self.active_digest(cartridge)?)?;
        let mut out = Vec::new();
        for slot in manifest.addons.iter().filter(|slot| slot.scan.is_some()) {
            let mut listing = FoundFolder {
                slot: slot.slot.clone(),
                label: slot.label.clone(),
                folder: None,
                problem: None,
                found: Vec::new(),
            };
            match self.scan_folder(cartridge, slot) {
                Ok(Some(folder)) => {
                    listing.folder = Some(folder.display().to_string());
                    match groups(slot, &folder) {
                        Ok(groups) => {
                            for (name, files) in groups {
                                let size = files.iter().map(|(_, _, size)| size).sum();
                                let held = self.folder_addon(cartridge, &slot.slot, &name);
                                let added = held.is_some();
                                let changed = held.is_some_and(|entry| {
                                    entry.size != size
                                        || files_digest(&files).ok() != self.files_of(entry)
                                });
                                listing.found.push(FoundAddon {
                                    slot: slot.slot.clone(),
                                    name,
                                    files: files
                                        .into_iter()
                                        .map(|(relative, _, _)| relative)
                                        .collect(),
                                    size,
                                    added,
                                    changed,
                                });
                            }
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                        Err(err) => {
                            listing.problem =
                                Some(format!("cannot read {}: {err}", folder.display()))
                        }
                    }
                }
                Ok(None) => {}
                Err(err) => listing.problem = Some(err.to_string()),
            }
            out.push(listing);
        }
        Ok(out)
    }

    /// The add-on packed from the mod `name` in a slot's folder; an add-on imported before origins
    /// were kept is matched by its title.
    pub fn folder_addon(
        &self,
        cartridge: &CartridgeRef,
        slot: &str,
        name: &str,
    ) -> Option<&AddonEntry> {
        let mine = |entry: &&AddonEntry| &entry.target == cartridge && entry.slot == slot;
        let addons = &self.registry().addons;
        addons
            .iter()
            .filter(mine)
            .find(|entry| matches!(&entry.origin, Origin::Folder { name: held } if held == name))
            .or_else(|| {
                addons.iter().filter(mine).find(|entry| {
                    entry.origin == Origin::File
                        && entry.publisher_key.is_none()
                        && entry.title == name
                })
            })
    }

    /// Packs one found mod as an unsigned add-on for the cartridge and installs it switched on. A
    /// mod added before keeps its id and on/off choice and gets the next version when its files
    /// changed.
    pub fn import_addon(
        &mut self,
        cartridge: &CartridgeRef,
        slot_name: &str,
        name: &str,
        now: u64,
    ) -> crate::error::Result<AddonEntry> {
        let manifest = self.manifest(&self.active_digest(cartridge)?)?;
        let slot = manifest
            .addon_slot(slot_name)
            .ok_or_else(|| format!("{} has no add-on slot \"{slot_name}\"", manifest.title))?;
        let folder = self
            .scan_folder(cartridge, slot)?
            .ok_or_else(|| format!("{} does not look for add-ons itself", slot.label))?;
        let files = groups(slot, &folder)
            .map_err(|err| format!("cannot read {}: {err}", folder.display()))?
            .remove(name)
            .ok_or_else(|| format!("{name} is no longer in {}", folder.display()))?;
        let held = self.folder_addon(cartridge, slot_name, name).cloned();
        if let Some(entry) = held.as_ref() {
            if entry.size == files.iter().map(|(_, _, size)| size).sum::<u64>()
                && Some(files_digest(&files)?) == self.files_of(entry)
            {
                return Ok(entry.clone());
            }
        }
        let (id, version) = match held.as_ref() {
            Some(entry) => (
                entry.addon.id.clone(),
                Version::new(
                    entry.version.major,
                    entry.version.minor,
                    entry.version.patch + 1,
                ),
            ),
            None => (addon_id(name, &hash_files(&files)?), Version::new(1, 0, 0)),
        };
        let stage = self.root.join(IMPORT_DIR).join(&id);
        let _ = archive::remove_tree(&stage);
        let result = (|| {
            for (relative, path, _) in &files {
                let target = stage.join("files").join(relative);
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(path, &target)
                    .map_err(|err| format!("cannot copy {}: {err}", path.display()))?;
            }
            std::fs::write(
                stage.join(addon::MANIFEST_PATH),
                format!(
                    "format = 1\nid = \"{id}\"\nversion = \"{version}\"\ntitle = {}\nslot = \"{}\"\ntarget = {{ publisher = \"{}\", id = \"{}\" }}\n",
                    toml_string(name),
                    slot.slot,
                    cartridge.publisher,
                    cartridge.id
                ),
            )?;
            let out = stage.with_extension(addon::EXTENSION);
            addon::pack(&stage, &out, None)?;
            let origin = Origin::Folder {
                name: name.to_string(),
            };
            let entry = self.install_addon_from(&out, now, held.is_none(), origin);
            let _ = std::fs::remove_file(&out);
            entry
        })();
        let _ = archive::remove_tree(&stage);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cartridge::addons::tests::store_with_game;
    use crate::cartridge::testing::Scratch;
    use serde_json::{json, Map};

    const NOW: u64 = 1_000_000;
    const SCAN_SLOT: &str = "[[addons]]\nslot = \"paks\"\nlabel = \"Pak mods\"\nextensions = [\"pak\", \"sig\"]\nscan = \"${setting:game_dir}/mods\"\n\n[[settings]]\nkey = \"game_dir\"\nlabel = \"Game\"\ntype = \"dir\"\n";

    fn game() -> CartridgeRef {
        CartridgeRef::new(None, "game")
    }

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn finds_and_imports_the_mods_in_the_scan_folder() {
        let scratch = Scratch::new("addon-import");
        let mut store = store_with_game(&scratch, SCAN_SLOT);
        let game_dir = scratch.path("game");
        let mods = game_dir.join("mods");
        write(&mods.join("Goth Ky/GothKy.pak"), b"pak");
        write(&mods.join("Goth Ky/GothKy.sig"), b"sig");
        write(&mods.join("Goth Ky/readme.txt"), b"hi");
        write(&mods.join("Goth Ky/extra/Hat.pak"), b"hat");
        write(&mods.join("Blue.pak"), b"blue");
        write(&mods.join("Blue.sig"), b"bsig");
        write(&mods.join("~cabinet/me-ky/Ky.pak"), b"session copy");
        write(&mods.join("notes.txt"), b"notes");

        let found = store.find_addons(&game()).unwrap();
        assert_eq!(found[0].problem.as_deref(), Some("set \"game_dir\" first"));

        let mut settings = Map::new();
        settings.insert(
            "game_dir".to_string(),
            json!(game_dir.display().to_string()),
        );
        store.set_settings(&game(), settings).unwrap();
        let found = store.find_addons(&game()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].problem, None);
        let names: Vec<&str> = found[0].found.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Blue", "Goth Ky"]);
        assert_eq!(
            found[0].found[1].files,
            ["GothKy.pak", "GothKy.sig", "extra/Hat.pak"]
        );
        assert!(!found[0].found[1].added);

        let entry = store.import_addon(&game(), "paks", "Goth Ky", NOW).unwrap();
        assert!(entry.enabled);
        assert_eq!(entry.title, "Goth Ky");
        assert!(entry.publisher_key.is_none());
        assert!(entry.addon.id.starts_with("goth-ky-"), "{}", entry.addon.id);
        assert!(store
            .addon_unpacked(&entry.digest)
            .join("files/extra/Hat.pak")
            .is_file());
        assert!(!scratch
            .path("app")
            .join(IMPORT_DIR)
            .join(&entry.addon.id)
            .exists());
        assert!(mods.join("Goth Ky/GothKy.pak").is_file());
        assert!(store.find_addons(&game()).unwrap()[0].found[1].added);

        let again = store
            .import_addon(&game(), "paks", "Goth Ky", NOW + 1)
            .unwrap();
        assert_eq!(again.digest, entry.digest);
        assert_eq!(store.registry().addons.len(), 1);
        let err = store
            .import_addon(&game(), "paks", "Gone", NOW)
            .unwrap_err();
        assert!(err.to_string().contains("no longer in"), "{err}");
    }

    #[test]
    fn adding_a_changed_mod_folder_again_makes_its_next_version() {
        let scratch = Scratch::new("addon-reimport");
        let mut store = store_with_game(&scratch, SCAN_SLOT);
        let game_dir = scratch.path("game");
        let mods = game_dir.join("mods");
        write(&mods.join("Goth Ky/GothKy.pak"), b"pak");
        let mut settings = Map::new();
        settings.insert(
            "game_dir".to_string(),
            json!(game_dir.display().to_string()),
        );
        store.set_settings(&game(), settings).unwrap();
        let first = store.import_addon(&game(), "paks", "Goth Ky", NOW).unwrap();
        assert_eq!(first.version, Version::new(1, 0, 0));
        assert_eq!(
            first.origin,
            Origin::Folder {
                name: "Goth Ky".to_string()
            }
        );
        store
            .update_addon(&first.addon, |entry| entry.enabled = false)
            .unwrap();

        write(&mods.join("Goth Ky/GothKy.pak"), b"pak, fixed");
        let found = store.find_addons(&game()).unwrap();
        assert!(found[0].found[0].added);
        assert!(found[0].found[0].changed);
        let second = store
            .import_addon(&game(), "paks", "Goth Ky", NOW + 1)
            .unwrap();
        assert_eq!(second.addon, first.addon);
        assert_eq!(second.version, Version::new(1, 0, 1));
        assert!(!second.enabled);
        assert_eq!(second.earlier.len(), 1);
        assert_eq!(second.earlier[0].digest, first.digest);
        assert_eq!(store.registry().addons.len(), 1);
        assert!(!store.find_addons(&game()).unwrap()[0].found[0].changed);
    }

    #[test]
    fn makes_ids_from_names() {
        assert_eq!(addon_id("Goth Ky (v2)!", "abc123"), "goth-ky-v2-abc123");
        assert_eq!(addon_id("~~~", "abc123"), "mod-abc123");
        assert_eq!(addon_id(&"x".repeat(100), "abc123").len(), MAX_ID_LEN);
        assert_eq!(toml_string("a \"b\" \\ c"), "\"a \\\"b\\\" \\\\ c\"");
    }
}
