use cg_core::resources::Resources;
use macroquad::prelude::*;

use super::centered_text;
use crate::input::FrameInput;
use crate::render::texture;

#[derive(Default)]
pub(super) struct Browser {
    pack: usize,
    row: u64,
    requests: u64,
    status: String,
    preview: Option<((usize, u64), Texture2D)>,
    embedded: bool,
}

impl Browser {
    pub fn new(resources: &mut Resources) -> Self {
        let mut browser = Self::default();
        browser.load(resources);
        browser
    }

    fn load(&mut self, resources: &mut Resources) {
        self.requests += 1;
        if resources.packs().is_empty() {
            self.status = "No graphic packs found. Check resource_dir and bin/.".into();
            return;
        }
        self.status = match resources.graphic(self.pack, self.row) {
            Ok((graphic, hit, palette)) => {
                self.embedded = graphic.bytes[2] >= 2
                    && graphic.bytes.get(16..20).is_some_and(|p| p != [0, 0, 0, 0]);
                let key = (self.pack, self.row);
                if self.preview.as_ref().map(|(id, _)| *id) != Some(key) {
                    self.preview = None;
                    match texture::upload(graphic, palette) {
                        Ok(texture) => self.preview = Some((key, texture)),
                        Err(error) => {
                            log::warn!("Decode pack {} row {}: {error}", self.pack, self.row);
                            self.status = format!("RD {}: {error}", graphic.bytes[2]);
                            return;
                        }
                    }
                }
                format!(
                    "{}    ID {}    {} x {}    Offset ({}, {})    RD {}    {} bytes @ {}",
                    if hit { "HIT" } else { "MISS" },
                    graphic.id, graphic.size.0, graphic.size.1,
                    graphic.anchor.0, graphic.anchor.1, graphic.bytes[2],
                    graphic.bytes.len(), graphic.offset
                )
            }
            Err(error) => {
                self.preview = None;
                log::warn!("Graphic pack {} row {}: {error}", self.pack, self.row);
                format!("Read failed: {error}")
            }
        };
    }

    pub fn update(&mut self, input: &FrameInput, resources: &mut Resources) {
        let keys = &input.keys_pressed;
        if keys.contains(&KeyCode::PageUp) || keys.contains(&KeyCode::PageDown) {
            resources.cycle_palette(if keys.contains(&KeyCode::PageUp) { -1 } else { 1 });
            if !self.embedded {
                self.preview = None;
            }
            self.load(resources);
            return;
        }
        if keys.contains(&KeyCode::Enter) {
            self.load(resources);
            return;
        }
        if keys.contains(&KeyCode::C) {
            resources.clear_cache();
            self.preview = None;
            self.status = "Cache cleared. Press Enter to read again.".into();
            return;
        }
        let packs = resources.packs();
        if packs.is_empty() {
            return;
        }
        if keys.contains(&KeyCode::Up) || keys.contains(&KeyCode::Down) {
            let step = if keys.contains(&KeyCode::Up) { packs.len() - 1 } else { 1 };
            self.pack = (self.pack + step) % packs.len();
            self.row = 0;
        } else if keys.contains(&KeyCode::Left) {
            self.row = self.row.saturating_sub(1);
        } else if keys.contains(&KeyCode::Right) {
            self.row = (self.row + 1).min(packs[self.pack].count.saturating_sub(1));
        } else {
            return;
        }
        self.load(resources);
    }

    pub fn draw(&self, resources: &Resources) {
        clear_background(Color::from_rgba(20, 26, 36, 255));
        let bottom = screen_height();
        let packs = resources.packs();
        let (items, bytes) = resources.cache_usage();
        let summary = format!(
            "{} files    {} graphic packs    Cache: {items} entries / {bytes} bytes    Requests: {}",
            resources.file_count(), packs.len(), self.requests
        );
        if let Some((_, texture)) = &self.preview {
            draw_preview(texture, 140.0, bottom - 130.0);
        }
        centered_text(&summary, bottom - 101.0, 20, LIGHTGRAY);
        if let Some(pack) = packs.get(self.pack) {
            let mode = if self.embedded { "Embedded" } else { "Global" };
            let label = format!("{}    Row {}    ({} records)    {}    {}",
                pack.name, self.row, pack.count, mode, resources.palette_name());
            centered_text(&label, bottom - 75.0, 23, SKYBLUE);
        }
        centered_text(&self.status, bottom - 49.0, 21, WHITE);
        centered_text("Up/Down: pack   Left/Right: row   PgUp/Dn: palette   Enter: read   C: clear   F7: title", bottom - 17.0, 19, LIGHTGRAY);
    }
}

fn draw_preview(texture: &Texture2D, top: f32, bottom: f32) {
    let available = vec2(screen_width() - 32.0, bottom - top);
    if available.x <= 0.0 || available.y <= 0.0 {
        return;
    }
    let scale = (available / texture.size()).min_element().min(4.0);
    let size = texture.size() * scale;
    let x = ((screen_width() - size.x) * 0.5).round();
    let y = ((top + bottom - size.y) * 0.5).round();
    let cell = 16.0;
    draw_rectangle(x, y, size.x, size.y, Color::from_rgba(46, 54, 66, 255));
    for row in 0..(size.y / cell).ceil() as usize {
        for col in ((row % 2)..(size.x / cell).ceil() as usize).step_by(2) {
            let dx = col as f32 * cell;
            let dy = row as f32 * cell;
            draw_rectangle(
                x + dx, y + dy, cell.min(size.x - dx), cell.min(size.y - dy),
                Color::from_rgba(63, 73, 87, 255),
            );
        }
    }
    draw_texture_ex(texture, x, y, WHITE, DrawTextureParams {
        dest_size: Some(size),
        ..Default::default()
    });
}
