mod loader;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use loader::{Load, Loader, PlaySoundParams, Sound, play_sound, set_sound_volume, stop_sound};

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
    loader: Loader,
    pending: Option<(Channel, usize, bool, Load)>,
    loading_effects: Vec<(u16, Load, usize)>,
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
            loader: Loader::new("cg-audio"),
            loading_effects: Vec::new(),
            preview: None, cache: HashMap::new(), status: String::new(),
            music_bytes: 0, preview_bytes: 0, effect_bytes: 0,
        }
    }

    pub fn select_scene(&mut self, id: u16) {
        self.loading_effects.clear();
        for sound in self.cache.values().flatten() {
            stop_sound(sound);
        }
        if let Some((Channel::Music, index, true, _)) = &self.pending {
            if id != 0 && self.ids.get(&id) == Some(index) { return; }
        }
        self.stop_preview();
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
        self.queue(Channel::Music, index, true);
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
        self.queue(channel, index, repeat);
    }

    fn queue(&mut self, channel: Channel, index: usize, repeat: bool) {
        let Some(path) = self.files(channel).get(index) else { return };
        let load = self.loader.request(path);
        self.pending = Some((channel, index, repeat, load));
        self.status = "Loading".into();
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
        self.loading_effects.clear();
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
        if self.config.muted { return 0.0; }
        let volume = self.volume(channel) as f32 / 100.0;
        match channel {
            Channel::Music => volume * 0.5,
            Channel::Effect => volume,
        }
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
        let mut i = 0;
        while i < self.loading_effects.len() {
            let (id, load, _) = &mut self.loading_effects[i];
            let Some(result) = load.poll("effect", *id as usize).await else {
                i += 1;
                continue;
            };
            let (id, _, plays) = self.loading_effects.swap_remove(i);
            let sound = match result {
                Ok((sound, bytes)) => {
                    self.effect_bytes += bytes;
                    let volume = self.gain(Channel::Effect);
                    if volume > 0.0 {
                        for _ in 0..plays {
                            play_sound(&sound, PlaySoundParams { looped: false, volume });
                        }
                    }
                    Some(sound)
                }
                Err(error) => {
                    log::warn!("Cannot load effect {id}: {error}");
                    None
                }
            };
            self.cache.insert(id, sound);
        }
        let Some((channel, index, looped, load)) = &mut self.pending else { return };
        let (channel, index, looped) = (*channel, *index, *looped);
        let kind = if channel == Channel::Music { "music_index" } else { "preview_index" };
        let Some(result) = load.poll(kind, index).await else { return };
        self.pending = None;
        match result {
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
                log::warn!("Cannot play {}: {error}", self.files(channel)[index].display());
                self.status = format!("Cannot play: {error}");
            }
        }
    }

    pub fn prepare_effect(&mut self, id: u16, path: &Path) {
        if self.gain(Channel::Effect) > 0.0 && !self.cache.contains_key(&id)
            && !self.loading_effects.iter().any(|entry| entry.0 == id) {
            self.loading_effects.push((id, self.loader.request(path), 0));
        }
    }

    pub fn effect(&mut self, id: u16, path: &Path) {
        #[cfg(all(windows, feature = "automation"))]
        crate::automation::event("effect_request", &id.to_string());
        let volume = self.gain(Channel::Effect);
        if volume == 0.0 { return; }
        if let Some(sound) = self.cache.get(&id) {
            if let Some(sound) = sound {
                play_sound(sound, PlaySoundParams { looped: false, volume });
            }
        } else if let Some((_, _, plays)) = self.loading_effects.iter_mut().find(|entry| entry.0 == id) {
            *plays += 1;
        } else {
            self.loading_effects.push((id, self.loader.request(path), 1));
        }
    }
}

fn validate_wav(bytes: &[u8]) -> Result<u64, String> {
    let mut cursor = std::io::Cursor::new(bytes);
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
    Ok(frames * 8)
}
