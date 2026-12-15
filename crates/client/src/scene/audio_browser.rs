use macroquad::prelude::*;

use super::centered_text;
use crate::audio::{Audio, Channel};
use crate::input::FrameInput;

pub struct Browser {
    channel: Channel,
    music: usize,
    effect: usize,
    repeat: bool,
}

impl Browser {
    pub fn new() -> Self {
        Self { channel: Channel::Music, music: 0, effect: 0, repeat: true }
    }

    pub fn update(&mut self, input: &FrameInput, audio: &mut Audio) {
        let key = |k| input.keys_pressed.contains(&k);
        if key(KeyCode::Tab) {
            audio.stop();
            self.channel = match self.channel {
                Channel::Music => Channel::Effect,
                Channel::Effect => Channel::Music,
            };
            self.repeat = self.channel == Channel::Music;
        }
        if key(KeyCode::Up) { audio.adjust(self.channel, 5); }
        if key(KeyCode::Down) { audio.adjust(self.channel, -5); }
        let count = audio.files(self.channel).len();
        if count == 0 { return; }
        let index = match self.channel {
            Channel::Music => &mut self.music,
            Channel::Effect => &mut self.effect,
        };
        let step = if key(KeyCode::Left) { -1 }
            else if key(KeyCode::Right) { 1 }
            else if key(KeyCode::PageUp) { -10 }
            else if key(KeyCode::PageDown) { 10 }
            else { 0 };
        if step != 0 {
            audio.stop();
            *index = (*index as i64 + step).rem_euclid(count as i64) as usize;
        }
        if key(KeyCode::L) {
            self.repeat = !self.repeat;
            audio.stop();
        }
        if key(KeyCode::Space) {
            audio.stop();
        } else if key(KeyCode::Enter) {
            audio.audition(self.channel, *index, self.repeat);
        }
    }

    pub fn draw(&self, audio: &Audio) {
        clear_background(Color::from_rgba(20, 26, 36, 255));
        let y = screen_height() * 0.5;
        let (channel, index) = match self.channel {
            Channel::Music => ("Music", self.music),
            Channel::Effect => ("Sound effects", self.effect),
        };
        let files = audio.files(self.channel);
        centered_text(channel, y - 110.0, 36, WHITE);
        if let Some(file) = files.get(index) {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let label = format!("{} / {}     {name}", index + 1, files.len());
            centered_text(&label, y - 64.0, 26, SKYBLUE);
            if self.channel == Channel::Music {
                let ids = audio.music_ids(index);
                if !ids.is_empty() {
                    centered_text(&format!("BGM ID: {ids}"), y - 34.0, 20, LIGHTGRAY);
                }
            }
        } else {
            centered_text("No WAV files found", y - 64.0, 22, ORANGE);
        }
        let volume = format!("Music {}%     Effects {}%     Mode: {}",
            audio.config.music_volume, audio.config.effect_volume,
            if self.repeat { "Loop" } else { "Once" });
        centered_text(&volume, y + 4.0, 22, WHITE);
        centered_text(&audio.status, y + 34.0, 20, GOLD);
        centered_text("Tab: channel   Left/Right: select   PgUp/Dn: skip 10   Up/Down: volume", y + 90.0, 19, LIGHTGRAY);
        centered_text("Enter: play   Space: stop   L: loop   M: mute   F10: title", y + 118.0, 19, LIGHTGRAY);
    }
}
