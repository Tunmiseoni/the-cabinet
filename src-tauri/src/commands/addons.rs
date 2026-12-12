use crate::cartridge::addons::{target_of, AddonEntry};
use crate::cartridge::import::FoundFolder;
use crate::cartridge::registry::CartridgeRef;
use crate::cartridge::runtime::SessionView;
use crate::cartridge::shelf::{self, Kind, Peer};
use crate::cartridge::trust::PublisherView;
use crate::commands::cartridge::{current_session, with_store};
use crate::error::CommandResult;
use cabinet_cartridge::{addon, Version};
use serde::Serialize;
use std::path::PathBuf;
use tauri::AppHandle;

const FETCH_DIR: &str = "fetch";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonListed {
    pub entry: AddonEntry,
    pub trust: PublisherView,
    pub target_title: Option<String>,
}

fn target_title(store: &crate::cartridge::store::Store, target: &CartridgeRef) -> Option<String> {
    store
        .entry(target)
        .ok()
        .and_then(|entry| entry.active.as_deref())
        .and_then(|digest| store.manifest(digest).ok())
        .map(|manifest| manifest.title)
}

#[tauri::command(async)]
pub fn addon_list(app: AppHandle) -> CommandResult<Vec<AddonListed>> {
    Ok(with_store(&app, |store| {
        Ok(store
            .registry()
            .addons
            .iter()
            .map(|entry| AddonListed {
                trust: store
                    .registry()
                    .publisher_view(entry.publisher_key.as_ref()),
                target_title: target_title(store, &entry.target),
                entry: entry.clone(),
            })
            .collect())
    })?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonInspection {
    pub id: String,
    pub version: Version,
    pub title: String,
    pub description: Option<String>,
    pub digest: String,
    pub publisher: String,
    pub trust: PublisherView,
    pub target: CartridgeRef,
    pub target_title: Option<String>,
    pub slot: String,
    pub size: u64,
    pub problem: Option<String>,
    pub installed: bool,
}

#[tauri::command(async)]
pub fn addon_inspect(app: AppHandle, path: PathBuf) -> CommandResult<AddonInspection> {
    let inspected = addon::inspect(&path).map_err(crate::error::CabinetError::from)?;
    let addon = CartridgeRef::new(inspected.publisher.as_ref(), &inspected.manifest.id);
    let target = target_of(&inspected);
    Ok(with_store(&app, |store| {
        Ok(AddonInspection {
            id: inspected.manifest.id.clone(),
            version: inspected.manifest.version.clone(),
            title: inspected.manifest.title.clone(),
            description: inspected.manifest.description.clone(),
            digest: inspected.digest.clone(),
            publisher: addon.publisher.clone(),
            trust: store
                .registry()
                .publisher_view(inspected.publisher.as_ref()),
            target_title: target_title(store, &target),
            target,
            slot: inspected.manifest.slot.clone(),
            size: inspected.size(),
            problem: store
                .check_addon(&inspected)
                .err()
                .map(|err| err.to_string()),
            installed: store
                .addon(&addon)
                .is_some_and(|entry| entry.digest == inspected.digest),
        })
    })?)
}

#[tauri::command(async)]
pub fn addon_install(app: AppHandle, path: PathBuf) -> CommandResult<AddonEntry> {
    Ok(with_store(&app, |store| {
        store.install_addon(&path, crate::time::now_ms(), true)
    })?)
}

#[tauri::command(async)]
pub fn addon_find(
    app: AppHandle,
    publisher: String,
    id: String,
) -> CommandResult<Vec<FoundFolder>> {
    let cartridge = CartridgeRef { publisher, id };
    Ok(with_store(&app, |store| store.find_addons(&cartridge))?)
}

#[tauri::command(async)]
pub fn addon_import(
    app: AppHandle,
    publisher: String,
    id: String,
    slot: String,
    name: String,
) -> CommandResult<AddonEntry> {
    let cartridge = CartridgeRef { publisher, id };
    Ok(with_store(&app, |store| {
        store.import_addon(&cartridge, &slot, &name, crate::time::now_ms())
    })?)
}

#[tauri::command(async)]
pub fn addon_set_enabled(
    app: AppHandle,
    publisher: String,
    id: String,
    enabled: bool,
) -> CommandResult<()> {
    let addon = CartridgeRef { publisher, id };
    Ok(with_store(&app, |store| {
        store.update_addon(&addon, |entry| entry.enabled = enabled)
    })?)
}

#[tauri::command(async)]
pub fn addon_set_private(
    app: AppHandle,
    publisher: String,
    id: String,
    private: bool,
) -> CommandResult<()> {
    let addon = CartridgeRef { publisher, id };
    Ok(with_store(&app, |store| {
        store.update_addon(&addon, |entry| entry.private = private)
    })?)
}

#[tauri::command(async)]
pub fn addon_remove(app: AppHandle, publisher: String, id: String) -> CommandResult<()> {
    let addon = CartridgeRef { publisher, id };
    let digest = with_store(&app, |store| {
        Ok(store.addon(&addon).map(|entry| entry.digest.clone()))
    })?;
    let in_use = current_session(&app).is_some_and(|session| {
        session
            .view()
            .addons
            .iter()
            .any(|active| Some(&active.digest) == digest.as_ref())
    });
    if in_use {
        return Err("this add-on is in use in the running session; stop using it first".into());
    }
    with_store(&app, |store| store.remove_addon(&addon))?;
    Ok(())
}

fn fetch(
    app: &AppHandle,
    holders: &[Peer],
    digest: &str,
    enable: bool,
) -> crate::error::Result<AddonEntry> {
    let path = with_store(app, |store| {
        Ok(store
            .shelf_dir()
            .join(FETCH_DIR)
            .join(format!("{digest}.{}", addon::EXTENSION)))
    })?;
    shelf::download_kind(Kind::Addon, holders, digest, &path)?;
    let installed = with_store(app, |store| {
        store.install_addon(&path, crate::time::now_ms(), enable)
    });
    let _ = std::fs::remove_file(&path);
    installed
}

#[tauri::command(async)]
pub fn shelf_fetch_addon(
    app: AppHandle,
    digest: String,
    hosts: Option<Vec<String>>,
) -> CommandResult<AddonEntry> {
    let (_, offers, _) = shelf::browse_all(&super::shelf::peers(&app, hosts)?);
    let offer = offers
        .iter()
        .find(|offer| offer.advert.digest == digest)
        .ok_or("nobody online shares that add-on")?;
    Ok(fetch(&app, &offer.holders, &digest, true)?)
}

/// Uses a room member's offered add-on for this session, fetching it from that member first when
/// it is not held. A fetched add-on stays installed but switched off for later sessions.
#[tauri::command(async)]
pub fn room_use_addon(app: AppHandle, digest: String) -> CommandResult<SessionView> {
    let session = current_session(&app).ok_or("no session is running")?;
    let view = session.view();
    let held = with_store(&app, |store| {
        Ok(store
            .addon_by_digest(&digest)
            .map(|entry| store.active_addon(entry)))
    })?;
    let active = match held {
        Some(active) => active,
        None => {
            let (member, offer) = view
                .room
                .members
                .iter()
                .filter(|member| member.id != view.me.id)
                .find_map(|member| {
                    member
                        .addons
                        .iter()
                        .find(|offer| offer.digest == digest)
                        .map(|offer| (member, offer))
                })
                .ok_or("nobody in the room offers that add-on")?;
            let holder = Peer {
                name: member.name.clone(),
                host: member.address.clone(),
                port: offer.port,
            };
            let entry = fetch(&app, &[holder], &digest, false)?;
            with_store(&app, |store| Ok(store.active_addon(&entry)))?
        }
    };
    session.use_addon(active);
    Ok(session.view())
}

#[tauri::command(async)]
pub fn room_drop_addon(app: AppHandle, digest: String) -> CommandResult<SessionView> {
    let session = current_session(&app).ok_or("no session is running")?;
    session.drop_addon(&digest);
    Ok(session.view())
}
