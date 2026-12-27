use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// What a 1.x install had set up for the built-in SF3 launcher, kept after the migration only to
/// point the player at the SF3 cartridge once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LegacyHint {
    pub rom_dir: Option<String>,
    pub retroarch_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub handle: Option<String>,
    pub tailscale_path: Option<String>,
    pub rtt_warn_ms: u32,
    pub poll_interval_secs: u32,
    pub cabinet_mode: bool,
    pub minimise_while_playing: bool,
    #[serde(alias = "lobbyBeaconPort")]
    pub beacon_port: u16,
    pub verbose_logging: bool,
    pub developer_mode: bool,
    pub desktop_shortcuts: bool,
    pub legacy_hint: Option<LegacyHint>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            handle: None,
            tailscale_path: None,
            rtt_warn_ms: 150,
            poll_interval_secs: 10,
            cabinet_mode: false,
            minimise_while_playing: false,
            beacon_port: crate::constants::BEACON_PORT,
            verbose_logging: false,
            developer_mode: false,
            desktop_shortcuts: false,
            legacy_hint: None,
        }
    }
}

/// The keys only a 1.x config carries: the built-in RetroArch launcher's settings.
const LEGACY_KEYS: [&str; 13] = [
    "romDir",
    "defaultPeerIp",
    "retroarchPath",
    "retroarchCore",
    "retroarchPort",
    "retroarchCommandPort",
    "retroarchNickname",
    "retroarchMuteSpectators",
    "retroarchMaxPingMs",
    "retroarchIsolatedConfig",
    "retroarchInput",
    "retroarchInputEnabled",
    "retroarchSocd",
];

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Legacy {
    rom_dir: Option<String>,
    retroarch_path: Option<String>,
    retroarch_nickname: Option<String>,
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

impl Config {
    pub fn load(path: &Path) -> Self {
        Self::load_migrating(path).0
    }

    /// Loads the config and folds a 1.x one into it: the RetroArch nickname, which 1.x preferred
    /// over the handle, becomes the player name, and the ROM folder and RetroArch path survive
    /// only as the SF3 hint. Returns whether it migrated, so the caller can save the result.
    pub fn load_migrating(path: &Path) -> (Self, bool) {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| Self::parse(&raw))
            .unwrap_or_default()
    }

    fn parse(raw: &str) -> Option<(Self, bool)> {
        let value: serde_json::Value = serde_json::from_str(raw).ok()?;
        let mut config: Config = serde_json::from_value(value.clone()).ok()?;
        let from_1x = value
            .as_object()
            .is_some_and(|fields| LEGACY_KEYS.iter().any(|key| fields.contains_key(*key)));
        if !from_1x {
            return Some((config, false));
        }
        let legacy: Legacy = serde_json::from_value(value).unwrap_or_default();
        if let Some(name) = non_empty(legacy.retroarch_nickname) {
            config.handle = Some(name);
        }
        config.legacy_hint = Some(LegacyHint {
            rom_dir: non_empty(legacy.rom_dir),
            retroarch_path: non_empty(legacy.retroarch_path),
        });
        Some((config, true))
    }

    /// Developer mode is session-scoped: it must not carry across launches, even when a
    /// previous session saved it on. Returns whether it had been left on.
    pub fn reset_developer_mode(&mut self) -> bool {
        let was_on = self.developer_mode;
        self.developer_mode = false;
        was_on
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        fs::write(path, raw)
    }
}

pub fn config_path(app_config_dir: PathBuf) -> PathBuf {
    app_config_dir.join("config.json")
}

/// The name a player goes by in rooms: the handle, else the tailnet hostname, else the OS
/// hostname, else `"player"`.
pub(crate) fn player_name(cfg: &Config, tailnet_hostname: Option<&str>) -> String {
    let explicit = cfg
        .handle
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let tailnet = tailnet_hostname
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let name = explicit
        .map(str::to_string)
        .or_else(|| tailnet.map(str::to_string))
        .or_else(crate::env::os_hostname)
        .unwrap_or_else(|| "player".to_string());
    name.replace(['"', '\n', '\r'], "")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(raw: &str) -> (Config, bool) {
        Config::parse(raw).unwrap()
    }

    #[test]
    fn reset_developer_mode_turns_it_off_and_reports_the_prior_state() {
        let mut config = Config {
            developer_mode: true,
            ..Config::default()
        };
        assert!(config.reset_developer_mode());
        assert!(!config.developer_mode);
        assert!(!config.reset_developer_mode());
    }

    #[test]
    fn loads_a_2x_config_without_migrating() {
        let (config, migrated) = parse(
            r#"{"handle":"player-one","cabinetMode":true,"rttWarnMs":120,"pollIntervalSecs":5}"#,
        );
        assert!(!migrated);
        assert_eq!(config.handle.as_deref(), Some("player-one"));
        assert!(config.cabinet_mode);
        assert_eq!(config.rtt_warn_ms, 120);
        assert_eq!(config.poll_interval_secs, 5);
        assert!(config.legacy_hint.is_none());
    }

    #[test]
    fn migrates_a_1x_config_and_keeps_the_app_settings() {
        let (config, migrated) = parse(
            r#"{"handle":"player-one","tailscalePath":"/usr/bin/tailscale","rttWarnMs":120,
                "pollIntervalSecs":5,"cabinetMode":true,"verboseLogging":true,"beaconPort":47900,
                "romDir":"/roms","retroarchPath":"/opt/RetroArch","retroarchCore":"/tmp/fbneo.so",
                "retroarchPort":55435,"retroarchSocd":"neutral","retroarchInput":{"up":"w"},
                "defaultPeerIp":"100.64.0.2"}"#,
        );
        assert!(migrated);
        assert_eq!(config.handle.as_deref(), Some("player-one"));
        assert_eq!(config.tailscale_path.as_deref(), Some("/usr/bin/tailscale"));
        assert_eq!(config.rtt_warn_ms, 120);
        assert_eq!(config.poll_interval_secs, 5);
        assert!(config.cabinet_mode);
        assert!(config.verbose_logging);
        assert_eq!(config.beacon_port, 47900);
        assert_eq!(
            config.legacy_hint,
            Some(LegacyHint {
                rom_dir: Some("/roms".into()),
                retroarch_path: Some("/opt/RetroArch".into()),
            })
        );

        let resaved = serde_json::to_string(&config).unwrap();
        let fields: serde_json::Value = serde_json::from_str(&resaved).unwrap();
        for key in LEGACY_KEYS {
            assert!(fields.get(key).is_none(), "{key} survived the migration");
        }
        let (again, migrated) = parse(&resaved);
        assert!(!migrated);
        assert_eq!(again.legacy_hint, config.legacy_hint);
    }

    #[test]
    fn the_retroarch_nickname_becomes_the_player_name() {
        let (config, _) = parse(
            r#"{"handle":"old-handle","retroarchNickname":" player-one ","retroarchPort":1}"#,
        );
        assert_eq!(config.handle.as_deref(), Some("player-one"));

        let (config, _) = parse(r#"{"handle":"player-one","retroarchNickname":"  "}"#);
        assert_eq!(config.handle.as_deref(), Some("player-one"));
    }

    #[test]
    fn an_untouched_1x_config_still_gets_the_hint() {
        let (config, migrated) = parse(r#"{"retroarchPort":55435,"romDir":null}"#);
        assert!(migrated);
        assert_eq!(config.legacy_hint, Some(LegacyHint::default()));
    }

    #[test]
    fn loads_a_fightcade_era_config_and_drops_the_stale_keys() {
        let (legacy, migrated) = parse(
            r#"{"handle":"player-one","fightcadeDir":"/Applications/FightCade2.app","provider":"fightcade","romDir":"/tmp/roms"}"#,
        );
        assert!(migrated);
        assert_eq!(legacy.handle.as_deref(), Some("player-one"));
        assert_eq!(
            legacy.legacy_hint.and_then(|hint| hint.rom_dir).as_deref(),
            Some("/tmp/roms")
        );
    }

    #[test]
    fn a_dismissed_hint_stays_dismissed() {
        let (config, migrated) = parse(r#"{"handle":"player-one","legacyHint":null}"#);
        assert!(!migrated);
        assert!(config.legacy_hint.is_none());
    }

    #[test]
    fn a_broken_config_falls_back_to_the_defaults() {
        let dir = std::env::temp_dir().join(format!("cabinet-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        std::fs::write(&path, "{not json").unwrap();
        let (config, migrated) = Config::load_migrating(&path);
        assert!(!migrated);
        assert!(config.handle.is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_player_name_prefers_the_handle_then_the_tailnet_name() {
        let named = Config {
            handle: Some(" player-one ".into()),
            ..Config::default()
        };
        assert_eq!(player_name(&named, Some("mac-host")), "player-one");
        assert_eq!(
            player_name(&Config::default(), Some("mac-host")),
            "mac-host"
        );
    }
}
