use super::addons::AddonEntry;
use super::registry::CartridgeRef;
use super::store::Store;
use cabinet_cartridge::archive;
use cabinet_cartridge::digest::sha256_file;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const KEPT_FILE: &str = "kept.json";
/// The folder inside a slot's `install` folder that holds the add-ons players keep in the game.
pub const KEPT_DIR: &str = "~cabinet-kept";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacedFile {
    pub path: String,
    pub sha256: String,
}

/// One add-on the Cabinet put in the game: recorded before its files are copied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placed {
    pub cartridge: CartridgeRef,
    pub addon: CartridgeRef,
    pub title: String,
    pub digest: String,
    pub folder: PathBuf,
    pub files: Vec<PlacedFile>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(default)]
    pub placed: Vec<Placed>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub addon: CartridgeRef,
    pub title: String,
    pub digest: String,
    pub folder: PathBuf,
    pub source: PathBuf,
}

/// What keeping add-ons in the game would change: records to take out, add-ons to put in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub remove: Vec<Placed>,
    pub place: Vec<Wanted>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.remove.is_empty() && self.place.is_empty()
    }
}

fn files_under(dir: &Path, prefix: &str, out: &mut Vec<String>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            files_under(&entry.path(), &format!("{prefix}{name}/"), out)?;
        } else if kind.is_file() {
            out.push(format!("{prefix}{name}"));
        }
    }
    Ok(())
}

fn place_files(placed: &Placed, source: &Path) -> crate::error::Result<()> {
    for file in &placed.files {
        let from = source.join(&file.path);
        let to = placed.folder.join(&file.path);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
        }
        std::fs::copy(&from, &to)
            .and_then(|_| {
                let mut permissions = std::fs::metadata(&to)?.permissions();
                #[cfg(unix)]
                std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o644);
                #[cfg(not(unix))]
                #[allow(clippy::permissions_set_readonly_false)]
                permissions.set_readonly(false);
                std::fs::set_permissions(&to, permissions)
            })
            .map_err(|err| format!("cannot put {} in the game: {err}", file.path))?;
    }
    Ok(())
}

fn remove_empty_dirs(dir: &Path, stop: &Path) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty_dirs(&entry.path(), stop);
        }
    }
    if dir != stop {
        let _ = std::fs::remove_dir(dir);
    }
}

/// Removes the files the Cabinet put there; a file changed since is left, and named in the notes.
fn unplace(placed: &Placed) -> Vec<String> {
    let mut notes = Vec::new();
    for file in &placed.files {
        let path = placed.folder.join(&file.path);
        match sha256_file(&path) {
            Ok(sha256) if sha256 == file.sha256 => {
                if let Err(err) = std::fs::remove_file(&path) {
                    notes.push(format!("cannot remove {}: {err}", path.display()));
                }
            }
            Ok(_) => notes.push(format!(
                "left {} in the game: it changed after The Cabinet put it there",
                path.display()
            )),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => notes.push(format!("cannot read {}: {err}", path.display())),
        }
    }
    if let Some(kept) = placed.folder.parent() {
        remove_empty_dirs(&placed.folder, kept);
        let _ = std::fs::remove_dir(&placed.folder);
        let _ = std::fs::remove_dir(kept);
    }
    notes
}

/// Whether one of `names` runs now, by its program file name in any process's command line.
fn running(names: &[String], lines: &str) -> Option<String> {
    let lines = lines.to_lowercase();
    names
        .iter()
        .find(|name| {
            let wanted = name.to_lowercase();
            lines.match_indices(&wanted).any(|(at, _)| {
                let before = lines[..at].chars().next_back();
                let after = lines[at + wanted.len()..].chars().next();
                matches!(before, None | Some('/' | '\\' | '"' | ' ' | '\n' | ','))
                    && matches!(after, None | Some('"' | ' ' | '\n' | ',' | '\r'))
            })
        })
        .cloned()
}

fn process_list() -> Option<String> {
    #[cfg(windows)]
    let output = crate::process::command("tasklist")
        .args(["/fo", "csv", "/nh"])
        .output();
    #[cfg(not(windows))]
    let output = crate::process::command("ps")
        .args(["ax", "-o", "command="])
        .output();
    match output {
        Ok(output) if output.status.success() => {
            Some(String::from_utf8_lossy(&output.stdout).into_owned())
        }
        Ok(output) => {
            log::warn!("cannot list running programs: {}", output.status);
            None
        }
        Err(err) => {
            log::warn!("cannot list running programs: {err}");
            None
        }
    }
}

impl Store {
    fn ledger_path(&self) -> PathBuf {
        self.root.join(KEPT_FILE)
    }

    pub fn ledger(&self) -> crate::error::Result<Ledger> {
        match std::fs::read(self.ledger_path()) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)
                .map_err(|err| format!("cannot read {KEPT_FILE}: {err}"))?),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Ledger::default()),
            Err(err) => Err(format!("cannot read {KEPT_FILE}: {err}").into()),
        }
    }

    fn save_ledger(&self, ledger: &Ledger) -> crate::error::Result<()> {
        let path = self.ledger_path();
        let partial = path.with_extension("json.partial");
        let bytes = serde_json::to_vec_pretty(ledger).map_err(|err| err.to_string())?;
        std::fs::write(&partial, bytes)
            .and_then(|()| std::fs::rename(&partial, &path))
            .map_err(|err| format!("cannot write {KEPT_FILE}: {err}"))?;
        Ok(())
    }

    /// Whether the add-on's files are in the game now, put there by the Cabinet.
    pub fn is_kept(&self, entry: &AddonEntry) -> bool {
        entry.keep
            && self.ledger().is_ok_and(|ledger| {
                ledger
                    .placed
                    .iter()
                    .any(|placed| placed.digest == entry.digest)
            })
    }

    /// The kept add-ons of `cartridge` and where each goes: `<install>/~cabinet-kept/<nn>-<id>`,
    /// numbered in load order so a game that loads mods by name loads them in that order.
    fn wanted_kept(&self, cartridge: &CartridgeRef) -> crate::error::Result<Vec<Wanted>> {
        let Ok(digest) = self.active_digest(cartridge) else {
            return Ok(Vec::new());
        };
        let manifest = self.manifest(&digest)?;
        let mut out = Vec::new();
        for slot in &manifest.addons {
            let Some(install) = &slot.install else {
                continue;
            };
            let kept: Vec<&AddonEntry> = self
                .registry
                .addons
                .iter()
                .filter(|entry| &entry.target == cartridge && entry.slot == slot.slot)
                .filter(|entry| entry.enabled && entry.keep)
                .collect();
            if kept.is_empty() {
                continue;
            }
            let folder = self.setting_folder(cartridge, install)?.join(KEPT_DIR);
            for (index, entry) in kept.into_iter().enumerate() {
                out.push(Wanted {
                    addon: entry.addon.clone(),
                    title: entry.title.clone(),
                    digest: entry.digest.clone(),
                    folder: folder.join(format!("{:02}-{}", index + 1, entry.addon.id)),
                    source: self.addon_unpacked(&entry.digest).join(archive::FILES_DIR),
                });
            }
        }
        Ok(out)
    }

    /// What has to change in the game for `cartridge`; with `keep` false, everything comes out.
    pub fn kept_plan(&self, cartridge: &CartridgeRef, keep: bool) -> crate::error::Result<Plan> {
        let ledger = self.ledger()?;
        let wanted = if keep {
            self.wanted_kept(cartridge)?
        } else {
            Vec::new()
        };
        let mine: Vec<&Placed> = ledger
            .placed
            .iter()
            .filter(|placed| &placed.cartridge == cartridge)
            .collect();
        let same = |placed: &Placed, wanted: &Wanted| {
            placed.digest == wanted.digest && placed.folder == wanted.folder
        };
        Ok(Plan {
            remove: mine
                .iter()
                .filter(|placed| !wanted.iter().any(|want| same(placed, want)))
                .map(|placed| (*placed).clone())
                .collect(),
            place: wanted
                .iter()
                .filter(|want| !mine.iter().any(|placed| same(placed, want)))
                .cloned()
                .collect(),
        })
    }

    /// The game program of `cartridge` that runs now, if any; only slots with `install` name one.
    pub fn game_running(&self, cartridge: &CartridgeRef) -> Option<String> {
        let manifest = self
            .active_digest(cartridge)
            .and_then(|digest| self.manifest(&digest))
            .ok()?;
        let names: Vec<String> = manifest
            .addons
            .iter()
            .flat_map(|slot| slot.process.iter().cloned())
            .collect();
        if names.is_empty() {
            return None;
        }
        running(&names, &process_list()?)
    }

    /// Brings the game in line with the kept add-ons of `cartridge` (all out when `keep` is false).
    /// The caller checks the game is closed. Returns notes about files left in place.
    pub fn apply_kept(
        &self,
        cartridge: &CartridgeRef,
        keep: bool,
    ) -> crate::error::Result<Vec<String>> {
        let plan = self.kept_plan(cartridge, keep)?;
        if plan.is_empty() {
            return Ok(Vec::new());
        }
        let mut ledger = self.ledger()?;
        let mut notes = Vec::new();
        for placed in plan.remove {
            notes.extend(unplace(&placed));
            ledger.placed.retain(|held| held != &placed);
            self.save_ledger(&ledger)?;
            log::info!("took {} out of the game", placed.title);
        }
        for wanted in plan.place {
            let mut files = Vec::new();
            files_under(&wanted.source, "", &mut files)
                .map_err(|err| format!("cannot read {}: {err}", wanted.title))?;
            let mut recorded = Vec::new();
            for path in files {
                let sha256 = sha256_file(&wanted.source.join(&path))
                    .map_err(|err| format!("cannot read {}: {err}", wanted.title))?;
                recorded.push(PlacedFile { path, sha256 });
            }
            let placed = Placed {
                cartridge: cartridge.clone(),
                addon: wanted.addon.clone(),
                title: wanted.title.clone(),
                digest: wanted.digest.clone(),
                folder: wanted.folder.clone(),
                files: recorded,
            };
            ledger.placed.push(placed.clone());
            self.save_ledger(&ledger)?;
            if let Err(err) = place_files(&placed, &wanted.source) {
                unplace(&placed);
                ledger.placed.retain(|held| held != &placed);
                self.save_ledger(&ledger)?;
                return Err(err);
            }
            log::info!("put {} in the game", placed.title);
        }
        Ok(notes)
    }
}

#[cfg(test)]
mod tests;
