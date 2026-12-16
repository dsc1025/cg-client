use std::collections::HashMap;

use macroquad::{miniquad::window, prelude::*};

struct Label {
    texture: Texture2D,
    top: i32,
    used: u64,
    bytes: usize,
}

pub(super) struct Names {
    face: fontdue::Font,
    size: u32,
    labels: HashMap<String, Label>,
    bytes: usize,
    tick: u64,
}

impl Names {
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        let face = fontdue::Font::from_bytes(bytes, Default::default()).ok()?;
        Some(Self { face, size: 0, labels: HashMap::new(), bytes: 0, tick: 0 })
    }

    pub fn draw(&mut self, text: &str, center: f32, y: f32, color: Color, highlight: bool) -> Option<()> {
        let scale = window::dpi_scale();
        let size = (16.0 * scale).round() as u32;
        if size != self.size {
            self.size = size;
            self.labels.clear();
            self.bytes = 0;
        }
        if !self.labels.contains_key(text) {
            let label = self.render(text)?;
            while self.bytes + label.bytes > 16 * 1024 * 1024 || self.labels.len() >= 1024 {
                let oldest = self.labels.iter().min_by_key(|(_,entry)| entry.used)?.0.clone();
                self.bytes -= self.labels.remove(&oldest)?.bytes;
            }
            self.bytes += label.bytes;
            self.labels.insert(text.to_owned(), label);
        }
        self.tick += 1;
        let label = self.labels.get_mut(text)?;
        label.used = self.tick;
        let size = label.texture.size() / scale;
        let x = ((center * scale).round() - (label.texture.width() * 0.5).floor()) / scale;
        let top = ((y * scale).round() + label.top as f32) / scale;
        if highlight {
            draw_rectangle(x-4.0, top-2.0, size.x+8.0, size.y+4.0, Color::from_rgba(8,16,24,210));
        }
        draw_texture_ex(&label.texture, x, top, color, DrawTextureParams {
            dest_size: Some(size), ..Default::default()
        });
        Some(())
    }

    fn render(&self, text: &str) -> Option<Label> {
        let mut glyphs = Vec::new();
        let (mut pen, mut left, mut top, mut right, mut bottom) = (0i32, 0, 0, 0, 0);
        for ch in text.chars() {
            let (glyph, bitmap) = self.face.rasterize(ch, self.size as f32);
            if glyph.width > 0 && glyph.height > 0 {
                let x = pen + glyph.xmin;
                let y = -glyph.ymin - glyph.height as i32;
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + glyph.width as i32);
                bottom = bottom.max(y + glyph.height as i32);
                glyphs.push((x, y, glyph.width, bitmap));
            }
            pen += glyph.advance_width.round() as i32;
            if pen > 2046 { return None; }
        }
        let width = (right.max(pen)-left+2) as usize;
        let height = (bottom-top+2) as usize;
        if glyphs.is_empty() || width > 2048 || height > 256 { return None; }
        let mut mask = vec![0u8; width*height];
        for (x,y,w,data) in glyphs {
            let start = (y-top+1) as usize * width + (x-left+1) as usize;
            for (row, src) in data.chunks_exact(w).enumerate() {
                for (col, &alpha) in src.iter().enumerate() {
                    let i = start + row*width + col;
                    mask[i] = mask[i].max(alpha);
                }
            }
        }
        let mut rgba = Vec::with_capacity(mask.len()*4);
        for (i, &ink) in mask.iter().enumerate() {
            let mut edge = 0;
            for row in (i/width).saturating_sub(1)..=(i/width+1).min(height-1) {
                for col in (i%width).saturating_sub(1)..=(i%width+1).min(width-1) {
                    edge = edge.max(mask[row*width+col]);
                }
            }
            let alpha = u32::from(ink) + (255-u32::from(ink))*u32::from(edge)*200/65025;
            let value = (u32::from(ink)*255/alpha.max(1)) as u8;
            rgba.extend_from_slice(&[value,value,value,alpha as u8]);
        }
        let texture = Texture2D::from_rgba8(width as u16, height as u16, &rgba);
        texture.set_filter(FilterMode::Nearest);
        Some(Label { texture, top: top-1, used: 0, bytes: rgba.len() })
    }
}
