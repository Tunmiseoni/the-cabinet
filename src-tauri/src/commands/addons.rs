use crate::cartridge::addons::{conflicts, target_of, AddonEntry, Cleaned, Conflict, Origin};
use crate::cartridge::import::FoundFolder;
use crate::cartridge::registry::CartridgeRef;
use crate::cartridge::room::RoomAddon;
use crate::cartridge::runtime::{Session, SessionView};
use crate::cartridge::shelf::{self, Holder, Kind, Peer};
use crate::cartridge::trust::PublisherView;
use crate::commands::cartridge::{current_session, with_store};
use crate::error::CommandResult;
use crate::sync::MutexExt;
use cabinet_cartridge::{addon, Version};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::AppHandle;

const FETCH_DIR: &str = "fetch";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonListed {
    pub entry: AddonEntry,
    pub trust: PublisherView,
    pub target_title: Option<String>,
    /// Its files are in the game now, put there by The Cabinet because the player keeps it.
    pub in_game: bool,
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
                in_game: store.is_kept(entry),
                entry: entry.clone(),
            })
            .collect())
    })?)
}

/// Refuses while the game, or a session of it, runs: kept add-ons change only while it is closed.
pub(crate) fn ensure_closed(app: &AppHandle, cartridge: &CartridgeRef) -> crate::error::Result<()> {
    if current_session(app).is_some_and(|session| session.cartridge() == cartridge) {
        return Err("Leave the room first: the game is running from The Cabinet.".into());
    }
    if let Some(program) = with_store(app, |store| Ok(store.game_running(cartridge)))? {
        return Err(format!("Close the game first ({program} is running).").into());
    }
    Ok(())
}

/// Puts the kept add-ons of `cartridge` in the game and takes out the rest; notes are logged.
fn sync_kept(app: &AppHandle, cartridge: &CartridgeRef) -> crate::error::Result<Vec<String>> {
    let notes = with_store(app, |store| store.apply_kept(cartridge, true))?;
    for note in &notes {
        log::warn!("{note}");
    }
    Ok(notes)
}

/// Before a session or at startup: brings the game in line with the kept add-ons when it is closed.
pub(crate) fn settle_kept(app: &AppHandle, cartridge: &CartridgeRef) {
    let closed = with_store(app, |store| Ok(store.game_running(cartridge).is_none()));
    if closed.unwrap_or(false) {
        if let Err(err) = sync_kept(app, cartridge) {
            log::warn!("cannot update the add-ons kept in {cartridge}: {err}");
        }
    }
}

pub fn settle_kept_on_startup(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cartridges = with_store(&app, |store| {
            let mut cartridges: Vec<CartridgeRef> = store
                .ledger()?
                .placed
                .into_iter()
                .map(|placed| placed.cartridge)
                .collect();
            cartridges.extend(
                store
                    .registry()
                    .addons
                    .iter()
                    .filter(|entry| entry.keep)
                    .map(|entry| entry.target.clone()),
            );
            cartridges.sort();
            cartridges.dedup();
            Ok(cartridges)
        });
        match cartridges {
            Ok(cartridges) => cartridges
                .iter()
                .for_each(|cartridge| settle_kept(&app, cartridge)),
            Err(err) => log::warn!("cannot read the add-ons kept in games: {err}"),
        }
    });
}

/// Keeps the add-on in the game outside sessions, or takes it out again. Returns notes about files
/// that changed after The Cabinet put them there (those are left in place).
#[tauri::command(async)]
pub fn addon_set_kept(
    app: AppHandle,
    publisher: String,
    id: String,
    keep: bool,
) -> CommandResult<Vec<String>> {
    let addon = CartridgeRef { publisher, id };
    let target = with_store(&app, |store| {
        let entry = store
            .addon(&addon)
            .ok_or_else(|| format!("the add-on {addon} is not installed"))?;
        let manifest = store.manifest(&store.active_digest(&entry.target)?)?;
        let installs = manifest
            .addon_slot(&entry.slot)
            .is_some_and(|slot| slot.install.is_some());
        if keep && !installs {
            return Err(format!(
                "{} can't be kept in the game: {} doesn't say where its mods go",
                entry.title, manifest.title
            )
            .into());
        }
        if keep && matches!(entry.origin, Origin::Folder { .. }) {
            return Err(format!(
                "{} came from the game's mods folder, so it is in the game already",
                entry.title
            )
            .into());
        }
        Ok(entry.target.clone())
    })?;
    ensure_closed(&app, &target)?;
    with_store(&app, |store| {
        store.update_addon(&addon, |entry| {
            entry.keep = keep;
            entry.enabled |= keep;
        })
    })?;
    match sync_kept(&app, &target) {
        Ok(notes) => Ok(notes),
        Err(err) => {
            if keep {
                with_store(&app, |store| {
                    store.update_addon(&addon, |entry| entry.keep = false)
                })?;
            }
            Err(err.into())
        }
    }
}

/// The target of a held add-on that is kept in the game, which a change to it has to update.
fn kept_target(
    app: &AppHandle,
    addon: &CartridgeRef,
) -> crate::error::Result<Option<CartridgeRef>> {
    with_store(app, |store| {
        Ok(store
            .addon(addon)
            .filter(|entry| entry.keep)
            .map(|entry| entry.target.clone()))
    })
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
    let inspected = addon::inspect(&path).map_err(crate::error::CabinetError::from)?;
    let reference = CartridgeRef::new(inspected.publisher.as_ref(), &inspected.manifest.id);
    let kept = kept_target(&app, &reference)?;
    if let Some(target) = &kept {
        ensure_closed(&app, target)?;
    }
    let entry = with_store(&app, |store| {
        store.install_addon(&path, crate::time::now_ms(), true)
    })?;
    if let Some(target) = &kept {
        sync_kept(&app, target)?;
    }
    Ok(entry)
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
    let kept = kept_target(&app, &addon)?.filter(|_| !enabled);
    if let Some(target) = &kept {
        ensure_closed(&app, target)?;
    }
    with_store(&app, |store| {
        store.update_addon(&addon, |entry| {
            entry.enabled = enabled;
            entry.keep &= enabled;
        })
    })?;
    if let Some(target) = &kept {
        sync_kept(&app, target)?;
    }
    Ok(())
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
    let kept = kept_target(&app, &addon)?;
    if let Some(target) = &kept {
        ensure_closed(&app, target)?;
    }
    with_store(&app, |store| store.remove_addon(&addon))?;
    if let Some(target) = &kept {
        sync_kept(&app, target)?;
    }
    Ok(())
}

fn downloads() -> &'static Mutex<BTreeMap<String, Arc<AtomicBool>>> {
    static DOWNLOADS: OnceLock<Mutex<BTreeMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    DOWNLOADS.get_or_init(Default::default)
}

fn fetch_dir(app: &AppHandle) -> crate::error::Result<PathBuf> {
    with_store(app, |store| Ok(store.shelf_dir().join(FETCH_DIR)))
}

/// The room members offering the add-on, or the same files under another digest.
fn holders(view: &SessionView, digest: &str, files: Option<&str>) -> Vec<Holder> {
    view.room
        .members
        .iter()
        .filter(|member| member.id != view.me.id)
        .flat_map(|member| {
            member
                .addons
                .iter()
                .filter(|offer| {
                    offer.digest == digest || (files.is_some() && offer.files.as_deref() == files)
                })
                .map(|offer| Holder {
                    peer: Peer {
                        name: member.name.clone(),
                        host: member.address.clone(),
                        port: offer.port,
                    },
                    digest: offer.digest.clone(),
                })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartOf {
    pub title: String,
    pub version: String,
    pub size: u64,
    pub target: Option<CartridgeRef>,
}

fn part_note(dir: &Path, digest: &str) -> PathBuf {
    dir.join(format!("{digest}.json"))
}

fn fetch_from_room(
    app: &AppHandle,
    session: &Session,
    offer: &RoomAddon,
    files: Option<&str>,
) -> crate::error::Result<AddonEntry> {
    let digest = offer.digest.as_str();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut running = downloads().lock_or_recover();
        if running.contains_key(digest) {
            return Err("that add-on is already downloading".into());
        }
        running.insert(digest.to_string(), Arc::clone(&cancel));
    }
    let dir = fetch_dir(app)?;
    let note = PartOf {
        title: offer.title.clone(),
        version: offer.version.clone(),
        size: offer.package.unwrap_or(offer.size),
        target: Some(session.cartridge().clone()),
    };
    let _ = std::fs::create_dir_all(&dir).and_then(|()| {
        std::fs::write(
            part_note(&dir, digest),
            serde_json::to_vec(&note).unwrap_or_default(),
        )
    });
    let got = {
        shelf::Ranked {
            kind: Kind::Addon,
            dir: &dir,
            cancel: &cancel,
            wait: crate::constants::ADDON_WAIT,
        }
        .download(
            &mut || {
                let view = session.view();
                (!view.ended).then(|| holders(&view, digest, files))
            },
            &shelf::connect_time,
        )
    };
    downloads().lock_or_recover().remove(digest);
    let (holder, path) = got?;
    let _ = std::fs::remove_file(part_note(&dir, digest));
    let _ = std::fs::remove_file(part_note(&dir, &holder.digest));
    let origin = Origin::Room {
        from: holder.peer.name,
    };
    let installed = with_store(app, |store| {
        store.install_addon_from(&path, crate::time::now_ms(), false, origin)
    });
    let _ = std::fs::remove_file(&path);
    installed
}

/// Uses a room member's offered add-on for this session, fetching it from the room first when
/// neither it nor the same files are held. A fetched add-on stays installed but switched off for
/// later sessions.
#[tauri::command(async)]
pub fn room_use_addon(app: AppHandle, digest: String) -> CommandResult<SessionView> {
    let session = current_session(&app).ok_or("no session is running")?;
    let view = session.view();
    let offer = view
        .room
        .members
        .iter()
        .filter(|member| member.id != view.me.id)
        .flat_map(|member| &member.addons)
        .find(|offer| offer.digest == digest)
        .cloned()
        .ok_or("nobody in the room offers that add-on")?;
    let files = offer.files.clone();
    let held = with_store(&app, |store| {
        Ok(store
            .addon_matching(&digest, files.as_deref())
            .map(|entry| (store.active_addon(entry), store.files_of(entry))))
    })?;
    let (active, files) = match held {
        Some(held) => held,
        None => {
            let entry = fetch_from_room(&app, &session, &offer, files.as_deref())?;
            with_store(&app, |store| {
                Ok((store.active_addon(&entry), entry.files.clone()))
            })?
        }
    };
    with_store(&app, |store| {
        store.mark_addons_used(std::slice::from_ref(&active), crate::time::now_ms())
    })?;
    session.use_addon(active, files);
    Ok(session.view())
}

#[tauri::command(async)]
pub fn room_move_addon(app: AppHandle, digest: String, up: bool) -> CommandResult<SessionView> {
    let session = current_session(&app).ok_or("no session is running")?;
    session.move_addon(&digest, up);
    Ok(session.view())
}

/// The host marks an add-on offered in the room as needed, or not.
#[tauri::command(async)]
pub fn room_require_addon(app: AppHandle, digest: String, needed: bool) -> CommandResult<()> {
    let session = current_session(&app).ok_or("no session is running")?;
    let view = session.view();
    if view.role != cabinet_cartridge::protocol::Role::Host {
        return Err("only the host chooses the room's add-ons".into());
    }
    let offer = view
        .room
        .members
        .iter()
        .flat_map(|member| &member.addons)
        .chain(&view.room.required)
        .find(|offer| offer.digest == digest)
        .cloned()
        .ok_or("nobody in the room offers that add-on")?;
    session.require_addon(offer, needed);
    Ok(())
}

#[tauri::command(async)]
pub fn room_addon_conflicts(app: AppHandle) -> CommandResult<Vec<Conflict>> {
    let session = current_session(&app).ok_or("no session is running")?;
    Ok(conflicts(&session.view().addons))
}

#[tauri::command(async)]
pub fn addon_conflicts(
    app: AppHandle,
    publisher: String,
    id: String,
) -> CommandResult<Vec<Conflict>> {
    let cartridge = CartridgeRef { publisher, id };
    Ok(with_store(&app, |store| {
        let manifest = store.manifest(&store.active_digest(&cartridge)?)?;
        Ok(conflicts(&store.session_addons(&cartridge, &manifest)))
    })?)
}

#[tauri::command(async)]
pub fn addon_move(app: AppHandle, publisher: String, id: String, up: bool) -> CommandResult<()> {
    let addon = CartridgeRef { publisher, id };
    let kept = with_store(&app, |store| {
        let target = store.addon(&addon).map(|entry| entry.target.clone());
        Ok(target.filter(|target| {
            store
                .registry()
                .addons
                .iter()
                .any(|entry| &entry.target == target && entry.keep)
        }))
    })?;
    if let Some(target) = &kept {
        ensure_closed(&app, target)?;
    }
    with_store(&app, |store| store.move_addon(&addon, up))?;
    if let Some(target) = &kept {
        sync_kept(&app, target)?;
    }
    Ok(())
}

#[tauri::command]
pub fn room_cancel_addon(digest: String) {
    if let Some(cancel) = downloads().lock_or_recover().get(&digest) {
        cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonPart {
    pub digest: String,
    pub done: u64,
    pub downloading: bool,
    pub of: Option<PartOf>,
}

/// Add-on downloads left part-way, and the ones running now.
#[tauri::command(async)]
pub fn addon_parts(app: AppHandle) -> CommandResult<Vec<AddonPart>> {
    let running = downloads().lock_or_recover().clone();
    let mut parts: BTreeMap<String, AddonPart> = running
        .keys()
        .map(|digest| {
            (
                digest.clone(),
                AddonPart {
                    digest: digest.clone(),
                    done: 0,
                    downloading: true,
                    of: None,
                },
            )
        })
        .collect();
    let dir = fetch_dir(&app)?;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("part") {
                continue;
            }
            let Some(digest) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if !shelf::valid_digest(digest) {
                continue;
            }
            let done = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            parts
                .entry(digest.to_string())
                .or_insert_with(|| AddonPart {
                    digest: digest.to_string(),
                    done: 0,
                    downloading: false,
                    of: None,
                })
                .done = done;
        }
    }
    for part in parts.values_mut() {
        part.of = std::fs::read(part_note(&dir, &part.digest))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    }
    Ok(parts.into_values().collect())
}

fn drop_part(dir: &Path, digest: &str) -> u64 {
    let part = dir.join(format!("{digest}.part"));
    let size = std::fs::metadata(&part).map(|meta| meta.len()).unwrap_or(0);
    let _ = std::fs::remove_file(part);
    let _ = std::fs::remove_file(part_note(dir, digest));
    size
}

#[tauri::command(async)]
pub fn addon_drop_part(app: AppHandle, digest: String) -> CommandResult<()> {
    if !shelf::valid_digest(&digest) {
        return Err("not an add-on digest".into());
    }
    if downloads().lock_or_recover().contains_key(&digest) {
        return Err("that add-on is downloading; cancel it first".into());
    }
    drop_part(&fetch_dir(&app)?, &digest);
    Ok(())
}

/// Removes add-ons fetched from rooms that are switched off and unused for `days`, and parts of
/// downloads untouched for as long.
#[tauri::command(async)]
pub fn addon_clean(app: AppHandle, days: u64) -> CommandResult<Cleaned> {
    let idle = days.saturating_mul(24 * 60 * 60 * 1000);
    let now = crate::time::now_ms();
    let keep: Vec<String> = current_session(&app)
        .map(|session| {
            session
                .view()
                .addons
                .iter()
                .map(|addon| addon.digest.clone())
                .collect()
        })
        .unwrap_or_default();
    let mut cleaned = with_store(&app, |store| store.clean_addons(now, idle, &keep))?;
    let dir = fetch_dir(&app)?;
    let running = downloads().lock_or_recover().clone();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("part") {
                continue;
            }
            let Some(digest) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age.as_millis() as u64 >= idle);
            if old && !running.contains_key(digest) {
                cleaned.bytes += drop_part(&dir, digest);
            }
        }
    }
    Ok(cleaned)
}

#[tauri::command(async)]
pub fn room_drop_addon(app: AppHandle, digest: String) -> CommandResult<SessionView> {
    let session = current_session(&app).ok_or("no session is running")?;
    session.drop_addon(&digest);
    Ok(session.view())
}
