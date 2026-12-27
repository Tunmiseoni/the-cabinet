use crate::config::{self, Config};
use tauri::{AppHandle, Manager};

pub(crate) fn config_file(app: &AppHandle) -> crate::error::Result<std::path::PathBuf> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|err| format!("cannot resolve config dir: {err}"))?;
    Ok(config::config_path(dir))
}

pub(crate) fn load_config(app: &AppHandle) -> crate::error::Result<Config> {
    Ok(Config::load(&config_file(app)?))
}

#[tauri::command]
pub fn get_config(app: AppHandle) -> crate::error::CommandResult<Config> {
    Ok(load_config(&app)?)
}

#[tauri::command]
pub fn set_config(app: AppHandle, config: Config) -> crate::error::CommandResult<Config> {
    let path = config_file(&app)?;
    config
        .save(&path)
        .map_err(|err| format!("cannot save config: {err}"))?;
    super::shortcuts::refresh(&app);
    Ok(config)
}
