use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use macroquad::prelude::{Color, DrawTextureParams, Image, Rect, Texture2D, draw_texture_ex, vec2};
use macroquad::miniquad::window;
use crate::render::texture;

pub(crate) const SIDE: usize = 512;
const GAP: usize = 2;

#[derive(Clone, Copy, Default)]
pub(crate) struct FontAtlasStats {
    pub pages: usize,
    pub glyphs: usize,
    pub growths: usize,
    pub uploads: u64,
    pub upload_bytes: u64,
    pub partial_uploads: u64,
    pub partial_bytes: u64,
}

struct Glyph {
    page: usize,
    rect: Rect,
    offset: (f32, f32),
    advance: f32,
}

struct Atlas {
    face: fontdue::Font,
    glyphs: HashMap<(char, u16), Glyph>,
    pages: Vec<Texture2D>,
    x: usize,
    y: usize,
    height: usize,
    start: usize,
    strip: Vec<u8>,
    upload: Image,
    stats: FontAtlasStats,
}

#[derive(Clone)]
pub(super) struct Font(Rc<RefCell<Atlas>>);

thread_local! {
    static MAIN: RefCell<Weak<RefCell<Atlas>>> = const { RefCell::new(Weak::new()) };
}

impl Font {
    pub fn load(bytes: Vec<u8>) -> Option<Self> {
        let face = fontdue::Font::from_bytes(bytes, Default::default()).ok()?;
        Some(Self(Rc::new(RefCell::new(Atlas {
            face, glyphs: HashMap::new(), pages: Vec::new(),
            x: 0, y: 0, height: 0, start: 0, strip: Vec::new(),
            upload: Image { bytes: Vec::new(), width: 0, height: 0 },
            stats: Default::default(),
        }))))
    }

    pub fn set_main(&self) { MAIN.with_borrow_mut(|slot| *slot = Rc::downgrade(&self.0)); }
    pub fn main() -> Option<Self> { MAIN.with_borrow(|slot| slot.upgrade().map(Self)) }
    pub fn stats(&self) -> FontAtlasStats { self.0.borrow().stats }

    pub fn prepare(&self, text: &str, size: u16) {
        let px = (size as f32 * window::dpi_scale()).ceil() as u16;
        let mut atlas = self.0.borrow_mut();
        for c in text.chars() { atlas.cache(c, px); }
    }

    pub fn width(&self, text: &str, size: u16) -> f32 {
        let dpi = window::dpi_scale();
        let px = (size as f32 * dpi).ceil() as u16;
        let mut atlas = self.0.borrow_mut();
        let mut width = 0.0;
        let mut previous = None;
        for c in text.chars() {
            width += atlas.kerning(previous, c, px);
            width += atlas.cache(c, px);
            previous = Some(c);
        }
        width / dpi
    }

    pub fn draw(&self, text: &str, x: f32, y: f32, size: u16, color: Color) {
        self.draw_clipped(text,x,y,size,color,None);
    }

    pub fn draw_clipped(&self, text: &str, x: f32, y: f32, size: u16, color: Color, clip: Option<(f32,f32)>) {
        let dpi = window::dpi_scale();
        let px = (size as f32 * dpi).ceil() as u16;
        let mut atlas = self.0.borrow_mut();
        atlas.flush();
        let mut pen = 0.0;
        let mut previous = None;
        for (index, c) in text.char_indices() {
            let glyph = if let Some(glyph) = atlas.glyphs.get(&(c, px)) {
                glyph
            } else {
                for missing in text[index..].chars() { atlas.cache(missing, px); }
                atlas.flush();
                &atlas.glyphs[&(c, px)]
            };
            pen += atlas.kerning(previous, c, px);
            previous = Some(c);
            let mut rect = glyph.rect;
            let mut left = x+(pen+glyph.offset.0)/dpi;
            if let Some((min,max)) = clip {
                let cut = ((min-left)*dpi).max(0.0);
                rect.x += cut;
                left = left.max(min);
                rect.w = (rect.w-cut).min((max-left)*dpi);
            }
            if rect.w > 0.0 && rect.h > 0.0 {
                draw_texture_ex(&atlas.pages[glyph.page], left, y+glyph.offset.1/dpi,
                    color, DrawTextureParams {
                        source: Some(rect), dest_size: Some(vec2(rect.w/dpi,rect.h/dpi)), ..Default::default()
                    });
            }
            pen += glyph.advance;
        }
    }
}

impl Atlas {
    fn kerning(&self, previous: Option<char>, c: char, px: u16) -> f32 {
        previous.and_then(|left| self.face.horizontal_kern(left, c, px as f32)).unwrap_or(0.0)
    }

    fn cache(&mut self, c: char, px: u16) -> f32 {
        if let Some(glyph) = self.glyphs.get(&(c, px)) { return glyph.advance; }
        let (m, alpha) = self.face.rasterize(c, px as f32);
        let (w, h) = (m.width, m.height);
        let mut rect = Rect::default();
        if w > 0 && h > 0 && w <= SIDE && h <= SIDE {
            if self.x + w > SIDE {
                self.flush();
                self.y += self.height + GAP;
                self.x = 0;
                self.start = 0;
                self.height = 0;
            }
            if self.pages.is_empty() || self.y + h > SIDE {
                self.flush();
                self.x = 0;
                self.start = 0;
                self.y = 0;
                self.height = 0;
                let blank = vec![0; SIDE * SIDE * 4];
                self.pages.push(texture::upload_rgba((SIDE as u32, SIDE as u32), &blank));
                self.stats.pages = self.pages.len();
                self.stats.growths = self.pages.len() - 1;
                self.stats.uploads += 1;
                self.stats.upload_bytes += blank.len() as u64;
            }
            rect = Rect::new(self.x as f32, self.y as f32, w as f32, h as f32);
            self.height = self.height.max(h);
            self.strip.resize(SIDE * self.height * 4, 0);
            for (row, pixels) in alpha.chunks_exact(w).enumerate() {
                let offset = (row * SIDE + self.x) * 4;
                for (out, &a) in self.strip[offset..].chunks_exact_mut(4).zip(pixels) {
                    out.copy_from_slice(&[255,255,255,a]);
                }
            }
            self.x += w + GAP;
        }
        self.glyphs.insert((c, px), Glyph {
            page: self.pages.len().saturating_sub(1), rect, advance: m.advance_width,
            offset: (m.xmin as f32, -m.ymin as f32 - h as f32),
        });
        self.stats.glyphs = self.glyphs.len();
        m.advance_width
    }

    fn flush(&mut self) {
        if self.start == self.x { return; }
        let width = self.x - GAP - self.start;
        let image = &mut self.upload;
        image.width = width as u16;
        image.height = self.height as u16;
        image.bytes.clear();
        for row in self.strip.chunks_exact(SIDE * 4) {
            image.bytes.extend_from_slice(&row[self.start*4..(self.start+width)*4]);
        }
        self.pages.last().unwrap().update_part(image, self.start as i32, self.y as i32,
            width as i32, self.height as i32);
        texture::record_upload(image.bytes.len());
        self.stats.uploads += 1;
        self.stats.partial_uploads += 1;
        self.stats.upload_bytes += image.bytes.len() as u64;
        self.stats.partial_bytes += image.bytes.len() as u64;
        self.start = self.x;
        self.strip.clear();
    }
}
