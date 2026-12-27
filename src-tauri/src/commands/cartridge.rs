use crate::cartridge::assets::HttpFetch;
use crate::cartridge::catrust;
use crate::cartridge::detect;
use crate::cartridge::install::{self, Installer};
use crate::cartridge::privileged;
use crate::cartridge::registry::{self, CartridgeRef, Entry};
use crate::cartridge::room::RoomClient;
use crate::cartridge::runtime::{
    HostOptions, JoinOptions, Listen, Me, Prepared, Session, SessionView,
};
use crate::cartridge::shelf::Peer;
use crate::cartridge::store::{Installed, Store};
use crate::cartridge::trust::{
    self, Approval, Claim, Grant, Outlook, PublisherView, TrustedPublisher,
};
use crate::commands::config::load_config;
use crate::error::CommandResult;
use crate::sync::MutexExt;
use cabinet_cartridge::manifest::{AddonSlot, Capabilities, Look, Setting};
use cabinet_cartridge::{archive, Platform, Version};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

pub const SESSION_EVENT: &str = "cartridge://session";

#[derive(Default)]
pub struct Cartridges {
    store: Mutex<Option<Store>>,
    session: Mutex<Option<Arc<Session>>>,
}

pub(crate) fn cabinet_version() -> Version {
    env!("CARGO_PKG_VERSION")
        .parse()
        .expect("the package version is semver")
}

fn platform() -> crate::error::Result<Platform> {
    Platform::current().ok_or_else(|| {
        format!(
            "cartridges are not available for {}-{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
        .into()
    })
}

pub(crate) fn with_store<T>(
    app: &AppHandle,
    work: impl FnOnce(&mut Store) -> crate::error::Result<T>,
) -> crate::error::Result<T> {
    let state = app.state::<Cartridges>();
    let mut guard = state.store.lock_or_recover();
    if guard.is_none() {
        let root = app
            .path()
            .app_data_dir()
            .map_err(|err| format!("cannot resolve the data dir: {err}"))?;
        *guard = Some(Store::open(root)?);
    }
    work(guard.as_mut().expect("store opened above"))
}

pub(crate) fn current_session(app: &AppHandle) -> Option<Arc<Session>> {
    app.state::<Cartridges>()
        .session
        .lock_or_recover()
        .clone()
        .filter(|session| !session.is_ended())
}

pub(crate) fn busy(app: &AppHandle) -> bool {
    current_session(app).is_some()
}

fn in_use(app: &AppHandle) -> BTreeSet<String> {
    current_session(app)
        .map(|session| BTreeSet::from([session.digest().to_string()]))
        .unwrap_or_default()
}

fn settle(app: &AppHandle) {
    if busy(app) {
        return;
    }
    let in_use = in_use(app);
    let settled = with_store(app, |store| {
        store.settle()?;
        store.prune(crate::time::now_ms(), &in_use)
    });
    if let Err(err) = settled {
        log::warn!("cannot settle the cartridge store: {err}");
    }
}

fn log_dir(app: &AppHandle) -> crate::error::Result<PathBuf> {
    let _ = crate::logging::prune_sessions(app);
    crate::logging::create_session_dir(app)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspection {
    pub id: String,
    pub version: Version,
    pub title: String,
    pub description: Option<String>,
    pub digest: String,
    pub publisher: String,
    pub trust: PublisherView,
    pub claim: Option<Claim>,
    pub platforms: Vec<Platform>,
    pub available: bool,
    pub capabilities: Capabilities,
    pub capability_lines: Vec<String>,
    pub outlook: Outlook,
    pub settings: Vec<Setting>,
    pub missing: Vec<String>,
    pub look: Option<Look>,
    pub installed: bool,
}

#[tauri::command(async)]
pub fn cartridge_inspect(app: AppHandle, path: PathBuf) -> CommandResult<Inspection> {
    Ok(inspect_file(&app, &path)?)
}

pub(crate) fn inspect_file(app: &AppHandle, path: &Path) -> crate::error::Result<Inspection> {
    let inspected = archive::inspect(path, Some(&cabinet_version()))?;
    let manifest = inspected.manifest;
    let cartridge = CartridgeRef::new(inspected.publisher.as_ref(), &manifest.id);
    let publisher = inspected.publisher.as_ref();
    let (installed, trust, claim, outlook, mut settings) = with_store(app, |store| {
        let registry = store.registry();
        let entry = registry.entry(&cartridge);
        Ok((
            entry.is_some_and(|entry| entry.held(&inspected.digest).is_some()),
            registry.publisher_view(publisher),
            registry.claim(publisher, manifest.publisher_name.as_deref()),
            registry.outlook(&cartridge, publisher, &manifest.capabilities),
            entry
                .map(|entry| entry.settings.clone())
                .unwrap_or_default(),
        ))
    })?;
    let platform = Platform::current().filter(|platform| manifest.supports(*platform));
    if let Some(platform) = platform {
        detect::fill(&manifest, platform, &mut settings);
    }
    Ok(Inspection {
        available: platform.is_some(),
        missing: registry::missing_required(&manifest, &settings),
        id: manifest.id,
        version: manifest.version,
        title: manifest.title,
        description: manifest.description,
        digest: inspected.digest,
        publisher: cartridge.publisher,
        trust,
        claim,
        platforms: manifest.platforms,
        capability_lines: trust::describe(&manifest.capabilities),
        outlook,
        capabilities: manifest.capabilities,
        settings: manifest.settings,
        look: manifest.look,
        installed,
    })
}

pub(crate) fn install_file(
    app: &AppHandle,
    path: &Path,
    settings: Option<Map<String, Value>>,
    approval: &Approval,
) -> crate::error::Result<Installed> {
    let platform = platform()?;
    let log_dir = log_dir(app)?;
    let busy = busy(app);
    let installed = with_store(app, |store| {
        Installer {
            store,
            cabinet: cabinet_version(),
            platform,
            fetch: &HttpFetch,
            log_dir,
            now: crate::time::now_ms(),
            busy,
            trust: catrust::system().as_deref(),
        }
        .install(path, settings, approval)
    })?;
    super::shortcuts::refresh(app);
    Ok(installed)
}

#[tauri::command(async)]
pub fn cartridge_install(
    app: AppHandle,
    path: PathBuf,
    settings: Option<Map<String, Value>>,
    approval: Option<Approval>,
) -> CommandResult<Installed> {
    Ok(install_file(
        &app,
        &path,
        settings,
        &approval.unwrap_or_default(),
    )?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub entry: Entry,
    pub trust: PublisherView,
    pub grant: Grant,
    pub title: Option<String>,
    pub look: Option<Look>,
    pub settings_schema: Vec<Setting>,
    pub addon_slots: Vec<AddonSlot>,
}

#[tauri::command(async)]
pub fn cartridge_list(app: AppHandle) -> CommandResult<Vec<Listed>> {
    Ok(with_store(&app, |store| {
        Ok(store
            .registry()
            .entries
            .iter()
            .map(|entry| {
                let manifest = entry
                    .active
                    .as_deref()
                    .and_then(|digest| store.manifest(digest).ok());
                Listed {
                    entry: entry.clone(),
                    trust: store
                        .registry()
                        .publisher_view(entry.publisher_key.as_ref()),
                    grant: store.grant(entry),
                    title: manifest.as_ref().map(|manifest| manifest.title.clone()),
                    look: manifest.as_ref().and_then(|manifest| manifest.look.clone()),
                    addon_slots: manifest
                        .as_ref()
                        .map(|manifest| manifest.addons.clone())
                        .unwrap_or_default(),
                    settings_schema: manifest
                        .map(|manifest| manifest.settings)
                        .unwrap_or_default(),
                }
            })
            .collect())
    })?)
}

#[tauri::command(async)]
pub fn cartridge_set_settings(
    app: AppHandle,
    publisher: String,
    id: String,
    settings: Map<String, Value>,
) -> CommandResult<()> {
    let cartridge = CartridgeRef { publisher, id };
    Ok(with_store(&app, |store| {
        store.set_settings(&cartridge, settings)
    })?)
}

#[tauri::command(async)]
pub fn cartridge_uninstall(
    app: AppHandle,
    publisher: String,
    id: String,
) -> CommandResult<Vec<String>> {
    let cartridge = CartridgeRef { publisher, id };
    if current_session(&app).is_some_and(|session| session.cartridge() == &cartridge) {
        return Err("stop the session before uninstalling its cartridge".into());
    }
    let kept = with_store(&app, |store| {
        Ok(!store.kept_plan(&cartridge, false)?.is_empty())
    })?;
    if kept {
        super::addons::ensure_closed(&app, &cartridge)?;
        let notes = with_store(&app, |store| store.apply_kept(&cartridge, false))?;
        for note in notes {
            log::warn!("{note}");
        }
    }
    let platform = platform()?;
    let log_dir = log_dir(&app)?;
    let problems = with_store(&app, |store| {
        install::uninstall(
            store,
            &cartridge,
            platform,
            &log_dir,
            privileged::system().as_deref(),
            catrust::system().as_deref(),
        )
    })?;
    super::shortcuts::refresh(&app);
    Ok(problems)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublisherListed {
    pub fingerprint: String,
    pub name: String,
    pub trusted_at: u64,
    pub goes_by: Option<String>,
}

#[tauri::command(async)]
pub fn cartridge_publishers(app: AppHandle) -> CommandResult<Vec<PublisherListed>> {
    Ok(with_store(&app, |store| {
        Ok(store
            .registry()
            .publishers
            .iter()
            .map(|publisher: &TrustedPublisher| PublisherListed {
                fingerprint: publisher.key.fingerprint(),
                name: publisher.name.clone(),
                trusted_at: publisher.trusted_at,
                goes_by: publisher.goes_by.clone(),
            })
            .collect())
    })?)
}

#[tauri::command(async)]
pub fn cartridge_trust_publisher(
    app: AppHandle,
    publisher: String,
    name: String,
) -> CommandResult<()> {
    Ok(with_store(&app, |store| {
        store.trust_publisher(&publisher, &name, crate::time::now_ms())?;
        reconcile_cas(store, true)
    })?)
}

#[tauri::command(async)]
pub fn cartridge_forget_publisher(app: AppHandle, publisher: String) -> CommandResult<()> {
    Ok(with_store(&app, |store| {
        store.forget_publisher(&publisher)?;
        reconcile_cas(store, false)
    })?)
}

#[tauri::command(async)]
pub fn cartridge_approve_capabilities(
    app: AppHandle,
    publisher: String,
    id: String,
) -> CommandResult<()> {
    let cartridge = CartridgeRef { publisher, id };
    Ok(with_store(&app, |store| {
        store.approve_capabilities(&cartridge)?;
        reconcile_ca(store, &cartridge)
    })?)
}

#[tauri::command(async)]
pub fn cartridge_trust_ca(app: AppHandle, publisher: String, id: String) -> CommandResult<()> {
    let cartridge = CartridgeRef { publisher, id };
    Ok(with_store(&app, |store| reconcile_ca(store, &cartridge))?)
}

fn reconcile_ca(store: &mut Store, cartridge: &CartridgeRef) -> crate::error::Result<()> {
    match catrust::system() {
        Some(trust) => catrust::reconcile(store, cartridge, &*trust, true, crate::time::now_ms()),
        None => Ok(()),
    }
}

fn reconcile_cas(store: &mut Store, add: bool) -> crate::error::Result<()> {
    let Some(trust) = catrust::system() else {
        return Ok(());
    };
    let problems = catrust::reconcile_all(store, &*trust, add, crate::time::now_ms());
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; ").into())
    }
}

pub fn reconcile_cas_on_startup(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = with_store(&app, |store| reconcile_cas(store, false)) {
            log::warn!("cannot tidy trusted certificate authorities: {err}");
        }
    });
}

struct Local {
    me: Me,
    address: String,
    port: u16,
    provider: Option<crate::net::SharedProvider>,
}

fn local(app: &AppHandle, loopback: bool) -> crate::error::Result<Local> {
    let cfg = load_config(app)?;
    let provider = crate::net::provider(&cfg).ok();
    let node = provider
        .as_ref()
        .and_then(|provider| provider.self_node().ok().flatten());
    let identity = node.as_ref().and_then(crate::net::local_identity);
    let id = match (identity, loopback) {
        (Some(identity), _) => identity.member_id(),
        (None, true) => crate::net::Identity::new("local", crate::env::instance()).member_id(),
        (None, false) => {
            return Err("the tailnet is not available; hosting needs a tailnet address".into())
        }
    };
    let name = crate::config::player_name(&cfg, node.as_ref().map(|node| node.hostname.as_str()));
    let tailnet = node
        .as_ref()
        .and_then(|node| node.ip.parse::<Ipv4Addr>().ok());
    let address = if loopback {
        Ipv4Addr::LOCALHOST.to_string()
    } else {
        tailnet
            .ok_or("the tailnet is not available; hosting needs a tailnet address")?
            .to_string()
    };
    Ok(Local {
        me: Me { id, name },
        address,
        port: cfg.beacon_port,
        provider,
    })
}

fn observer(app: &AppHandle) -> crate::cartridge::runtime::Observer {
    let app = app.clone();
    Arc::new(move |view: &SessionView| {
        let _ = app.emit(SESSION_EVENT, view);
    })
}

fn install_session(app: &AppHandle, session: Session) -> SessionView {
    let view = session.view();
    with_store(app, |store| {
        let cartridge = session.cartridge().clone();
        let digest = session.digest().to_string();
        store.update(&cartridge, |entry| {
            entry.mark_used_by_room(&digest, crate::time::now_ms());
            Ok(())
        })
    })
    .unwrap_or_else(|err| log::warn!("cannot record the room's build: {err}"));
    *app.state::<Cartridges>().session.lock_or_recover() = Some(Arc::new(session));
    view
}

/// Where this Cabinet opens a room, so friends can reach it; an error when it is not on the tailnet.
fn listen(app: &AppHandle, local: &Local) -> crate::error::Result<Listen> {
    let provider = local.provider.clone();
    let verify = Arc::new(move |member_id: &str, address: IpAddr| {
        let node_id = member_id.split('#').next().unwrap_or(member_id);
        provider.as_ref().is_some_and(|provider| {
            provider
                .address(node_id)
                .ok()
                .flatten()
                .is_some_and(|known| known == address.to_string())
        })
    });
    let (addresses, problem) = super::shelf::ensure_listening(app)?;
    if !addresses
        .iter()
        .any(|address| address.ip().to_string() == local.address)
    {
        match problem {
            Some(err) => log::warn!("cannot host on {}: {err}", local.address),
            None => log::warn!("cannot host: not listening on {}", local.address),
        }
        return Err("This computer isn't on the tailnet right now, so friends couldn't reach your room. Check that Tailscale is running and signed in, then try again.".into());
    }
    Ok(Listen {
        router: super::shelf::router(app),
        addresses,
        address: local.address.clone(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        verify,
    })
}

#[tauri::command(async)]
pub fn cartridge_host(
    app: AppHandle,
    publisher: String,
    id: String,
    loopback: Option<bool>,
) -> CommandResult<SessionView> {
    if busy(&app) {
        return Err("a session is already running".into());
    }
    settle(&app);
    let local = local(&app, loopback.unwrap_or(false))?;
    let cartridge = CartridgeRef { publisher, id };
    super::addons::settle_kept(&app, &cartridge);
    let prepared = with_store(&app, |store| {
        let prepared = Prepared::from_store(store, &cartridge, None, platform()?)?;
        store.mark_addons_used(&prepared.addons, crate::time::now_ms())?;
        Ok(prepared)
    })?;
    let session = Session::host(
        prepared,
        local.me.clone(),
        HostOptions {
            listen: listen(&app, &local)?,
            log_dir: log_dir(&app)?,
            helper: privileged::system(),
            shelf_port: local.port,
        },
        observer(&app),
    )?;
    log::info!(
        "hosting {} on {:?}",
        session.cartridge(),
        session.addresses()
    );
    Ok(install_session(&app, session))
}

/// Before joining: `None` when the room's build is held or signed by a trusted publisher (joining
/// fetches it), otherwise that build staged for the add screen, so nothing from an unknown or
/// unsigned publisher runs before the player has looked at it.
#[tauri::command(async)]
pub fn room_review(
    app: AppHandle,
    host: String,
    port: Option<u16>,
    loopback: Option<bool>,
) -> CommandResult<Option<super::shelf::Staged>> {
    let port = port.unwrap_or(local(&app, loopback.unwrap_or(false))?.port);
    let client = RoomClient::new(&host, port);
    client.hello()?;
    let room = client.room(None)?.cartridge;
    let cartridge = CartridgeRef {
        publisher: room.publisher.clone(),
        id: room.id.clone(),
    };
    let ready = with_store(&app, |store| {
        let registry = store.registry();
        Ok(registry
            .entry(&cartridge)
            .is_some_and(|entry| entry.held(&room.digest).is_some())
            || registry.trusted(&room.publisher).is_some())
    })?;
    if ready {
        return Ok(None);
    }
    let holder = Peer {
        name: "the host".to_string(),
        host,
        port,
    };
    Ok(Some(super::shelf::stage(&app, &[holder], &room.digest)?))
}

#[tauri::command(async)]
pub fn cartridge_join(
    app: AppHandle,
    host: String,
    port: Option<u16>,
    loopback: Option<bool>,
) -> CommandResult<SessionView> {
    if busy(&app) {
        return Err("a session is already running".into());
    }
    settle(&app);
    let local = local(&app, loopback.unwrap_or(false))?;
    let platform = platform()?;
    let prepare_app = app.clone();
    let port = port.unwrap_or(local.port);
    let holder = Peer {
        name: "the host".to_string(),
        host: host.clone(),
        port,
    };
    let takeover = listen(&app, &local)
        .inspect_err(|err| log::info!("this Cabinet cannot take the room over: {err}"))
        .ok();
    let session = Session::join(
        move |room| {
            let cartridge = CartridgeRef {
                publisher: room.publisher.clone(),
                id: room.id.clone(),
            };
            let held = with_store(&prepare_app, |store| {
                Ok(store
                    .registry()
                    .entry(&cartridge)
                    .is_some_and(|entry| entry.held(&room.digest).is_some()))
            })?;
            if !held {
                log::info!("fetching the room's build of {cartridge} from the host");
                super::shelf::fetch_trusted_and_install(&prepare_app, &[holder], &room.digest)?;
            }
            super::addons::settle_kept(&prepare_app, &cartridge);
            with_store(&prepare_app, |store| {
                let prepared =
                    Prepared::from_store(store, &cartridge, Some(&room.digest), platform)?;
                store.mark_addons_used(&prepared.addons, crate::time::now_ms())?;
                Ok(prepared)
            })
        },
        local.me,
        JoinOptions {
            host,
            port,
            log_dir: log_dir(&app)?,
            helper: privileged::system(),
            shelf_port: local.port,
            takeover,
        },
        observer(&app),
    )?;
    Ok(install_session(&app, session))
}

fn session(app: &AppHandle) -> crate::error::Result<Arc<Session>> {
    current_session(app).ok_or_else(|| "no session is running".into())
}

#[tauri::command]
pub async fn cartridge_start(app: AppHandle) -> CommandResult<()> {
    let session = session(&app)?;
    Ok(session.start().await?)
}

#[tauri::command]
pub fn cartridge_action(app: AppHandle, id: String) -> CommandResult<()> {
    session(&app)?.action(&id);
    Ok(())
}

#[tauri::command]
pub async fn cartridge_stop(app: AppHandle) -> CommandResult<Option<SessionView>> {
    let session = app.state::<Cartridges>().session.lock_or_recover().clone();
    let Some(session) = session else {
        return Ok(None);
    };
    session.stop().await;
    let view = session.view();
    let settle_app = app.clone();
    crate::tasks::blocking(move || settle(&settle_app)).await;
    Ok(Some(view))
}

#[tauri::command]
pub fn cartridge_session(app: AppHandle) -> Option<SessionView> {
    app.state::<Cartridges>()
        .session
        .lock_or_recover()
        .as_ref()
        .map(|session| session.view())
}

pub fn stop_on_exit(app: &AppHandle) {
    let session = app.state::<Cartridges>().session.lock_or_recover().take();
    if let Some(session) = session {
        tauri::async_runtime::block_on(session.stop());
    }
}
