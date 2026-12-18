use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub log_path: Option<PathBuf>,
    pub guide_step: usize,
    pub optionals: bool,
    pub leaguestart: bool,
    pub layout_scale: f32,
    pub horizontal: bool,
    pub always_on_top: bool,
    pub show_guide: bool,
    pub show_legend: bool,
    pub auto_advance: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            log_path: None,
            guide_step: 0,
            optionals: true,
            leaguestart: true,
            layout_scale: 0.45,
            horizontal: true,
            always_on_top: false,
            show_guide: true,
            show_legend: false,
            auto_advance: true,
        }
    }
}

pub fn dirs() -> (PathBuf, PathBuf) {
    match directories::ProjectDirs::from("", "", "poe2-act-decoder") {
        Some(d) => (d.config_dir().to_path_buf(), d.data_dir().to_path_buf()),
        None => (PathBuf::from("."), PathBuf::from(".")),
    }
}

impl Settings {
    fn file() -> PathBuf {
        dirs().0.join("settings.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let f = Self::file();
        if let Some(p) = f.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(f, s);
        }
    }
}
