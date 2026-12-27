use crate::net::{self, Network, PeerHealth};
use tauri::AppHandle;

pub(crate) mod addons;
pub(crate) mod cabinet;
pub(crate) mod cartridge;
pub(crate) mod config;
pub(crate) mod helper;
pub(crate) mod shelf;
pub(crate) mod shortcuts;

pub(crate) use config::load_config;

#[tauri::command(async)]
pub fn list_peers(app: AppHandle) -> crate::error::CommandResult<Network> {
    let cfg = load_config(&app)?;
    Ok(net::provider(&cfg)?.status()?)
}

#[tauri::command(async)]
pub fn peer_health(app: AppHandle, ip: String) -> crate::error::CommandResult<PeerHealth> {
    let cfg = load_config(&app)?;
    Ok(net::provider(&cfg)?.health(&ip))
}

#[tauri::command(async)]
pub fn peers_health(
    app: AppHandle,
    ips: Vec<String>,
) -> crate::error::CommandResult<Vec<PeerHealth>> {
    let cfg = load_config(&app)?;
    Ok(net::provider(&cfg)?.health_many(&ips))
}
