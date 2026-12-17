use cg_core::camera::Camera;
use cg_core::coords::{ScreenPoint, WorldPoint};
use cg_core::resources::{Resources, animation::{Animation, Playback}};
use macroquad::prelude::*;

use super::assets::{Effects, Textures};
use super::centered_text;
use crate::input::FrameInput;
use crate::render::sprite::draw_sprites;

pub struct Viewer {
    archive: usize,
    row: usize,
    animation: Result<std::sync::Arc<Animation>, String>,
    clip: usize,
    playback: Playback,
    looping: bool,
    speed: f32,
    group: bool,
    event: u16,
    textures: Textures,
}

impl Viewer {
    pub fn new(resources: &mut Resources) -> Self {
        let mut viewer = Self {
            archive: 0, row: 0, animation: Err(String::new()), clip: 0,
            playback: Playback::default(), looping: true, speed: 1.0, group: false,
            event: 0, textures: Textures::default(),
        };
        viewer.load(resources);
        viewer.prepare(resources);
        viewer
    }

    fn load(&mut self, resources: &Resources) {
        self.clip = 0;
        self.event = 0;
        self.playback = Playback::default();
        self.animation = resources.animations.get(self.archive)
            .ok_or_else(|| "No animation packs found".to_owned())
            .and_then(|pack| pack.load_shared(self.row).map_err(|e| e.to_string()));
        if let Err(error) = &self.animation {
            log::warn!("Animation {} row {}: {error}", self.archive, self.row);
        }
    }

    fn prepare(&mut self, resources: &mut Resources) {
        let Ok(anim) = &self.animation else { return };
        let pack = resources.animations[self.archive].pack;
        self.textures.begin();
        let clip = &anim.clips[self.clip];
        let count = if self.group { 3 } else { 1 };
        for i in 0..count {
            let frame = (self.playback.index + i * clip.frames.len() / 3) % clip.frames.len();
            self.textures.prepare_actor(pack, clip, frame, resources);
        }
    }

    pub fn update(&mut self, dt: f32, input: &FrameInput, res: &mut Resources, effects: &mut Effects) {
        let key = |k| input.keys_pressed.contains(&k);
        let step = |i: usize, n: usize, prev: bool| if prev { (i + n - 1) % n } else { (i + 1) % n };
        if res.animations.is_empty() { return; }
        if key(KeyCode::Up) || key(KeyCode::Down) {
            self.archive = step(self.archive, res.animations.len(), key(KeyCode::Up));
            self.row = 0;
            self.load(res);
        } else if key(KeyCode::Left) || key(KeyCode::Right) {
            self.row = step(self.row, res.animations[self.archive].count, key(KeyCode::Left));
            self.load(res);
        }
        let Ok(anim) = &self.animation else { return };
        let old = self.clip;
        let prev = key(KeyCode::A) || key(KeyCode::Q);
        if prev || key(KeyCode::D) || key(KeyCode::E) {
            let current = &anim.clips[old];
            let change_action = key(KeyCode::Q) || key(KeyCode::E);
            let mut i = old;
            for _ in 0..anim.clips.len() {
                i = step(i, anim.clips.len(), prev);
                let candidate = &anim.clips[i];
                if change_action && candidate.action != current.action {
                    self.clip = anim.clips.iter().position(|c| {
                        c.action == candidate.action && c.direction == current.direction
                    }).unwrap_or(i);
                    break;
                }
                if !change_action && candidate.action == current.action {
                    self.clip = i;
                    break;
                }
            }
        }
        if old != self.clip || key(KeyCode::R) {
            self.event = 0;
            self.playback = Playback::default();
        }
        if key(KeyCode::L) { self.looping = !self.looping; }
        if key(KeyCode::G) { self.group = !self.group; }
        if key(KeyCode::Space) { self.playback.paused = !self.playback.paused; }
        if key(KeyCode::PageUp) { self.speed = (self.speed * 2.0).min(4.0); }
        if key(KeyCode::PageDown) { self.speed = (self.speed * 0.5).max(0.25); }
        let clip = &anim.clips[self.clip];
        if key(KeyCode::Comma) || key(KeyCode::Period) {
            self.playback.step(clip, if key(KeyCode::Comma) { -1 } else { 1 });
            self.event = clip.frames[self.playback.index].event;
        }
        self.playback.advance(clip, dt.min(0.1) * self.speed, self.looping, |frame| {
            if frame.event != 0 {
                self.event = frame.event;
                effects.trigger(frame.sound());
            }
        });
        self.prepare(res);
    }

    pub fn draw(&self, res: &Resources) {
        clear_background(Color::from_rgba(20, 26, 36, 255));
        let bottom = screen_height();
        centered_text("Up/Down: pack   Left/Right: row   Q/E: action   A/D: direction   G: group", bottom - 46.0, 19, LIGHTGRAY);
        centered_text("Space: pause   , / .: step   PgUp/Dn: speed   L: loop   R: replay   F8: title", bottom - 20.0, 19, LIGHTGRAY);
        let Some(pack) = res.animations.get(self.archive) else {
            centered_text("No animation packs", bottom * 0.5, 24, ORANGE);
            return;
        };
        let name = format!("{}    Row {} / {}", pack.name, self.row, pack.count);
        centered_text(&name, bottom - 128.0, 22, SKYBLUE);
        let anim = match &self.animation {
            Ok(anim) => anim,
            Err(error) => {
                centered_text(error, bottom * 0.5, 22, ORANGE);
                return;
            }
        };
        let clip = &anim.clips[self.clip];
        let viewport = ScreenPoint { x: screen_width() * 0.5, y: bottom * 0.5 };
        let count = if self.group { 3 } else { 1 };
        let mut sprites = Vec::new();
        for i in 0..count {
            let frame = (self.playback.index + i * clip.frames.len() / 3) % clip.frames.len();
            let point = WorldPoint { x: (i as f32 - (count - 1) as f32 * 0.5) * 180.0, y: bottom * 0.05 };
            if let Some(sprite) = self.textures.actor(pack.pack, clip, frame, point) {
                sprites.push(sprite);
            }
        }
        if sprites.is_empty() {
            centered_text("Frame unavailable", bottom * 0.5, 22, ORANGE);
        }
        draw_sprites(&Camera::default(), viewport, sprites);
        let frame = clip.frames[self.playback.index];
        let status = format!("ID {}   Action {}   Dir {}   Frame {}/{}   Graphic {}   Event {}",
            anim.id, clip.action, clip.direction, self.playback.index + 1, clip.frames.len(), frame.row, self.event);
        centered_text(&status, bottom - 100.0, 21, WHITE);
        let mode = format!("{}   {}   {}x", if self.playback.paused { "Paused" } else { "Playing" },
            if self.looping { "Loop" } else { "Once" }, self.speed);
        centered_text(&mode, bottom - 74.0, 20, GOLD);
    }
}
