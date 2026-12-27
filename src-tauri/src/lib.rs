mod beacon;
mod cartridge;
mod commands;
mod config;
mod constants;
mod contracts;
mod diagnostics;
mod env;
pub mod error;
#[cfg(feature = "friend-kit")]
pub mod kit;
mod logging;
mod net;
mod process;
mod progress;
mod shortcuts;
mod supervisor;
mod sync;
mod tailscale;
mod tasks;
mod time;
mod windowing;

const LEGACY_IDENTIFIER: &str = "com.cabinet.app";
const MIGRATED_FILES: [&str; 1] = ["config.json"];

fn migrate_legacy_config_dir(current: &std::path::Path) {
    let Some(legacy) = current
        .parent()
        .map(|parent| parent.join(LEGACY_IDENTIFIER))
    else {
        return;
    };
    if !legacy.is_dir() {
        return;
    }
    for name in MIGRATED_FILES {
        let src = legacy.join(name);
        let dst = current.join(name);
        if src.is_file() && !dst.exists() {
            if let Some(parent) = dst.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(err) = std::fs::copy(&src, &dst) {
                log::warn!("failed to migrate {src:?}: {err}");
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn apply_linux_webkit_workarounds() {
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

fn verbose_logging_requested(app: &tauri::AppHandle) -> bool {
    if crate::commands::load_config(app)
        .map(|config| config.verbose_logging)
        .unwrap_or(false)
    {
        return true;
    }
    std::env::var("RUST_LOG").is_ok_and(|value| {
        let value = value.to_ascii_lowercase();
        value.contains("debug") || value.contains("trace")
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    apply_linux_webkit_workarounds();

    let log_plugin = tauri_plugin_log::Builder::new()
        .level(log::LevelFilter::Debug)
        .timezone_strategy(tauri_plugin_log::TimezoneStrategy::UseUtc)
        .targets([
            tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
            tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
                file_name: Some(logging::APP_LOG_FILE.to_string()),
            }),
        ])
        .max_file_size(logging::MAX_LOG_BYTES)
        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(
            logging::KEEP_LOG_FILES,
        ))
        .build();

    let mut builder = tauri::Builder::default();
    if commands::shortcuts::main_instance() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            commands::shortcuts::raise(app);
        }));
    }
    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(log_plugin)
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(windowing::Host::new())
        .manage(commands::cartridge::Cartridges::default())
        .manage(commands::shelf::Shelf::default())
        .manage(commands::shortcuts::Shortcuts::default())
        .setup(|app| {
            use tauri::{Emitter, Manager};
            let progress_app = app.handle().clone();
            progress::set_sink(Box::new(move |report| {
                let _ = progress_app.emit("cabinet://progress", report);
            }));
            let dir = app.path().app_config_dir()?;
            migrate_legacy_config_dir(&dir);

            let config_path = config::config_path(dir.clone());
            let (mut cfg, migrated) = config::Config::load_migrating(&config_path);
            if migrated {
                log::info!("migrated the 1.x config");
            }
            let reset = cfg.reset_developer_mode();
            if reset {
                log::info!("developer mode reset for this session");
            }
            if migrated || reset {
                if let Err(err) = cfg.save(&config_path) {
                    log::warn!("cannot save the config: {err}");
                }
            }

            // Identify the instance in the title bar. Several instances can run on one machine
            // (a host and joiners on loopback) and are otherwise indistinguishable, so the player
            // name is the one stable label a window can carry regardless of the role it later
            // takes.
            if let Some(window) = app.get_webview_window("main") {
                let nickname = config::player_name(&cfg, None);
                if let Err(err) = window.set_title(&format!("The Cabinet — {nickname}")) {
                    log::warn!("cannot set the window title: {err}");
                }
            }

            commands::helper::sweep_on_startup();
            commands::cartridge::reconcile_cas_on_startup(app.handle());
            commands::addons::settle_kept_on_startup(app.handle());
            commands::shelf::start(app.handle());
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                let handle = app.handle().clone();
                app.deep_link().on_open_url(move |event| {
                    commands::shortcuts::opened(&handle, event.urls());
                });
                if let Ok(Some(urls)) = app.deep_link().get_current() {
                    commands::shortcuts::opened(app.handle(), urls);
                }
            }
            commands::shortcuts::refresh(app.handle());

            let verbose = verbose_logging_requested(app.handle());
            log::set_max_level(if verbose {
                log::LevelFilter::Debug
            } else {
                log::LevelFilter::Info
            });
            log::info!(
                "the-cabinet {} starting ({} {}) verbose={}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH,
                verbose
            );
            match logging::app_log_dir(app.handle()) {
                Ok(dir) => log::info!("log dir: {}", dir.display()),
                Err(err) => log::warn!("{err}"),
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::config::get_config,
            commands::config::set_config,
            commands::list_peers,
            commands::peer_health,
            commands::peers_health,
            commands::cartridge::cartridge_inspect,
            commands::cartridge::cartridge_install,
            commands::cartridge::cartridge_list,
            commands::cartridge::cartridge_set_settings,
            commands::cartridge::cartridge_uninstall,
            commands::cartridge::cartridge_publishers,
            commands::cartridge::cartridge_trust_publisher,
            commands::cartridge::cartridge_forget_publisher,
            commands::cartridge::cartridge_approve_capabilities,
            commands::cartridge::cartridge_trust_ca,
            commands::cartridge::cartridge_host,
            commands::cartridge::cartridge_join,
            commands::cartridge::room_review,
            commands::cartridge::cartridge_start,
            commands::cartridge::cartridge_action,
            commands::cartridge::cartridge_stop,
            commands::cartridge::cartridge_session,
            commands::shelf::shelf_browse,
            commands::shelf::shelf_fetch,
            commands::shelf::shelf_stage,
            commands::shelf::shelf_accept_update,
            commands::shelf::cartridge_pin,
            commands::shelf::cartridge_set_private,
            commands::shortcuts::shortcut_take,
            commands::addons::addon_list,
            commands::addons::addon_inspect,
            commands::addons::addon_install,
            commands::addons::addon_find,
            commands::addons::addon_import,
            commands::addons::addon_set_enabled,
            commands::addons::addon_set_kept,
            commands::addons::addon_set_private,
            commands::addons::addon_remove,
            commands::addons::room_cancel_addon,
            commands::addons::addon_parts,
            commands::addons::addon_drop_part,
            commands::addons::addon_clean,
            commands::addons::room_move_addon,
            commands::addons::room_require_addon,
            commands::addons::room_addon_conflicts,
            commands::addons::addon_conflicts,
            commands::addons::addon_move,
            commands::addons::room_use_addon,
            commands::addons::room_drop_addon,
            commands::helper::helper_status,
            commands::helper::helper_install,
            commands::helper::helper_uninstall,
            commands::cabinet::cabinet_status,
            commands::cabinet::cabinet_place,
            commands::cabinet::cabinet_release,
            commands::cabinet::cabinet_request_permission,
            diagnostics::log_dir,
            diagnostics::open_logs_dir,
            diagnostics::collect_diagnostics,
            diagnostics::log_frontend,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                commands::cartridge::stop_on_exit(app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
        let root =
            std::env::temp_dir().join(format!("the-cabinet-migrate-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let legacy = root.join(LEGACY_IDENTIFIER);
        let current = root.join("com.the-cabinet.app");
        std::fs::create_dir_all(&legacy).unwrap();
        (root, legacy, current)
    }

    #[test]
    fn migrates_missing_files_from_legacy_dir() {
        let (root, legacy, current) = scratch("copy");
        std::fs::write(legacy.join("config.json"), "{}").unwrap();

        migrate_legacy_config_dir(&current);

        assert_eq!(
            std::fs::read_to_string(current.join("config.json")).unwrap(),
            "{}"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn does_not_overwrite_existing_files() {
        let (root, legacy, current) = scratch("keep");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::write(legacy.join("config.json"), "old").unwrap();
        std::fs::write(current.join("config.json"), "new").unwrap();

        migrate_legacy_config_dir(&current);

        assert_eq!(
            std::fs::read_to_string(current.join("config.json")).unwrap(),
            "new"
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
