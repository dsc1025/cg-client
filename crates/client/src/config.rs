use serde::Deserialize;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AudioConfig {
    pub music_volume: u8,
    pub effect_volume: u8,
    pub muted: bool,
    pub title_bgm: u16,
    pub world_bgm: u16,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            music_volume: 30,
            effect_volume: 60,
            muted: false,
            title_bgm: 217,
            world_bgm: 200,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub name: String,
    pub address: String,
}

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
    pub warp_file: Option<PathBuf>,
    pub font_file: Option<PathBuf>,
    pub server: String,
    pub servers: Vec<Server>,
    pub audio: AudioConfig,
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
            warp_file: None,
            font_file: None,
            server: "192.168.0.201:19032".into(),
            servers: Vec::new(),
            audio: AudioConfig::default(),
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
        if config.servers.is_empty() {
            config.servers.push(Server { name: String::new(), address: config.server.clone() });
        }
        if let Some(base) = path.parent() {
            config.resource_dir = base.join(&config.resource_dir);
            config.warp_file = config.warp_file.map(|path| base.join(path));
            config.font_file = config.font_file.map(|path| base.join(path));
        }
        config
    }

    fn read(path: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.to_string()),
        };
        let mut config: Self = toml::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|error| error.to_string())?;
        config.audio.music_volume = config.audio.music_volume.min(100);
        config.audio.effect_volume = config.audio.effect_volume.min(100);
        if config.window_width <= 0 || config.window_height <= 0 {
            return Err("window dimensions must be positive".into());
        }
        if !(1..=1000).contains(&config.target_fps) {
            return Err("target_fps must be between 1 and 1000".into());
        }
        Ok(config)
    }
}
