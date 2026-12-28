//! Сохранение настроек между запусками.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub zapret_path: Option<String>,
    pub manual_mode: bool,
    pub manual_strategy: Option<String>,
    /// Последняя стратегия, которая сработала в авто-режиме.
    pub last_strategy: Option<String>,
    pub custom_hosts: Vec<String>,
    pub auto_reconnect: bool,
    pub minimize_to_tray: bool,
    /// Проверять и скачивать свежий zapret при запуске.
    pub auto_update_zapret: bool,
    /// Номер цвета фона в списке пресетов.
    pub theme_bg: usize,
    /// Номер цвета кнопок в списке пресетов.
    pub theme_accent: usize,
    /// 0 — слева направо, 1 — справа налево, 2 — сверху вниз.
    pub layout: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            zapret_path: None,
            manual_mode: false,
            manual_strategy: None,
            last_strategy: None,
            custom_hosts: Vec::new(),
            auto_reconnect: true,
            minimize_to_tray: true,
            auto_update_zapret: true,
            theme_bg: 0,
            theme_accent: 0,
            layout: 0,
        }
    }
}

fn settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("zapret-app").join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(settings_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = settings_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let s = Settings {
            zapret_path: Some("C:\\zapret".into()),
            manual_mode: true,
            manual_strategy: Some("general.bat".into()),
            last_strategy: Some("general (ALT2).bat".into()),
            custom_hosts: vec!["tiktok.com".into()],
            auto_reconnect: false,
            minimize_to_tray: false,
            auto_update_zapret: false,
            theme_bg: 3,
            theme_accent: 2,
            layout: 1,
        };
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), s);
    }

    #[test]
    fn old_settings_files_still_load() {
        // Файл от версии 1.2.0 с лишним полем `selected` и без новых полей.
        let s: Settings =
            serde_json::from_str(r#"{"selected":["discord"],"manual_mode":true}"#).unwrap();
        assert!(s.manual_mode);
        assert!(s.auto_reconnect && s.minimize_to_tray);
        assert!(s.custom_hosts.is_empty());
        assert!(s.auto_update_zapret);
        assert_eq!((s.theme_bg, s.theme_accent, s.layout), (0, 0, 0));
    }

    #[test]
    fn empty_file_gives_defaults() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, Settings::default());
    }
}
