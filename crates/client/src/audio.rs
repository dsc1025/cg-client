use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use macroquad::audio::{PlaySoundParams, Sound, load_sound_from_bytes, play_sound, set_sound_volume, stop_sound};

use crate::config::AudioConfig;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Music,
    Effect,
}

pub struct Audio {
    pub config: AudioConfig,
    pub music: Vec<PathBuf>,
    pub effects: Vec<PathBuf>,
    ids: HashMap<u16, usize>,
    track: Option<(usize, Sound)>,
    pending: Option<(Channel, usize, bool)>,
    preview: Option<Sound>,
    cache: HashMap<u16, Option<Sound>>,
    music_bytes: u64,
    preview_bytes: u64,
    effect_bytes: u64,
    pub status: String,
}

fn catalog(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    match fs::read_dir(dir) {
        Ok(entries) => {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("wav"))
                    && path.is_file() {
                    files.push(path);
                }
            }
        }
        Err(error) => log::warn!("Cannot scan {}: {error}", dir.display()),
    }
    files.sort_by_cached_key(|path| path.to_string_lossy().to_ascii_lowercase());
    files
}

impl Audio {
    pub fn new(root: &Path, config: AudioConfig) -> Self {
        let dir = root.join("bin/bgm");
        let music = catalog(&dir);
        let effects = catalog(&root.join("bin/se"));
        let mut ids = HashMap::new();
        if let Ok(bytes) = fs::read(dir.join("bgm.cf")) {
            for line in String::from_utf8_lossy(&bytes).lines() {
                let mut columns = line.split_whitespace();
                if columns.next().and_then(|s| s.parse::<usize>().ok()).is_none() {
                    continue;
                }
                let Some(id) = columns.next().and_then(|s| s.parse::<u16>().ok()) else { continue };
                let Some(file) = columns.next().and_then(|s| s.rsplit(['/', '\\']).next()) else { continue };
                if let Some(index) = music.iter().position(|p| {
                    p.file_name().and_then(|n| n.to_str()).is_some_and(|name| name.eq_ignore_ascii_case(file))
                }) {
                    ids.insert(id, index);
                }
            }
        }
        log::info!("Audio: {} music files, {} effects, {} BGM IDs", music.len(), effects.len(), ids.len());
        Self {
            config, music, effects, ids, track: None, pending: None,
            preview: None, cache: HashMap::new(), status: String::new(),
            music_bytes: 0, preview_bytes: 0, effect_bytes: 0,
        }
    }

    pub fn select_scene(&mut self, id: u16) {
        self.stop_preview();
        for sound in self.cache.values().flatten() {
            stop_sound(sound);
        }
        if id == 0 {
            self.stop_music();
            return;
        }
        let Some(&index) = self.ids.get(&id) else {
            self.stop_music();
            log::warn!("BGM {id} not found in bin/bgm/bgm.cf");
            return;
        };
        if self.track.as_ref().is_some_and(|(current, _)| *current == index) {
            return;
        }
        self.stop_music();
        self.pending = Some((Channel::Music, index, true));
    }

    pub fn files(&self, channel: Channel) -> &[PathBuf] {
        match channel {
            Channel::Music => &self.music,
            Channel::Effect => &self.effects,
        }
    }

    pub fn music_ids(&self, index: usize) -> String {
        let mut ids: Vec<_> = self.ids.iter()
            .filter_map(|(&id, &i)| (i == index).then_some(id))
            .collect();
        ids.sort_unstable();
        ids.into_iter().map(|id| id.to_string()).collect::<Vec<_>>().join(", ")
    }

    pub fn audition(&mut self, channel: Channel, index: usize, repeat: bool) {
        self.stop();
        self.pending = Some((channel, index, repeat));
    }

    pub fn decoded_bytes(&self) -> (u64, u64) {
        (self.music_bytes, self.effect_bytes + self.preview_bytes)
    }

    fn stop_music(&mut self) {
        self.music_bytes = 0;
        if let Some((_, sound)) = self.track.take() {
            stop_sound(&sound);
        }
    }

    fn stop_preview(&mut self) {
        self.preview_bytes = 0;
        self.pending = None;
        if let Some(sound) = self.preview.take() {
            stop_sound(&sound);
        }
        self.status.clear();
    }

    pub fn stop(&mut self) {
        self.stop_preview();
        self.stop_music();
        for sound in self.cache.values().flatten() {
            stop_sound(sound);
        }
    }

    pub fn volume(&self, channel: Channel) -> u8 {
        match channel {
            Channel::Music => self.config.music_volume,
            Channel::Effect => self.config.effect_volume,
        }
    }

    fn gain(&self, channel: Channel) -> f32 {
        if self.config.muted { 0.0 } else { self.volume(channel) as f32 / 100.0 }
    }

    pub fn adjust(&mut self, channel: Channel, step: i16) {
        let volume = (self.volume(channel) as i16 + step).clamp(0, 100) as u8;
        match channel {
            Channel::Music => self.config.music_volume = volume,
            Channel::Effect => self.config.effect_volume = volume,
        }
        self.refresh_volume();
    }

    pub fn toggle_mute(&mut self) {
        self.config.muted = !self.config.muted;
        self.refresh_volume();
    }

    fn refresh_volume(&self) {
        if let Some((_, sound)) = &self.track {
            set_sound_volume(sound, self.gain(Channel::Music));
        }
        for sound in self.cache.values().flatten().chain(self.preview.iter()) {
            set_sound_volume(sound, self.gain(Channel::Effect));
        }
    }

    pub async fn flush(&mut self) {
        let Some((channel, index, looped)) = self.pending.take() else { return };
        let Some(path) = self.files(channel).get(index) else { return };
        match load(path).await {
            Ok((sound, bytes)) => {
                play_sound(&sound, PlaySoundParams { looped, volume: self.gain(channel) });
                self.status = (if looped { "Looping" } else { "Played once" }).into();
                match channel {
                    Channel::Music => {
                        self.track = Some((index, sound));
                        self.music_bytes = bytes;
                    }
                    Channel::Effect => {
                        self.preview = Some(sound);
                        self.preview_bytes = bytes;
                    }
                }
            }
            Err(error) => {
                log::warn!("Cannot play {}: {error}", path.display());
                self.status = format!("Cannot play: {error}");
            }
        }
    }

    pub async fn effect(&mut self, id: u16, path: &Path) {
        let volume = self.gain(Channel::Effect);
        if volume == 0.0 { return; }
        if !self.cache.contains_key(&id) {
            let sound = load(path).await.map_err(|e| log::warn!("{}: {e}", path.display())).ok()
                .map(|(sound, bytes)| {
                    self.effect_bytes += bytes;
                    sound
                });
            self.cache.insert(id, sound);
        }
        if let Some(Some(sound)) = self.cache.get(&id) {
            play_sound(sound, PlaySoundParams { looped: false, volume });
        }
    }
}

async fn load(path: &Path) -> Result<(Sound, u64), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let mut cursor = std::io::Cursor::new(&bytes);
    let reader = hound::WavReader::new(&mut cursor).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let samples = u64::from(reader.len());
    let offset = reader.into_inner().position();
    if spec.sample_format != hound::SampleFormat::Int || !matches!(spec.channels, 1 | 2)
        || !matches!(spec.bits_per_sample, 8 | 16) || !(8000..=96000).contains(&spec.sample_rate)
        || samples < 8 || offset + samples * u64::from(spec.bits_per_sample / 8) > bytes.len() as u64
    {
        return Err("Unsupported or truncated PCM WAV".into());
    }
    // quad-snd mixes stereo f32 frames at 44.1 kHz.
    let frames = samples / u64::from(spec.channels) * 44_100 / u64::from(spec.sample_rate);
    let sound = load_sound_from_bytes(&bytes).await.map_err(|error| error.to_string())?;
    Ok((sound, frames * 8))
}
