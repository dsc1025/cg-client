use std::collections::{HashMap, hash_map::Entry};
use std::sync::atomic::{AtomicUsize, Ordering};

use cg_core::coords::WorldPoint;
use cg_core::resources::{Resources, animation::Clip};
use macroquad::prelude::*;

use crate::render::sprite::{Layer, Sprite};
use crate::render::texture;

mod map_atlas;
mod map_load;
pub(super) use map_load::MapLoad;

pub type Key = (usize, u64);

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageUse { Display, Entity, Icon, Map }

fn hit_mask(rgba: &[u8]) -> Vec<u8> {
    let mut mask = Vec::with_capacity(rgba.len().div_ceil(32));
    let mut blocks = rgba.chunks_exact(32);
    for p in &mut blocks {
        mask.push(u8::from(p[3] != 0)
            | (u8::from(p[7] != 0) << 1)
            | (u8::from(p[11] != 0) << 2)
            | (u8::from(p[15] != 0) << 3)
            | (u8::from(p[19] != 0) << 4)
            | (u8::from(p[23] != 0) << 5)
            | (u8::from(p[27] != 0) << 6)
            | (u8::from(p[31] != 0) << 7));
    }
    if !blocks.remainder().is_empty() {
        let mut bits = 0;
        for (i, pixel) in blocks.remainder().chunks_exact(4).enumerate() {
            bits |= u8::from(pixel[3] != 0) << i;
        }
        mask.push(bits);
    }
    mask
}

static ICON_COUNT: AtomicUsize = AtomicUsize::new(0);
static ICON_LOAD_US: AtomicUsize = AtomicUsize::new(0);
static ICON_UPLOAD_US: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn take_icon_timings() -> [usize; 3] {
    [&ICON_COUNT, &ICON_LOAD_US, &ICON_UPLOAD_US].map(|value| value.swap(0, Ordering::Relaxed))
}

pub struct ImageEntry {
    pub texture: Texture2D,
    region: Option<(usize, Rect)>,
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
        !self.opaque.is_empty() && self.opaque[i / 8] & (1 << (i % 8)) != 0
    }

    pub fn sprite(&self, position: WorldPoint, layer: Layer) -> Sprite<'_> {
        let source = self.region.map_or_else(|| {
            let size = self.texture.size();
            Rect::new(0.0, 0.0, size.x, size.y)
        }, |(_, rect)| rect);
        let size = vec2(source.w, source.h);
        Sprite {
            texture: &self.texture,
            source,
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
    pub(super) indexed: bool,
    atlas: map_atlas::MapAtlas,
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
    pub fn bytes(&self) -> usize { self.bytes }

    pub(super) fn take_for_map(&mut self) -> Self {
        let mut cache = std::mem::take(self);
        cache.entries.retain(|_, image| image.is_some());
        cache
    }

    pub fn begin(&mut self) {
        self.tick += 1;
        if self.bytes > 96 * 1024 * 1024 || self.entries.len() > 4096 {
            let before = self.bytes;
            self.entries.retain(|_, entry| {
                let Some(image) = entry else { return false };
                if image.last_used + 1 >= self.tick { return true; }
                let bytes = match image.region {
                    Some(region) => self.atlas.release(region),
                    None => image.texture.width() as usize * image.texture.height() as usize * 4,
                };
                self.bytes -= bytes + image.opaque.len();
                false
            });
            TEXTURE_BYTES.fetch_sub(before - self.bytes, Ordering::Relaxed);
        }
    }

    pub fn prepare(&mut self, key: Key, resources: &mut Resources) {
        self.prepare_image(key, 0, resources, ImageUse::Map);
    }

    pub(super) fn prepare_entity(&mut self, key: Key, palette_id: u16, resources: &mut Resources) {
        self.prepare_image(key, palette_id, resources, ImageUse::Entity);
    }

    pub fn prepare_icon(&mut self, key: Key, resources: &mut Resources) {
        self.prepare_image(key, 0, resources, ImageUse::Icon);
    }

    pub fn icon_cached(&mut self, key: Key) -> bool {
        let Some(entry) = self.entries.get_mut(&(key,0)) else { return false };
        if let Some(image) = entry { image.last_used = self.tick; }
        true
    }

    pub fn prepare_actor(&mut self, pack: usize, clip: &Clip, index: usize, resources: &mut Resources) {
        self.prepare_image((pack, clip.frames[index].row as u64), clip.palette, resources, ImageUse::Display);
    }

    fn prepare_image(&mut self, key: Key, palette_id: u16, resources: &mut Resources, usage: ImageUse) {
        let slot = match self.entries.entry((key, palette_id)) {
            Entry::Occupied(entry) => {
                let slot = entry.into_mut();
                let Some(image) = slot.as_mut() else { return };
                image.last_used = self.tick;
                if usage != ImageUse::Entity || !image.opaque.is_empty() { return; }
                slot
            }
            Entry::Vacant(entry) => entry.insert(None),
        };
        let mut step = crate::timing::UpdateTimer::new("palette");
        let icon_start = (usage == ImageUse::Icon).then(std::time::Instant::now);
        let selected = resources.animation_palette(palette_id).unwrap_or_else(|error| {
            log::warn!("Animation palette {palette_id}: {error}");
            None
        });
        step.next("graphic_load");
        let source = resources.graphic(key.0, key.1);
        step.next("rgba_decode");
        let image = match source {
            Ok((graphic, _, palette)) => match graphic.animation_rgba(
                if self.indexed { Some(&cg_core::resources::Palette::INDEXED) } else { palette },
                selected.as_deref()) {
                Ok(rgba) => {
                    let opaque = if usage == ImageUse::Entity {
                        step.next("hit_mask");
                        hit_mask(&rgba)
                    } else { Vec::new() };
                    if let Some(cached) = slot.as_mut() {
                        self.bytes += opaque.len();
                        TEXTURE_BYTES.fetch_add(opaque.len(), Ordering::Relaxed);
                        cached.opaque = opaque;
                        return;
                    }
                    step.next("texture_upload");
                    let upload_start = icon_start.map(|_| std::time::Instant::now());
                    let (texture, region, bytes) = if usage == ImageUse::Map {
                        self.atlas.upload(graphic.size, &rgba)
                    } else {
                        (texture::upload_rgba(graphic.size, &rgba), None, rgba.len())
                    };
                    if let Some((start, upload)) = icon_start.zip(upload_start) {
                        let elapsed = upload.elapsed();
                        ICON_COUNT.fetch_add(1, Ordering::Relaxed);
                        ICON_LOAD_US.fetch_add((upload - start).as_micros() as usize, Ordering::Relaxed);
                        ICON_UPLOAD_US.fetch_add(elapsed.as_micros() as usize, Ordering::Relaxed);
                    }
                    step.next("image_cache");
                    self.bytes += bytes + opaque.len();
                    TEXTURE_BYTES.fetch_add(bytes + opaque.len(), Ordering::Relaxed);
                    Some(ImageEntry {
                        texture, region,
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
        if image.is_some() { *slot = image; }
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
