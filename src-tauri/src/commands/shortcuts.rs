use super::cartridge::with_store;
use super::config::load_config;
use crate::cartridge::registry::CartridgeRef;
use crate::shortcuts::{self, Kind, Launcher, Wanted};
use crate::sync::MutexExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, Url};

pub const OPEN_EVENT: &str = "cabinet://shortcut";
const RECORD_FILE: &str = "shortcuts.json";
#[cfg(target_os = "linux")]
const ICON_FILE: &str = "shortcut-icon.png";
#[cfg(target_os = "linux")]
const ICON: &[u8] = include_bytes!("../../icons/128x128.png");

#[derive(Default)]
pub struct Shortcuts {
    pending: Mutex<Option<CartridgeRef>>,
    syncing: Mutex<()>,
}

/// Desktop shortcuts and the single-instance hand-off belong to the main copy only: a second copy
/// run with `CABINET_INSTANCE` for loopback tests must neither take over its links nor write its
/// shortcuts.
pub(crate) fn main_instance() -> bool {
    crate::env::instance().is_none()
}

pub(crate) fn opened(app: &AppHandle, urls: Vec<Url>) {
    let Some(cartridge) = urls.iter().find_map(|url| shortcuts::parse(url.as_str())) else {
        return;
    };
    log::info!("opened from a shortcut: {cartridge}");
    *app.state::<Shortcuts>().pending.lock_or_recover() = Some(cartridge.clone());
    let _ = app.emit(OPEN_EVENT, &cartridge);
    raise(app);
}

pub(crate) fn raise(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
pub fn shortcut_take(app: AppHandle) -> Option<CartridgeRef> {
    app.state::<Shortcuts>().pending.lock_or_recover().take()
}

pub(crate) fn refresh(app: &AppHandle) {
    if !main_instance() {
        return;
    }
    if let Err(err) = try_refresh(app) {
        log::warn!("cannot update the desktop shortcuts: {err}");
    }
}

fn try_refresh(app: &AppHandle) -> crate::error::Result<()> {
    let state = app.state::<Shortcuts>();
    let _syncing = state.syncing.lock_or_recover();
    let on = load_config(app)?.desktop_shortcuts;
    let data = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("cannot resolve the data dir: {err}"))?;
    let record = data.join(RECORD_FILE);
    if !on && !record.exists() {
        return Ok(());
    }
    let wanted = if on { installed(app)? } else { Vec::new() };
    let desktop = app
        .path()
        .desktop_dir()
        .map_err(|err| format!("cannot find the desktop: {err}"))?;
    #[cfg(windows)]
    if !wanted.is_empty() {
        use tauri_plugin_deep_link::DeepLinkExt;
        if let Err(err) = app.deep_link().register_all() {
            log::warn!("cannot register the {} link: {err}", shortcuts::SCHEME);
        }
    }
    let launcher = launcher(app, &data);
    let synced = shortcuts::sync(&desktop, &record, &wanted, &launcher, &after_write)?;
    for path in &synced.written {
        log::info!("wrote the shortcut {}", path.display());
    }
    for path in &synced.removed {
        log::info!("removed the shortcut {}", path.display());
    }
    Ok(())
}

fn installed(app: &AppHandle) -> crate::error::Result<Vec<Wanted>> {
    with_store(app, |store| {
        Ok(store
            .registry()
            .entries
            .iter()
            .filter_map(|entry| {
                let digest = entry.active.as_deref()?;
                let manifest = store.manifest(digest).ok()?;
                Some(Wanted {
                    cartridge: entry.cartridge.clone(),
                    title: manifest.title,
                })
            })
            .collect())
    })
}

fn program(_app: &AppHandle) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(appimage) = _app.env().appimage {
        return Some(appimage);
    }
    std::env::current_exe().ok()
}

fn launcher(app: &AppHandle, _data: &Path) -> Launcher {
    let kind = Kind::current();
    match kind {
        Kind::Webloc => Launcher {
            kind,
            program: None,
            icon: None,
        },
        Kind::Url => {
            let program = program(app);
            Launcher {
                kind,
                icon: program.clone(),
                program,
            }
        }
        Kind::Desktop => Launcher {
            kind,
            program: program(app),
            icon: linux_icon(_data),
        },
    }
}

#[cfg(target_os = "linux")]
fn linux_icon(data: &Path) -> Option<PathBuf> {
    let path = data.join(ICON_FILE);
    if std::fs::read(&path).ok().as_deref() != Some(ICON) {
        if let Err(err) = std::fs::create_dir_all(data).and_then(|()| std::fs::write(&path, ICON)) {
            log::warn!("cannot write the shortcut icon: {err}");
            return None;
        }
    }
    Some(path)
}

#[cfg(not(target_os = "linux"))]
fn linux_icon(_data: &Path) -> Option<PathBuf> {
    None
}

fn after_write(_path: &Path) {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = std::fs::set_permissions(_path, std::fs::Permissions::from_mode(0o755)) {
            log::warn!("cannot mark {} runnable: {err}", _path.display());
        }
        if crate::env::on_path("gio").is_some() {
            let trusted = crate::process::command("gio")
                .arg("set")
                .arg(_path)
                .args(["metadata::trusted", "true"])
                .output();
            match trusted {
                Ok(output) if output.status.success() => {}
                Ok(output) => log::debug!(
                    "gio could not mark {} trusted: {}",
                    _path.display(),
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
                Err(err) => log::debug!("cannot run gio: {err}"),
            }
        }
    }
}
