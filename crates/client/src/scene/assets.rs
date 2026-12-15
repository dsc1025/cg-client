use std::collections::HashMap;

use cg_core::coords::WorldPoint;
use cg_core::resources::{Resources, animation::Clip};
use macroquad::prelude::*;

use crate::render::sprite::{Layer, Sprite};
use crate::render::texture;

pub type Key = (usize, u64);

pub struct ImageEntry {
    pub texture: Texture2D,
    pub offset: Vec2,
    last_used: u64,
}

impl ImageEntry {
    pub fn sprite(&self, position: WorldPoint, layer: Layer) -> Sprite<'_> {
        let size = self.texture.size();
        Sprite {
            texture: &self.texture,
            source: Rect::new(0.0, 0.0, size.x, size.y),
            position,
            size,
            anchor: -self.offset / size,
            tint: WHITE,
            layer,
            flip: (false, false),
        }
    }
}

#[derive(Default)]
pub struct Textures {
    entries: HashMap<Key, Option<ImageEntry>>,
    tick: u64,
    bytes: usize,
}

impl Textures {
    pub fn begin(&mut self) {
        self.tick += 1;
        if self.bytes > 96 * 1024 * 1024 || self.entries.len() > 4096 {
            self.entries.retain(|_, entry| {
                let Some(image) = entry else { return false };
                if image.last_used + 1 >= self.tick { return true; }
                self.bytes -= image.texture.width() as usize * image.texture.height() as usize * 4;
                false
            });
        }
    }

    pub fn prepare(&mut self, key: Key, resources: &mut Resources) {
        if let Some(entry) = self.entries.get_mut(&key) {
            if let Some(image) = entry { image.last_used = self.tick; }
            return;
        }
        let image = match resources.graphic(key.0, key.1) {
            Ok((graphic, _, palette)) => match texture::upload(graphic, palette) {
                Ok(texture) => {
                    self.bytes += graphic.size.0 as usize * graphic.size.1 as usize * 4;
                    Some(ImageEntry {
                        texture,
                        offset: vec2(graphic.anchor.0 as f32, graphic.anchor.1 as f32),
                        last_used: self.tick,
                    })
                }
                Err(error) => {
                    log::warn!("Decode {key:?}: {error}");
                    None
                }
            },
            Err(error) => {
                log::warn!("Read {key:?}: {error}");
                None
            }
        };
        self.entries.insert(key, image);
    }

    pub fn get(&self, key: Key) -> Option<&ImageEntry> {
        self.entries.get(&key)?.as_ref()
    }

    pub fn actor(&self, pack: usize, clip: &Clip, index: usize, point: WorldPoint) -> Option<Sprite<'_>> {
        let frame = clip.frames[index];
        let entry = self.get((pack, frame.row as u64))?;
        let mut sprite = entry.sprite(point, Layer::Object);
        sprite.anchor -= vec2(frame.dx as f32, frame.dy as f32) / sprite.size;
        sprite.flip = (clip.flags & 1 != 0, clip.flags & 2 != 0);
        if sprite.flip.0 { sprite.anchor.x = 1.0 - sprite.anchor.x; }
        if sprite.flip.1 { sprite.anchor.y = 1.0 - sprite.anchor.y; }
        Some(sprite)
    }
}

#[derive(Default)]
pub struct Effects {
    pub(super) pending: Vec<u16>,
}

impl Effects {
    pub fn trigger(&mut self, id: u16) {
        if id != 0 && !self.pending.contains(&id) {
            self.pending.push(id);
        }
    }
}
