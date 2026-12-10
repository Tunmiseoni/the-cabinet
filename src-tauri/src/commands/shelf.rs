use crate::beacon::{Beacon, Router};
use crate::cartridge::registry::{CartridgeRef, Waiting, UNSIGNED};
use crate::cartridge::shelf::{
    self, AddonOffer, Looked, Offer, OpenRoom, Peer, ShelfReply, Source,
};
use crate::cartridge::store::Installed;
use crate::cartridge::trust::{Approval, Outlook, Standing};
use crate::commands::cartridge::{
    busy, cabinet_version, current_session, inspect_file, install_file, with_store, Inspection,
};
use crate::commands::config::load_config;
use crate::error::{CabinetError, CommandResult};
use crate::sync::MutexExt;
use cabinet_cartridge::archive;
use cabinet_cartridge::protocol::Role;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};

const WAITING_DIR: &str = "waiting";
const FETCH_DIR: &str = "fetch";
const STAGED_DIR: &str = "staged";

#[derive(Default)]
pub struct Shelf {
    router: Arc<Router>,
    listening: Mutex<Option<Listening>>,
    last_error: Mutex<Option<String>>,
    failed: Mutex<BTreeMap<String, String>>,
}

struct Listening {
    port: u16,
    loopback: Beacon,
    tailnet: Option<(Ipv4Addr, Beacon)>,
}

impl Listening {
    fn addresses(&self) -> Vec<SocketAddr> {
        let mut addresses = self.loopback.local_addresses();
        if let Some((_, beacon)) = &self.tailnet {
            addresses.extend(beacon.local_addresses());
        }
        addresses
    }
}

struct AppSource(AppHandle);

impl Source for AppSource {
    fn reply(&self) -> ShelfReply {
        ShelfReply {
            protocol: shelf::PROTOCOL,
            app: env!("CARGO_PKG_VERSION").to_string(),
            items: with_store(&self.0, |store| Ok(shelf::adverts(store))).unwrap_or_default(),
            room: current_session(&self.0)
                .map(|session| session.view())
                .filter(|view| view.role == Role::Host)
                .and_then(|view| OpenRoom::of(&view.room)),
            addons: with_store(&self.0, |store| Ok(shelf::addon_adverts(store)))
                .unwrap_or_default(),
        }
    }

    fn addon_archive(&self, digest: &str) -> Option<PathBuf> {
        with_store(&self.0, |store| Ok(store.shareable_addon(digest)))
            .ok()
            .flatten()
    }

    fn archive(&self, digest: &str) -> Option<PathBuf> {
        let rooms: BTreeSet<String> = current_session(&self.0)
            .map(|session| session.digest().to_string())
            .into_iter()
            .collect();
        with_store(&self.0, |store| Ok(shelf::servable(store, digest, &rooms)))
            .ok()
            .flatten()
    }
}

pub fn router(app: &AppHandle) -> Arc<Router> {
    Arc::clone(&app.state::<Shelf>().router)
}

pub fn ensure_listening(
    app: &AppHandle,
) -> crate::error::Result<(Vec<SocketAddr>, Option<CabinetError>)> {
    let cfg = load_config(app)?;
    let port = cfg.beacon_port;
    let tailnet = crate::net::provider(&cfg)
        .ok()
        .and_then(|provider| provider.self_address())
        .and_then(|address| address.parse::<Ipv4Addr>().ok())
        .filter(|address| !address.is_loopback());
    let state = app.state::<Shelf>();
    let handler = state.router.handler();
    let mut listening = state.listening.lock_or_recover();
    if listening
        .as_ref()
        .is_some_and(|current| current.port != port)
    {
        if let Some(old) = listening.take() {
            old.loopback.stop();
            if let Some((_, beacon)) = old.tailnet {
                beacon.stop();
            }
        }
    }
    if listening.is_none() {
        let loopback = Beacon::serve(&[IpAddr::V4(Ipv4Addr::LOCALHOST)], port, handler.clone())?;
        log::info!(
            "listening for rooms and the shelf on {:?}",
            loopback.local_addresses()
        );
        *listening = Some(Listening {
            port,
            loopback,
            tailnet: None,
        });
    }
    let current = listening.as_mut().expect("bound above");
    let bound = current.tailnet.as_ref().map(|(address, _)| *address);
    let mut problem = None;
    if bound != tailnet {
        if let Some((_, beacon)) = current.tailnet.take() {
            beacon.stop();
        }
        if let Some(address) = tailnet {
            match Beacon::serve(&[IpAddr::V4(address)], port, handler) {
                Ok(beacon) => {
                    log::info!(
                        "listening for rooms and the shelf on {:?}",
                        beacon.local_addresses()
                    );
                    current.tailnet = Some((address, beacon));
                }
                Err(err) => problem = Some(err),
            }
        }
    }
    Ok((current.addresses(), problem))
}

fn listen_quietly(app: &AppHandle) {
    let state = app.state::<Shelf>();
    let problem = match ensure_listening(app) {
        Ok((_, problem)) => problem.map(|err| err.to_string()),
        Err(err) => Some(err.to_string()),
    };
    let mut last = state.last_error.lock_or_recover();
    if problem != *last {
        if let Some(problem) = &problem {
            log::warn!("{problem}");
        }
        *last = problem;
    }
}

pub fn start(app: &AppHandle) {
    let state = app.state::<Shelf>();
    state
        .router
        .set_shelf(Some(shelf::handler(Arc::new(AppSource(app.clone())))));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let first = app.clone();
        crate::tasks::blocking(move || listen_quietly(&first)).await;
        crate::tasks::poll_blocking(crate::constants::SHELF_POLL, app, tick).await;
    });
}

fn tick(app: &mut AppHandle) -> ControlFlow<()> {
    listen_quietly(app);
    update_pass(app);
    ControlFlow::Continue(())
}

fn parse_host(host: &str, port: u16) -> Peer {
    let (address, port) = match host.rsplit_once(':') {
        Some((address, given)) if !address.contains(':') => {
            (address.to_string(), given.parse().unwrap_or(port))
        }
        _ => (host.to_string(), port),
    };
    Peer {
        name: host.to_string(),
        host: address,
        port,
    }
}

pub(crate) fn peers(
    app: &AppHandle,
    hosts: Option<Vec<String>>,
) -> crate::error::Result<Vec<Peer>> {
    let cfg = load_config(app)?;
    if let Some(hosts) = hosts {
        return Ok(hosts
            .iter()
            .map(|host| parse_host(host, cfg.beacon_port))
            .collect());
    }
    let provider = crate::net::provider(&cfg)?;
    Ok(provider
        .peers()?
        .into_iter()
        .filter(|node| node.online && !node.ip.trim().is_empty())
        .map(|node| Peer {
            name: node.hostname,
            host: node.ip,
            port: cfg.beacon_port,
        })
        .collect())
}

fn shelf_path(app: &AppHandle, dir: &str, digest: &str) -> crate::error::Result<PathBuf> {
    with_store(app, |store| {
        Ok(store
            .shelf_dir()
            .join(dir)
            .join(format!("{digest}.{}", archive::EXTENSION)))
    })
}

pub fn fetch_and_install(
    app: &AppHandle,
    holders: &[Peer],
    digest: &str,
    settings: Option<Map<String, Value>>,
    approval: &Approval,
) -> crate::error::Result<Installed> {
    let path = shelf_path(app, FETCH_DIR, digest)?;
    shelf::download(holders, digest, &path)?;
    let installed = install_file(app, &path, settings, approval);
    let _ = std::fs::remove_file(&path);
    installed
}

/// Fetches a room's build for a joiner, but installs it only when a trusted publisher signed it:
/// anything else is looked at first (`room_review`), since installing it means running its code.
pub fn fetch_trusted_and_install(
    app: &AppHandle,
    holders: &[Peer],
    digest: &str,
) -> crate::error::Result<Installed> {
    let path = shelf_path(app, FETCH_DIR, digest)?;
    shelf::download(holders, digest, &path)?;
    let installed = refuse_untrusted(app, &path)
        .and_then(|()| install_file(app, &path, None, &Approval::default()));
    let _ = std::fs::remove_file(&path);
    installed
}

fn refuse_untrusted(app: &AppHandle, path: &std::path::Path) -> crate::error::Result<()> {
    let inspected = archive::inspect(path, Some(&cabinet_version()))?;
    let trusted = with_store(app, |store| {
        Ok(store.registry().is_trusted(inspected.publisher.as_ref()))
    })?;
    if trusted {
        return Ok(());
    }
    Err(format!(
        "{} is {}; look at it and add it to your shelf before joining",
        inspected.manifest.title,
        if inspected.publisher.is_some() {
            "from a publisher you don't trust"
        } else {
            "unsigned"
        }
    )
    .into())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    #[serde(flatten)]
    pub offer: Offer,
    pub standing: Standing,
    pub publisher_name: Option<String>,
    pub held: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfView {
    pub offers: Vec<OfferView>,
    pub peers: Vec<Looked>,
    pub addons: Vec<AddonOfferView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonOfferView {
    #[serde(flatten)]
    pub offer: AddonOffer,
    pub standing: Standing,
    pub publisher_name: Option<String>,
    pub held: bool,
}

#[tauri::command(async)]
pub fn shelf_browse(app: AppHandle, hosts: Option<Vec<String>>) -> CommandResult<ShelfView> {
    let (offers, addon_offers, looked) = shelf::browse_all(&peers(&app, hosts)?);
    let addons = with_store(&app, |store| {
        let registry = store.registry();
        Ok(addon_offers
            .into_iter()
            .map(|offer| {
                let trusted = registry.trusted(&offer.advert.publisher);
                AddonOfferView {
                    standing: standing(&offer.advert.publisher, trusted.is_some()),
                    publisher_name: trusted.map(|trusted| trusted.name.clone()),
                    held: store.addon_by_digest(&offer.advert.digest).is_some(),
                    offer,
                }
            })
            .collect())
    })?;
    let offers = with_store(&app, |store| {
        let registry = store.registry();
        Ok(offers
            .into_iter()
            .map(|offer| {
                let trusted = registry.trusted(&offer.publisher);
                let standing = standing(&offer.publisher, trusted.is_some());
                let held = registry
                    .entry(&CartridgeRef {
                        publisher: offer.publisher.clone(),
                        id: offer.id.clone(),
                    })
                    .is_some_and(|entry| entry.held(&offer.digest).is_some());
                OfferView {
                    publisher_name: trusted.map(|trusted| trusted.name.clone()),
                    standing,
                    held,
                    offer,
                }
            })
            .collect())
    })?;
    Ok(ShelfView {
        offers,
        peers: looked,
        addons,
    })
}

fn standing(publisher: &str, trusted: bool) -> Standing {
    if publisher == UNSIGNED {
        Standing::Unsigned
    } else if trusted {
        Standing::Trusted
    } else {
        Standing::Unknown
    }
}

fn pick<'a>(
    offers: &'a [Offer],
    publisher: &str,
    id: &str,
    digest: Option<&str>,
) -> crate::error::Result<&'a Offer> {
    match digest {
        Some(digest) => offers
            .iter()
            .find(|offer| offer.digest == digest && offer.publisher == publisher && offer.id == id),
        None => shelf::newest(offers, publisher, id),
    }
    .ok_or_else(|| format!("nobody online shares {id} by {publisher}").into())
}

#[tauri::command(async)]
pub fn shelf_fetch(
    app: AppHandle,
    publisher: String,
    id: String,
    digest: Option<String>,
    hosts: Option<Vec<String>>,
    settings: Option<Map<String, Value>>,
    approval: Option<Approval>,
) -> CommandResult<Installed> {
    let (offers, _) = shelf::browse(&peers(&app, hosts)?);
    let offer = pick(&offers, &publisher, &id, digest.as_deref())?;
    Ok(fetch_and_install(
        &app,
        &offer.holders,
        &offer.digest,
        settings,
        &approval.unwrap_or_default(),
    )?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Staged {
    pub path: PathBuf,
    pub inspection: Inspection,
}

#[tauri::command(async)]
pub fn shelf_stage(
    app: AppHandle,
    publisher: String,
    id: String,
    digest: Option<String>,
    hosts: Option<Vec<String>>,
) -> CommandResult<Staged> {
    let (offers, _) = shelf::browse(&peers(&app, hosts)?);
    let offer = pick(&offers, &publisher, &id, digest.as_deref())?;
    Ok(stage(&app, &offer.holders, &offer.digest)?)
}

/// Downloads a build into the staging folder for the add screen to show before anything installs.
pub fn stage(app: &AppHandle, holders: &[Peer], digest: &str) -> crate::error::Result<Staged> {
    let path = shelf_path(app, STAGED_DIR, digest)?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
    shelf::download(holders, digest, &path)?;
    let inspection = inspect_file(app, &path)?;
    Ok(Staged { path, inspection })
}

#[tauri::command(async)]
pub fn shelf_accept_update(
    app: AppHandle,
    publisher: String,
    id: String,
) -> CommandResult<Installed> {
    let cartridge = CartridgeRef { publisher, id };
    let waiting = with_store(&app, |store| Ok(store.entry(&cartridge)?.waiting.clone()))?
        .ok_or_else(|| format!("no update of {cartridge} is waiting"))?;
    let path = shelf_path(&app, WAITING_DIR, &waiting.digest)?;
    let installed = install_file(
        &app,
        &path,
        None,
        &Approval {
            trust_publisher: None,
            capabilities: true,
        },
    )?;
    with_store(&app, |store| {
        store.update(&cartridge, |entry| {
            entry.waiting = None;
            Ok(())
        })
    })?;
    let _ = std::fs::remove_file(&path);
    Ok(installed)
}

#[tauri::command(async)]
pub fn cartridge_pin(
    app: AppHandle,
    publisher: String,
    id: String,
    digest: Option<String>,
) -> CommandResult<()> {
    let cartridge = CartridgeRef { publisher, id };
    let busy = busy(&app);
    Ok(with_store(&app, |store| {
        store.update(&cartridge, |entry| {
            if let Some(digest) = &digest {
                if entry.held(digest).is_none() {
                    return Err(format!("{cartridge} has no build {digest}").into());
                }
            }
            entry.pinned = digest;
            if !busy {
                entry.settle_active();
            }
            Ok(())
        })
    })?)
}

#[tauri::command(async)]
pub fn cartridge_set_private(
    app: AppHandle,
    publisher: String,
    id: String,
    private: bool,
) -> CommandResult<()> {
    let cartridge = CartridgeRef { publisher, id };
    Ok(with_store(&app, |store| {
        store.update(&cartridge, |entry| {
            entry.private = private;
            Ok(())
        })
    })?)
}

fn update_pass(app: &AppHandle) {
    if let Err(err) = try_update_pass(app) {
        log::debug!("shelf update pass: {err}");
    }
}

fn try_update_pass(app: &AppHandle) -> crate::error::Result<()> {
    tidy_waiting(app)?;
    let peers = peers(app, None)?;
    if peers.is_empty() {
        return Ok(());
    }
    let (offers, _) = shelf::browse(&peers);
    let state = app.state::<Shelf>();
    let failed: BTreeSet<String> = state.failed.lock_or_recover().keys().cloned().collect();
    let candidates = with_store(app, |store| {
        Ok(shelf::updates(store.registry(), &offers, &failed))
    })?;
    for (cartridge, offer) in candidates {
        if let Err(err) = take_update(app, &cartridge, &offer) {
            log::warn!("cannot update {cartridge} to {}: {err}", offer.version);
            state
                .failed
                .lock_or_recover()
                .insert(offer.digest.clone(), err.to_string());
        }
    }
    Ok(())
}

fn take_update(
    app: &AppHandle,
    cartridge: &CartridgeRef,
    offer: &Offer,
) -> crate::error::Result<()> {
    let path = shelf_path(app, WAITING_DIR, &offer.digest)?;
    shelf::download(&offer.holders, &offer.digest, &path)?;
    let inspected = archive::inspect(&path, Some(&cabinet_version()))?;
    let outlook = with_store(app, |store| {
        Ok(store.registry().outlook(
            cartridge,
            inspected.publisher.as_ref(),
            &inspected.manifest.capabilities,
        ))
    })?;
    if outlook == Outlook::NeedsApproval {
        log::info!(
            "{cartridge} {} asks for different capabilities; it waits for approval",
            offer.version
        );
        return with_store(app, |store| {
            store.update(cartridge, |entry| {
                entry.waiting = Some(Waiting {
                    version: offer.version.clone(),
                    digest: offer.digest.clone(),
                    seen_at: crate::time::now_ms(),
                });
                Ok(())
            })
        });
    }
    let installed = install_file(app, &path, None, &Approval::default());
    let _ = std::fs::remove_file(&path);
    let installed = installed?;
    log::info!(
        "updated {cartridge} to {} from the shelf{}",
        installed.version,
        if busy(app) {
            " (active after the session)"
        } else {
            ""
        }
    );
    Ok(())
}

fn tidy_waiting(app: &AppHandle) -> crate::error::Result<()> {
    let (dir, keep) = with_store(app, |store| {
        let mut keep = BTreeSet::new();
        let mut stale = Vec::new();
        for entry in &store.registry().entries {
            let Some(waiting) = &entry.waiting else {
                continue;
            };
            if entry
                .newest()
                .is_some_and(|held| held.version >= waiting.version)
            {
                stale.push(entry.cartridge.clone());
            } else {
                keep.insert(format!("{}.{}", waiting.digest, archive::EXTENSION));
            }
        }
        for cartridge in stale {
            store.update(&cartridge, |entry| {
                entry.waiting = None;
                Ok(())
            })?;
        }
        Ok((store.shelf_dir().join(WAITING_DIR), keep))
    })?;
    let Ok(listing) = std::fs::read_dir(&dir) else {
        return Ok(());
    };
    for file in listing.flatten() {
        let name = file.file_name().to_string_lossy().to_string();
        if !keep.contains(&name) {
            let _ = std::fs::remove_file(file.path());
        }
    }
    Ok(())
}
