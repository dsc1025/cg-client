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
            Layer::Scenery(..) => Layer::Object,
            layer => layer,
        }
    }
}

fn order_objects(objects: &mut [(Sprite<'_>, Vec2, Vec2)]) {
    let mut edges = Vec::new();
    for (i,(object,origin,size)) in objects.iter().enumerate() {
        if !matches!(object.layer, Layer::Scenery(..)) { continue; }
        for (j,(other,pos,extent)) in objects.iter().enumerate() {
            if other.layer != Layer::Object || pos.x >= origin.x + size.x || origin.x >= pos.x + extent.x
                || pos.y >= origin.y + size.y || origin.y >= pos.y + extent.y { continue; }
            let depth = object.depth_at(other.position.x);
            if depth <= other.position.y { edges.push((i,j)); }
            else { edges.push((j,i)); }
        }
    }
    if !edges.iter().any(|&(a,b)| a > b) { return; }
    let mut after = vec![Vec::new();objects.len()];
    let mut incoming = vec![0usize;objects.len()];
    for (a,b) in edges {
        after[a].push(b);
        incoming[b] += 1;
    }
    let mut ready = std::collections::BinaryHeap::new();
    for (i,&count) in incoming.iter().enumerate() {
        if count == 0 { ready.push(std::cmp::Reverse(i)); }
    }
    let mut order = Vec::with_capacity(objects.len());
    while let Some(std::cmp::Reverse(i)) = ready.pop() {
        order.push(i);
        for &j in &after[i] {
            incoming[j] -= 1;
            if incoming[j] == 0 { ready.push(std::cmp::Reverse(j)); }
        }
    }
    if order.len() != objects.len() { return; }
    let mut destination = vec![0;objects.len()];
    for (to,from) in order.into_iter().enumerate() { destination[from] = to; }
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
