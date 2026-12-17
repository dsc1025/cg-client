use crate::{get_context, get_quad_context, math::Rect, texture::Image, Color};

use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
pub struct Sprite {
    pub rect: Rect,
}

#[derive(Debug, Eq, PartialEq, Hash, Clone, Copy)]
pub enum SpriteKey {
    Texture(miniquad::TextureId),
    Id(u64),
}
pub struct Atlas {
    pub(super) growths: u32,
    pub(super) uploads: u64,
    pub(super) upload_bytes: u64,
    pub(super) partial_uploads: u64,
    pub(super) partial_bytes: u64,
    texture: miniquad::TextureId,
    image: Image,
    pub sprites: HashMap<SpriteKey, Sprite>,
    cursor_x: usize,
    cursor_y: usize,
    max_line_height: usize,
    resize_pending: bool,
    dirty_rows: Vec<[usize; 4]>,
    upload_buffer: Vec<u8>,

    filter: miniquad::FilterMode,

    unique_id: u64,
}

impl Drop for Atlas {
    fn drop(&mut self) {
        let ctx = &mut get_context().quad_context;
        ctx.delete_texture(self.texture);
    }
}

impl Atlas {
    // pixel gap between glyphs in the atlas
    const GAP: usize = 2;
    // well..
    const UNIQUENESS_OFFSET: u64 = 100000;

    pub fn new(ctx: &mut dyn miniquad::RenderingBackend, filter: miniquad::FilterMode) -> Atlas {
        let image = Image::gen_image_color(512, 512, Color::new(0.0, 0.0, 0.0, 0.0));
        let texture = ctx.new_texture_from_rgba8(image.width, image.height, &image.bytes);
        ctx.texture_set_filter(
            texture,
            miniquad::FilterMode::Nearest,
            miniquad::MipmapFilterMode::None,
        );

        Atlas {
            growths: 0,
            uploads: 1,
            upload_bytes: image.bytes.len() as u64,
            partial_uploads: 0,
            partial_bytes: 0,
            image,
            texture,
            cursor_x: 0,
            cursor_y: 0,
            resize_pending: false,
            dirty_rows: Vec::new(),
            upload_buffer: Vec::new(),
            max_line_height: 0,
            sprites: HashMap::new(),
            filter,
            unique_id: Self::UNIQUENESS_OFFSET,
        }
    }

    pub fn new_unique_id(&mut self) -> SpriteKey {
        self.unique_id += 1;

        SpriteKey::Id(self.unique_id)
    }

    pub fn set_filter(&mut self, filter_mode: miniquad::FilterMode) {
        let ctx = get_quad_context();
        self.filter = filter_mode;
        ctx.texture_set_filter(self.texture, filter_mode, miniquad::MipmapFilterMode::None);
    }

    pub fn get(&self, key: SpriteKey) -> Option<Sprite> {
        self.sprites.get(&key).cloned()
    }

    pub const fn width(&self) -> u16 {
        self.image.width
    }

    pub const fn height(&self) -> u16 {
        self.image.height
    }

    pub fn texture(&mut self) -> miniquad::TextureId {
        if self.resize_pending {
            // Queued draws still use the old texture and its original UVs.
            get_context().textures.retire_atlas(self.texture);
            let ctx = get_quad_context();
            self.texture = ctx.new_texture_from_rgba8(
                self.image.width, self.image.height, &self.image.bytes,
            );
            ctx.texture_set_filter(self.texture, self.filter, miniquad::MipmapFilterMode::None);
            self.resize_pending = false;
            self.uploads += 1;
            self.upload_bytes += self.image.bytes.len() as u64;
        } else if !self.dirty_rows.is_empty() {
            let ctx = get_quad_context();
            let stride = self.image.width as usize * 4;
            for [x, y, width, height] in self.dirty_rows.drain(..) {
                self.upload_buffer.clear();
                for row in y..y + height {
                    let offset = row * stride + x * 4;
                    self.upload_buffer.extend_from_slice(&self.image.bytes[offset..offset + width * 4]);
                }
                ctx.texture_update_part(
                    self.texture, x as i32, y as i32, width as i32, height as i32, &self.upload_buffer,
                );
                let bytes = self.upload_buffer.len() as u64;
                self.uploads += 1;
                self.upload_bytes += bytes;
                self.partial_uploads += 1;
                self.partial_bytes += bytes;
            }
        }

        self.texture
    }

    pub fn get_uv_rect(&self, key: SpriteKey) -> Option<Rect> {
        self.get(key).map(|sprite| {
            let (w, h) = (self.image.width, self.image.height);

            Rect::new(
                sprite.rect.x / w as f32,
                sprite.rect.y / h as f32,
                sprite.rect.w / w as f32,
                sprite.rect.h / h as f32,
            )
        })
    }

    fn grow(&mut self) {
        let width = self.image.width.checked_mul(2).expect("atlas width overflow");
        let height = self.image.height.checked_mul(2).expect("atlas height overflow");
        let old_stride = self.image.width as usize * 4;
        let stride = width as usize * 4;
        let mut bytes = vec![0; stride * height as usize];
        for (src, dst) in self.image.bytes.chunks_exact(old_stride).zip(bytes.chunks_exact_mut(stride)) {
            dst[..old_stride].copy_from_slice(src);
        }
        self.image = Image { width, height, bytes };
        self.growths += 1;
        self.resize_pending = true;
        self.dirty_rows.clear();
    }

    pub fn cache_sprite(&mut self, key: SpriteKey, sprite: Image) {
        let (width, height) = (sprite.width as usize, sprite.height as usize);
        if width == 0 || height == 0 {
            self.sprites.insert(key, Sprite { rect: Rect::new(0.0, 0.0, width as f32, height as f32) });
            return;
        }

        let padded = width + 2 * Self::GAP;
        if self.cursor_x + padded > self.image.width as usize && self.cursor_x != 0 {
            self.cursor_y += self.max_line_height + 2 * Self::GAP;
            self.cursor_x = 0;
            self.max_line_height = 0;
        }
        while padded > self.image.width as usize || self.cursor_y + height > self.image.height as usize {
            self.grow();
        }

        let x = self.cursor_x + Self::GAP;
        let y = self.cursor_y;
        self.cursor_x += padded;
        self.max_line_height = self.max_line_height.max(height);
        let stride = self.image.width as usize * 4;
        for (row, src) in sprite.bytes.chunks_exact(width * 4).enumerate() {
            let offset = (y + row) * stride + x * 4;
            self.image.bytes[offset..offset + src.len()].copy_from_slice(src);
        }

        if !self.resize_pending {
            // The shelf allocator appends left to right, so only the last row can grow.
            match self.dirty_rows.last_mut() {
                Some([left, top, w, h]) if *top == y => {
                    *w = x + width - *left;
                    *h = (*h).max(height);
                }
                _ => self.dirty_rows.push([x, y, width, height]),
            }
        }
        self.sprites.insert(key, Sprite {
            rect: Rect::new(x as f32, y as f32, width as f32, height as f32),
        });
    }
}
