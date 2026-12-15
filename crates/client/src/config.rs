use serde::Deserialize;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub window_width: i32,
    pub window_height: i32,
    pub fullscreen: bool,
    pub window_resizable: bool,
    pub target_fps: u32,
    pub show_stats: bool,
    pub log_level: log::Level,
    pub resource_dir: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            window_width: 1280,
            window_height: 720,
            fullscreen: false,
            window_resizable: true,
            target_fps: 60,
            show_stats: true,
            log_level: log::Level::Info,
            resource_dir: PathBuf::from("../CrossGate"),
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let path = std::env::current_exe()
            .ok()
            .map(|exe| exe.with_file_name("client.toml"))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| PathBuf::from("client.toml"));
        let mut config = Self::read(&path).unwrap_or_else(|error| {
            log::warn!("{}: {error}. Using defaults.", path.display());
            Self::default()
        });
        if let Some(base) = path.parent() {
            config.resource_dir = base.join(&config.resource_dir);
        }
        config
    }

    fn read(path: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.to_string()),
        };
        let config: Self = toml::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|error| error.to_string())?;
        if config.window_width <= 0 || config.window_height <= 0 {
            return Err("window dimensions must be positive".into());
        }
        if !(1..=1000).contains(&config.target_fps) {
            return Err("target_fps must be between 1 and 1000".into());
        }
        Ok(config)
    }
}
