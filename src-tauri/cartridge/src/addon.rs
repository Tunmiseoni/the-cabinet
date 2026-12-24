use crate::archive::{self, Entry};
use crate::error::{Error, Result};
use crate::manifest::{AddonSlot, FORMAT};
use crate::signature::{Publisher, Signer, FINGERPRINT_LEN};
use crate::validate::{is_data_extension, is_name, MAX_ID_LEN};
use crate::version::Version;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

pub const MANIFEST_PATH: &str = "addon.toml";
pub const EXTENSION: &str = "addon";
pub const UNSIGNED: &str = "unsigned";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub publisher: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddonManifest {
    pub format: u32,
    pub id: String,
    pub version: Version,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    pub slot: String,
    pub target: Target,
}

fn is_publisher(value: &str) -> bool {
    value == UNSIGNED
        || (value.len() == FINGERPRINT_LEN
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

impl AddonManifest {
    pub fn parse(text: &str) -> Result<AddonManifest> {
        let manifest: AddonManifest = toml::from_str(text)
            .map_err(|err| Error::Invalid(vec![format!("{MANIFEST_PATH}: {err}")]))?;
        if manifest.format != FORMAT {
            return Err(Error::UnsupportedFormat(i64::from(manifest.format)));
        }
        let mut problems = Vec::new();
        if !is_name(&manifest.id) {
            problems.push(format!(
                "id \"{}\" must be 1-{MAX_ID_LEN} characters of a-z, 0-9, '-' or '_', starting with a letter or digit",
                manifest.id
            ));
        }
        if manifest.title.trim().is_empty() {
            problems.push("title is empty".to_string());
        }
        if !is_name(&manifest.slot) {
            problems.push(format!("slot \"{}\" is not a valid name", manifest.slot));
        }
        if !is_name(&manifest.target.id) {
            problems.push(format!(
                "target.id \"{}\" is not a valid cartridge id",
                manifest.target.id
            ));
        }
        if !is_publisher(&manifest.target.publisher) {
            problems.push(format!(
                "target.publisher \"{}\" must be a publisher fingerprint ({FINGERPRINT_LEN} hex digits) or \"{UNSIGNED}\"",
                manifest.target.publisher
            ));
        }
        if problems.is_empty() {
            Ok(manifest)
        } else {
            Err(Error::Invalid(problems))
        }
    }
}

#[derive(Debug, Clone)]
pub struct InspectedAddon {
    pub manifest: AddonManifest,
    pub digest: String,
    pub entries: Vec<Entry>,
    pub publisher: Option<Publisher>,
}

impl InspectedAddon {
    pub fn files(&self) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(|entry| entry.path.starts_with("files/"))
    }

    pub fn size(&self) -> u64 {
        self.files().map(|entry| entry.size).sum()
    }

    /// A digest of the files alone, without the manifest: the same files packed under another name
    /// or id share it.
    pub fn files_digest(&self) -> String {
        crate::digest::content_digest(
            self.files()
                .map(|entry| (entry.path.as_str(), entry.sha256.as_str())),
        )
    }
}

fn extension(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?;
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| extension.to_ascii_lowercase())
}

fn data_problems<'a>(paths: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut problems = Vec::new();
    let mut any = false;
    for path in paths {
        any = true;
        match extension(path) {
            Some(extension) if is_data_extension(&extension) => {}
            Some(extension) => problems.push(format!(
                "{path}: .{extension} files are programs or scripts; add-ons hold data only"
            )),
            None => problems.push(format!("{path} has no file extension")),
        }
    }
    if !any {
        problems.push("files/ is empty".to_string());
    }
    problems
}

pub fn inspect(path: &Path) -> Result<InspectedAddon> {
    let scan = archive::scan(path, MANIFEST_PATH)?;
    let manifest = AddonManifest::parse(&scan.manifest_text)?;
    let problems = data_problems(
        scan.entries
            .iter()
            .map(|entry| entry.path.as_str())
            .filter(|path| path.starts_with("files/")),
    );
    if !problems.is_empty() {
        return Err(Error::Invalid(problems));
    }
    let digest = scan.digest();
    let publisher = archive::verify_envelope(&digest, scan.signature, scan.key)?;
    Ok(InspectedAddon {
        manifest,
        digest,
        entries: scan.entries,
        publisher,
    })
}

pub fn fits(inspected: &InspectedAddon, slot: &AddonSlot) -> std::result::Result<(), String> {
    let wrong: Vec<&str> = inspected
        .files()
        .map(|entry| entry.path.as_str())
        .filter(|path| {
            extension(path).is_none_or(|extension| !slot.extensions.contains(&extension))
        })
        .collect();
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} takes only .{} files; this add-on also has {}",
            slot.label,
            slot.extensions.join(", ."),
            wrong.join(", ")
        ))
    }
}

pub fn unpack(path: &Path, dest: &Path, inspected: &InspectedAddon) -> Result<()> {
    archive::unpack_entries(path, dest, &inspected.entries, &BTreeSet::new())
}

#[derive(Debug, Clone)]
pub struct PackedAddon {
    pub manifest: AddonManifest,
    pub digest: String,
    pub publisher: Option<Publisher>,
}

pub fn pack(source: &Path, out: &Path, signer: Option<&dyn Signer>) -> Result<PackedAddon> {
    let manifest_path = source.join(MANIFEST_PATH);
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|err| Error::Archive(format!("cannot read {}: {err}", manifest_path.display())))?;
    let manifest = AddonManifest::parse(&text)?;
    let files = archive::collect_content(source, MANIFEST_PATH)?;
    let problems = data_problems(
        files
            .iter()
            .map(|(relative, _)| relative.as_str())
            .filter(|relative| relative.starts_with("files/")),
    );
    if !problems.is_empty() {
        return Err(Error::Invalid(problems));
    }
    let (digest, publisher) = archive::write_signed(&files, out, &BTreeSet::new(), signer)?;
    Ok(PackedAddon {
        manifest,
        digest,
        publisher,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, manifest: &str, files: &[(&str, &[u8])]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("cabinet-addon-{name}-{}", std::process::id()));
        let _ = archive::remove_tree(&dir);
        std::fs::create_dir_all(dir.join("files")).unwrap();
        std::fs::write(dir.join(MANIFEST_PATH), manifest).unwrap();
        for (path, bytes) in files {
            let target = dir.join(path);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(target, bytes).unwrap();
        }
        dir
    }

    const MANIFEST: &str = r#"
format = 1
id = "goth-ky"
version = "1.0.0"
title = "Goth Ky"
slot = "paks"
target = { publisher = "960e64aa657ec69b", id = "ggst" }
"#;

    fn slot() -> AddonSlot {
        AddonSlot {
            slot: "paks".to_string(),
            label: "Pak mods".to_string(),
            extensions: vec!["pak".to_string(), "sig".to_string()],
            scan: None,
            install: None,
            process: Vec::new(),
        }
    }

    #[test]
    fn packs_inspects_and_unpacks_a_data_addon() {
        let dir = folder(
            "round",
            MANIFEST,
            &[("files/GothKy.pak", b"pak"), ("files/GothKy.sig", b"sig")],
        );
        let out = dir.with_extension(EXTENSION);
        let packed = pack(&dir, &out, None).unwrap();
        let inspected = inspect(&out).unwrap();
        assert_eq!(inspected.digest, packed.digest);
        assert_eq!(inspected.manifest.target.id, "ggst");
        assert_eq!(inspected.size(), 6);
        assert!(inspected.publisher.is_none());
        assert!(fits(&inspected, &slot()).is_ok());
        let dest = dir.with_extension("unpacked");
        let _ = archive::remove_tree(&dest);
        unpack(&out, &dest, &inspected).unwrap();
        assert_eq!(
            std::fs::read(dest.join("files/GothKy.pak")).unwrap(),
            b"pak"
        );
        archive::remove_tree(&dest).unwrap();
        archive::remove_tree(&dir).unwrap();
        std::fs::remove_file(out).unwrap();
    }

    #[test]
    fn refuses_programs_and_files_outside_the_slot() {
        let dir = folder("code", MANIFEST, &[("files/hook.dll", b"MZ")]);
        let out = dir.with_extension(EXTENSION);
        let err = pack(&dir, &out, None).unwrap_err().to_string();
        assert!(err.contains("add-ons hold data only"), "{err}");
        archive::remove_tree(&dir).unwrap();

        let dir = folder("slot", MANIFEST, &[("files/readme.txt", b"hi")]);
        pack(&dir, &out, None).unwrap();
        let err = fits(&inspect(&out).unwrap(), &slot()).unwrap_err();
        assert!(err.contains("files/readme.txt"), "{err}");
        archive::remove_tree(&dir).unwrap();
        std::fs::remove_file(out).unwrap();
    }

    #[test]
    fn refuses_a_cartridge_and_a_bad_target() {
        let bad = MANIFEST.replace("960e64aa657ec69b", "player-one");
        let err = AddonManifest::parse(&bad).unwrap_err().to_string();
        assert!(err.contains("target.publisher"), "{err}");
        let extra = format!("{MANIFEST}\n[programs.x.run]\n");
        assert!(AddonManifest::parse(&extra).is_err());
    }
}
