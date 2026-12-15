use cg_core::camera::Camera;
use cg_core::coords::{ScreenPoint, WorldPoint};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Ground,
    Shadow,
    Object,
}

pub struct Sprite<'a> {
    pub texture: &'a Texture2D,
    pub source: Rect,
    pub position: WorldPoint,
    pub size: Vec2,
    pub anchor: Vec2,
    pub tint: Color,
    pub layer: Layer,
    pub flip: (bool, bool),
}

pub fn draw_sprites<'a>(
    camera: &Camera,
    viewport: ScreenPoint,
    sprites: impl IntoIterator<Item = Sprite<'a>>,
) {
    let mut visible = Vec::new();
    for sprite in sprites {
        let point = camera.project(sprite.position, viewport);
        let size = sprite.size * camera.zoom();
        let top_left = vec2(point.x, point.y) - size * sprite.anchor;
        if top_left.x + size.x <= 0.0 || top_left.y + size.y <= 0.0
            || top_left.x >= viewport.x * 2.0 || top_left.y >= viewport.y * 2.0
        {
            continue;
        }
        visible.push((sprite, top_left, size));
    }
    visible.sort_by(|(a, ..), (b, ..)| {
        a.layer.cmp(&b.layer).then_with(|| a.position.y.total_cmp(&b.position.y))
    });
    for (sprite, pos, size) in visible {
        draw_texture_ex(
            sprite.texture,
            pos.x,
            pos.y,
            sprite.tint,
            DrawTextureParams {
                dest_size: Some(size),
                source: Some(sprite.source),
                flip_x: sprite.flip.0,
                flip_y: sprite.flip.1,
                ..Default::default()
            },
        );
    }
}
