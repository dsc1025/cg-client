use cg_core::camera::Camera;
use cg_core::coords::{ScreenPoint, Tile, WorldPoint};
use macroquad::prelude::*;

use crate::render::sprite::{Layer, Sprite, draw_sprites};

pub(super) struct Preview {
    atlas: Texture2D,
    pub translucent: bool,
}

impl Preview {
    pub fn new() -> Self {
        let mut image = Image::gen_image_color(24, 16, BLANK);
        let rows = [
            ".......g........",
            "......ggg.......",
            ".....lgggf......",
            "....llgggff.....",
            "...llggggfff....",
            ".....ggggf......",
            "....lggggff.....",
            "...llggggfff....",
            "..llgggggffff...",
            "....gggggff.....",
            "...lgggggfff....",
            "..llgggggffff...",
            ".llggggggfffff..",
            "......bbb.......",
            "......bbb.......",
            "......bbb.......",
        ];
        let pawn = [
            "..oooo..", ".oyyyyo.", ".oyyyyo.", "..oooo..",
            "...oo...", "..oyoo..", ".oyyooo.", "oooooooo",
        ];
        for (offset, pattern) in [(0, &rows[..]), (16, &pawn[..])] {
            for (y, row) in pattern.iter().enumerate() {
                for (x, pixel) in row.bytes().enumerate() {
                    let color = match pixel {
                        b'l' => Color::from_rgba(135, 215, 142, 255),
                        b'g' => Color::from_rgba(47, 161, 119, 255),
                        b'f' => Color::from_rgba(17, 94, 86, 255),
                        b'b' => BROWN,
                        b'o' => ORANGE,
                        b'y' => YELLOW,
                        _ => continue,
                    };
                    image.set_pixel(offset + x as u32, y as u32, color);
                }
            }
        }
        for (y, inset) in [2, 0, 0, 2].into_iter().enumerate() {
            for x in inset..8 - inset {
                image.set_pixel(16 + x, 8 + y as u32, WHITE);
            }
        }
        let atlas = Texture2D::from_image(&image);
        crate::render::texture::record_upload(image.bytes.len());
        atlas.set_filter(FilterMode::Nearest);
        Self { atlas, translucent: false }
    }

    pub fn draw(&self, camera: &Camera, viewport: ScreenPoint, cursor: WorldPoint) {
        let tree = Tile { x: 0, y: 0 }.center();
        let shadow = |position, width| Sprite {
            texture: &self.atlas,
            source: Rect::new(16.0, 8.0, 8.0, 4.0),
            position,
            size: vec2(width, width * 0.3),
            anchor: vec2(0.5, 0.5),
            tint: Color::new(0.0, 0.0, 0.0, 0.4),
            layer: Layer::Shadow,
            flip: (false, false),
        };
        let alpha = if self.translucent { 0.45 } else { 1.0 };
        let sprites = [
            Sprite {
                texture: &self.atlas,
                source: Rect::new(0.0, 0.0, 16.0, 16.0),
                position: tree,
                size: vec2(96.0, 96.0),
                anchor: vec2(7.5 / 16.0, 1.0),
                tint: Color::new(1.0, 1.0, 1.0, alpha),
                layer: Layer::Object,
                flip: (false, false),
            },
            Sprite {
                texture: &self.atlas,
                source: Rect::new(16.0, 0.0, 8.0, 8.0),
                position: cursor,
                size: vec2(32.0, 32.0),
                anchor: vec2(0.5, 1.0),
                tint: WHITE,
                layer: Layer::Object,
                flip: (false, false),
            },
            shadow(tree, 60.0),
            shadow(cursor, 36.0),
        ];
        draw_sprites(camera, viewport, sprites);
    }
}
