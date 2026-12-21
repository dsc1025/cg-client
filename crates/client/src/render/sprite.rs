use cg_core::camera::Camera;
use cg_core::coords::{ScreenPoint, WorldPoint, TILE_HEIGHT, TILE_WIDTH};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Ground,
    Shadow,
    Object,
    Scenery(u8, u8),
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

impl Sprite<'_> {
    pub fn depth_at(&self, x: f32) -> f32 {
        let Layer::Scenery(east, south) = self.layer else { return self.position.y };
        let across = (x - self.position.x) / (TILE_WIDTH * 0.5);
        let span = if across >= 0.0 { east } else { south };
        self.position.y - across.abs().min(f32::from(span.saturating_sub(1))) * (TILE_HEIGHT * 0.5)
    }

    fn sort_layer(&self) -> Layer {
        match self.layer {
            Layer::Scenery(..) => Layer::Scenery(1, 1),
            layer => layer,
        }
    }
}

fn order_objects(objects: &mut [(Sprite<'_>, Vec2, Vec2)]) {
    let split = objects.partition_point(|(s, ..)| s.layer == Layer::Object);
    if split == 0 || split == objects.len() { return; }
    let mut actors = split;
    let mut scenery = objects.len();
    let mut destination = vec![0; objects.len()];
    for to in (0..objects.len()).rev() {
        let take_actor = actors > 0 && (scenery == split || {
            let actor = &objects[actors - 1].0;
            let object = &objects[scenery - 1].0;
            actor.position.y >= object.depth_at(actor.position.x)
        });
        if take_actor {
            actors -= 1;
            destination[actors] = to;
        } else {
            scenery -= 1;
            destination[scenery] = to;
        }
    }
    for i in 0..objects.len() {
        while destination[i] != i {
            let j = destination[i];
            objects.swap(i,j);
            destination.swap(i,j);
        }
    }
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
        a.sort_layer().cmp(&b.sort_layer()).then_with(|| a.position.y.total_cmp(&b.position.y))
            .then_with(|| if matches!(a.layer, Layer::Scenery(..)) {
                a.position.x.total_cmp(&b.position.x)
            } else { std::cmp::Ordering::Equal })
    });
    let first = visible.partition_point(|(s, ..)| s.sort_layer() < Layer::Object);
    order_objects(&mut visible[first..]);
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
