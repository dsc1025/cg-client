use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use cg_core::coords::WorldPoint;
use cg_core::resources::{Resources, animation::Clip};
use macroquad::prelude::*;

use crate::render::sprite::{Layer, Sprite};
use crate::render::texture;

pub type Key = (usize, u64);

pub struct ImageEntry {
    pub texture: Texture2D,
    pub offset: Vec2,
    opaque: Vec<u8>,
    last_used: u64,
}

impl ImageEntry {
    pub fn hit(&self, sprite: &Sprite<'_>, local: Vec2) -> bool {
        let point = local + sprite.anchor * sprite.size;
        if point.x < 0.0 || point.y < 0.0 || point.x >= sprite.size.x || point.y >= sprite.size.y {
            return false;
        }
        let width = sprite.size.x as usize;
        let mut x = point.x as usize;
        let mut y = point.y as usize;
        if sprite.flip.0 { x = width - 1 - x; }
        if sprite.flip.1 { y = sprite.size.y as usize - 1 - y; }
        let i = y * width + x;
        self.opaque.is_empty() || self.opaque[i / 8] & (1 << (i % 8)) != 0
    }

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
    entries: HashMap<(Key, u16), Option<ImageEntry>>,
    tick: u64,
    bytes: usize,
}

static TEXTURE_BYTES: AtomicUsize = AtomicUsize::new(0);

impl Drop for Textures {
    fn drop(&mut self) {
        TEXTURE_BYTES.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

impl Textures {
    pub fn total_bytes() -> usize { TEXTURE_BYTES.load(Ordering::Relaxed) }

    pub fn begin(&mut self) {
        self.tick += 1;
        if self.bytes > 96 * 1024 * 1024 || self.entries.len() > 4096 {
            let before = self.bytes;
            self.entries.retain(|_, entry| {
                let Some(image) = entry else { return false };
                if image.last_used + 1 >= self.tick { return true; }
                self.bytes -= image.texture.width() as usize * image.texture.height() as usize * 4 + image.opaque.len();
                false
            });
            TEXTURE_BYTES.fetch_sub(before - self.bytes, Ordering::Relaxed);
        }
    }

    pub fn prepare(&mut self, key: Key, resources: &mut Resources) {
        self.prepare_image(key, 0, resources, true);
    }

    pub fn prepare_icon(&mut self, key: Key, resources: &mut Resources) {
        self.prepare_image(key, 0, resources, false);
    }

    pub fn icon_cached(&mut self, key: Key) -> bool {
        let Some(entry) = self.entries.get_mut(&(key,0)) else { return false };
        if let Some(image) = entry { image.last_used = self.tick; }
        true
    }

    pub fn prepare_actor(&mut self, pack: usize, clip: &Clip, index: usize, resources: &mut Resources) {
        self.prepare_image((pack, clip.frames[index].row as u64), clip.palette, resources, true);
    }

    fn prepare_image(&mut self, key: Key, palette_id: u16, resources: &mut Resources, hit_mask: bool) {
        if let Some(entry) = self.entries.get_mut(&(key, palette_id)) {
            if let Some(image) = entry { image.last_used = self.tick; }
            return;
        }
        let selected = resources.animation_palette(palette_id).unwrap_or_else(|error| {
            log::warn!("Animation palette {palette_id}: {error}");
            None
        });
        let image = match resources.graphic(key.0, key.1) {
            Ok((graphic, _, palette)) => match graphic.animation_rgba(palette, selected.as_deref()) {
                Ok(rgba) => {
                    let texture = texture::upload_rgba(graphic.size, &rgba);
                    let mut opaque = Vec::new();
                    if hit_mask {
                        opaque.resize(rgba.len().div_ceil(32),0u8);
                        for (i, pixel) in rgba.chunks_exact(4).enumerate() {
                            if pixel[3] != 0 { opaque[i / 8] |= 1 << (i % 8); }
                        }
                    }
                    self.bytes += rgba.len() + opaque.len();
                    TEXTURE_BYTES.fetch_add(rgba.len() + opaque.len(), Ordering::Relaxed);
                    Some(ImageEntry {
                        texture,
                        opaque,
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
        self.entries.insert((key, palette_id), image);
    }

    pub fn get(&self, key: Key) -> Option<&ImageEntry> {
        self.entries.get(&(key, 0))?.as_ref()
    }

    pub fn actor_image(&self, pack: usize, clip: &Clip, index: usize) -> Option<&ImageEntry> {
        let key = (pack, clip.frames[index].row as u64);
        self.entries.get(&(key, clip.palette))?.as_ref()
    }

    pub fn actor(&self, pack: usize, clip: &Clip, index: usize, point: WorldPoint) -> Option<Sprite<'_>> {
        let frame = clip.frames[index];
        let entry = self.actor_image(pack, clip, index)?;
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
