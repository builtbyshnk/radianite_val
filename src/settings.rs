use std::{
    fs,
    io::{self, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    app_state::AppState,
    discord_rpc::RpcPrivacy,
    localization::{ensure_ui_locale, SYSTEM_LOCALE},
};

pub const APP_ID: &str = "dev.radcolor.radianite";
pub const OVERLAY_THEMES: [&str; 6] = [
    "nightfall",
    "catppuccin",
    "evergreen",
    "solarized",
    "porcelain",
    "rose",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub run_at_boot: bool,
    pub automatic_update_checks: bool,
    pub reduce_motion: bool,
    pub interface_scale: String,
    pub remember_window_state: bool,
    pub low_resource_mode: bool,
    pub enable_rpc_on_start: bool,
    pub rpc_hide_rank: bool,
    pub rpc_hide_party: bool,
    pub rpc_hide_elapsed: bool,
    pub overlay_theme: String,
    pub overlay_hide_details: bool,
    pub stream_kit_url: Option<String>,
    pub ui_locale: String,
    pub rpc_locale: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            run_at_boot: false,
            automatic_update_checks: false,
            reduce_motion: false,
            interface_scale: "default".into(),
            remember_window_state: false,
            low_resource_mode: true,
            enable_rpc_on_start: true,
            rpc_hide_rank: false,
            rpc_hide_party: false,
            rpc_hide_elapsed: false,
            overlay_theme: "nightfall".into(),
            overlay_hide_details: false,
            stream_kit_url: None,
            ui_locale: SYSTEM_LOCALE.into(),
            rpc_locale: "en-US".into(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        };
        let mut values: serde_json::Value = serde_json::from_slice(&bytes)?;
        if let Some(object) = values.as_object_mut() {
            if let Some(old) = object
                .remove("minimizeToTray")
                .and_then(|value| value.as_bool())
            {
                let current = object
                    .get("lowResourceMode")
                    .and_then(serde_json::Value::as_bool);
                object.insert(
                    "lowResourceMode".into(),
                    (old || current.unwrap_or(false)).into(),
                );
            }
        }
        let mut settings: Self = serde_json::from_value(values)?;
        let defaults = Self::default();
        if !OVERLAY_THEMES.contains(&settings.overlay_theme.as_str()) {
            settings.overlay_theme = defaults.overlay_theme;
        }
        if ensure_ui_locale(&settings.ui_locale).is_err() {
            settings.ui_locale = defaults.ui_locale;
        }
        if !rust_i18n::available_locales!()
            .iter()
            .any(|locale| locale == &settings.rpc_locale)
        {
            settings.rpc_locale = defaults.rpc_locale;
        }
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let directory = path.parent().expect("settings path has a parent");
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    pub async fn apply(&self, state: &AppState, previous: Option<&Self>) {
        let _guard = state.lock_settings().await;
        state.set_overlay_theme(self.overlay_theme.clone()).await;
        state
            .set_overlay_hide_details(self.overlay_hide_details)
            .await;
        state
            .set_rpc_privacy(RpcPrivacy {
                hide_rank: self.rpc_hide_rank,
                hide_party: self.rpc_hide_party,
                hide_elapsed: self.rpc_hide_elapsed,
            })
            .await;
        if previous.is_none() {
            state.set_rpc_enabled(self.enable_rpc_on_start).await;
        }
        if previous.is_none_or(|old| old.rpc_locale != self.rpc_locale) {
            state.set_rpc_locale(self.rpc_locale.clone()).await;
        }
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|err| err.to_string())?;
    let launcher = auto_launch::AutoLaunchBuilder::new()
        .set_app_name("Radianite")
        .set_app_path(executable.to_str().ok_or("Invalid executable path")?)
        .set_args(&["--background"])
        .build()
        .map_err(|err| err.to_string())?;
    if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn carries_forward_existing_tray_and_privacy_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"minimizeToTray":true,"lowResourceMode":false,"rpcHideRank":true,"uiLocale":"ja-JP"}"#).unwrap();
        let settings = Settings::load(&path).unwrap();
        assert!(settings.low_resource_mode);
        assert!(settings.rpc_hide_rank);
        assert!(settings.enable_rpc_on_start);
        assert_eq!(settings.ui_locale, "ja-JP");
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
    }
}
