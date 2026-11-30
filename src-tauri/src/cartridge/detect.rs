use cabinet_cartridge::manifest::Manifest;
use cabinet_cartridge::platform::Platform;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub fn fill(manifest: &Manifest, platform: Platform, settings: &mut Map<String, Value>) {
    for setting in &manifest.settings {
        let Some(detector) = setting.detect.as_deref() else {
            continue;
        };
        let unset = match settings.get(&setting.key) {
            None | Some(Value::Null) => true,
            Some(Value::String(text)) => text.trim().is_empty(),
            Some(_) => false,
        };
        if !unset {
            continue;
        }
        if let Some(found) = detect(detector, platform) {
            log::info!("detected {} at {}", setting.label, found.display());
            settings.insert(
                setting.key.clone(),
                Value::String(found.to_string_lossy().into_owned()),
            );
        }
    }
}

fn detect(detector: &str, platform: Platform) -> Option<PathBuf> {
    match detector {
        "retroarch" => retroarch_candidates(platform, crate::env::home_dir().as_deref())
            .into_iter()
            .chain(crate::env::on_path(retroarch_program(platform)))
            .find(|candidate| candidate.is_file()),
        _ => None,
    }
}

fn retroarch_program(platform: Platform) -> &'static str {
    match platform {
        Platform::WindowsX86_64 => "retroarch.exe",
        _ => "retroarch",
    }
}

fn retroarch_candidates(platform: Platform, home: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    match platform {
        Platform::MacosAarch64 | Platform::MacosX86_64 => {
            let bundle = "RetroArch.app/Contents/MacOS/RetroArch";
            candidates.push(Path::new("/Applications").join(bundle));
            if let Some(home) = home {
                candidates.push(home.join("Applications").join(bundle));
                candidates.push(
                    home.join("Library/Application Support/Steam/steamapps/common/RetroArch")
                        .join(bundle),
                );
            }
        }
        Platform::LinuxX86_64 => {
            candidates.push(PathBuf::from("/usr/bin/retroarch"));
            candidates.push(PathBuf::from("/usr/local/bin/retroarch"));
            candidates.push(PathBuf::from(
                "/var/lib/flatpak/exports/bin/org.libretro.RetroArch",
            ));
            if let Some(home) = home {
                candidates
                    .push(home.join(".local/share/flatpak/exports/bin/org.libretro.RetroArch"));
                candidates
                    .push(home.join(".local/share/Steam/steamapps/common/RetroArch/retroarch"));
            }
        }
        Platform::WindowsX86_64 => {
            candidates.push(PathBuf::from(r"C:\RetroArch-Win64\retroarch.exe"));
            for key in ["ProgramFiles", "ProgramFiles(x86)"] {
                if let Some(dir) = std::env::var_os(key) {
                    let dir = PathBuf::from(dir);
                    candidates.push(dir.join(r"RetroArch\retroarch.exe"));
                    candidates.push(dir.join(r"Steam\steamapps\common\RetroArch\retroarch.exe"));
                }
            }
            if let Some(dir) = std::env::var_os("APPDATA") {
                candidates.push(PathBuf::from(dir).join(r"RetroArch\retroarch.exe"));
            }
        }
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> Manifest {
        Manifest::parse(
            r#"
format      = 1
id          = "detect"
version     = "0.1.0"
title       = "Detect"
min_cabinet = "2.0.0"
platforms   = ["macos-aarch64", "linux-x86_64", "windows-x86_64"]

[programs.main.run]
macos-aarch64  = "files/a"
linux-x86_64   = "files/a"
windows-x86_64 = "files/a.exe"

[lifecycle.session]
program = "main"

[[settings]]
key    = "retroarch"
label  = "RetroArch"
type   = "file"
detect = "retroarch"
"#,
            None,
        )
        .unwrap()
    }

    #[test]
    fn a_value_the_user_chose_is_never_replaced() {
        let mut settings = Map::from_iter([("retroarch".to_string(), json!("/opt/mine"))]);
        fill(&manifest(), Platform::LinuxX86_64, &mut settings);
        assert_eq!(settings["retroarch"], json!("/opt/mine"));
    }

    #[test]
    fn each_platform_looks_in_its_usual_places() {
        let home = Path::new("/home/player-one");
        let mac = retroarch_candidates(Platform::MacosAarch64, Some(home));
        assert_eq!(
            mac[0],
            PathBuf::from("/Applications/RetroArch.app/Contents/MacOS/RetroArch")
        );
        let linux = retroarch_candidates(Platform::LinuxX86_64, Some(home));
        assert!(
            linux.contains(&home.join(".local/share/flatpak/exports/bin/org.libretro.RetroArch"))
        );
        let windows = retroarch_candidates(Platform::WindowsX86_64, None);
        assert_eq!(
            windows[0],
            PathBuf::from(r"C:\RetroArch-Win64\retroarch.exe")
        );
        assert_eq!(retroarch_program(Platform::WindowsX86_64), "retroarch.exe");
    }

    #[test]
    fn an_unknown_detector_finds_nothing() {
        assert_eq!(detect("steam", Platform::LinuxX86_64), None);
    }
}
