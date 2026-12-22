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

impl Layer {
    pub(crate) fn depth_at(self, position: WorldPoint, x: f32) -> f32 {
        let Layer::Scenery(east, south) = self else { return position.y };
        let across = (x - position.x) / (TILE_WIDTH * 0.5);
        let span = if across >= 0.0 { east } else { south };
        position.y - across.abs().min(f32::from(span.saturating_sub(1))) * (TILE_HEIGHT * 0.5)
    }
}

impl Sprite<'_> {
    fn sort_layer(&self) -> Layer {
        match self.layer {
            Layer::Scenery(..) => Layer::Scenery(1, 1),
            layer => layer,
        }
    }
}

fn draw_ordered<T>(slots: &mut Vec<usize>, actors: &[T], scenery: &[T],
    depth: impl Fn(&T) -> (WorldPoint, Layer), draw_actor: impl Fn(&T), draw_tile: impl Fn(&T),
) {
    if scenery.is_empty() { return actors.iter().for_each(draw_actor); }
    slots.resize(actors.len(), 0);
    let mut end = scenery.len();
    for (actor, slot) in actors.iter().zip(slots.iter_mut()).rev() {
        let (pos, _) = depth(actor);
        while end > 0 {
            let (point, layer) = depth(&scenery[end-1]);
            if pos.y >= layer.depth_at(point, pos.x) { break; }
            end -= 1;
        }
        *slot = end;
    }
    let mut first = 0;
    for (actor, &end) in actors.iter().zip(slots.iter()) {
        for tile in &scenery[first..end] { draw_tile(tile); }
        draw_actor(actor);
        first = end;
    }
    for tile in &scenery[first..] { draw_tile(tile); }
}

fn project<'a>(camera: &Camera, viewport: ScreenPoint, sprite: Sprite<'a>) -> Option<(Sprite<'a>, Vec2, Vec2)> {
    let point = camera.project(sprite.position, viewport);
    let size = sprite.size * camera.zoom();
    let top_left = vec2(point.x, point.y) - size * sprite.anchor;
    if top_left.x + size.x <= 0.0 || top_left.y + size.y <= 0.0
        || top_left.x >= viewport.x * 2.0 || top_left.y >= viewport.y * 2.0
    {
        return None;
    }
    Some((sprite, top_left, size))
}

pub(crate) struct MapSprite {
    pub index: usize,
    pub position: WorldPoint,
    pub size: Vec2,
    pub layer: Layer,
    texture: Texture2D,
    pos: Vec2,
    params: DrawTextureParams,
    tint: Color,
}

impl MapSprite {
    fn new(camera: &Camera, view: ScreenPoint, index: usize, sprite: Sprite<'_>) -> Option<Self> {
        let (s, pos, size) = project(camera, view, sprite)?;
        Some(Self {
            index, position: s.position, size: s.size, layer: s.layer,
            texture: s.texture.clone(), pos, tint: s.tint,
            params: DrawTextureParams {
                dest_size: Some(size), source: Some(s.source), flip_x: s.flip.0, flip_y: s.flip.1,
                ..Default::default()
            },
        })
    }

    fn draw(&self, tint: Color) {
        draw_texture_ex(&self.texture, self.pos.x, self.pos.y, tint, self.params.clone());
    }
}

#[derive(Default)]
pub(crate) struct MapSprites {
    view: Option<[f32; 5]>,
    tiles: Vec<MapSprite>,
    ground: usize,
    actors: Vec<MapSprite>,
    slots: Vec<usize>,
}

impl MapSprites {
    pub fn invalidate(&mut self) {
        self.view = None;
        self.tiles.clear();
    }

    pub fn draw<'a>(&mut self, camera: &Camera, view: ScreenPoint,
        tiles: impl Iterator<Item = (usize, Sprite<'a>)>, actors: impl Iterator<Item = Sprite<'a>>,
        tint: impl Fn(&MapSprite) -> Color,
    ) {
        let center = camera.unproject(view, view);
        let key = [center.x, center.y, view.x, view.y, camera.zoom()];
        if self.view != Some(key) {
            self.tiles.clear();
            self.tiles.extend(tiles.filter_map(|(i, s)| MapSprite::new(camera, view, i, s)));
            self.ground = self.tiles.partition_point(|s| s.layer == Layer::Ground);
            self.view = Some(key);
        }
        let (ground, scenery) = self.tiles.split_at(self.ground);
        for tile in ground { tile.draw(tint(tile)); }
        let actors_buf = &mut self.actors;
        actors_buf.extend(actors.enumerate().filter_map(|(i, s)| MapSprite::new(camera, view, i, s)));
        actors_buf.sort_unstable_by(|a,b| a.position.y.total_cmp(&b.position.y).then(a.index.cmp(&b.index)));
        draw_ordered(&mut self.slots, actors_buf, scenery, |s| (s.position, s.layer),
            |actor| actor.draw(actor.tint), |tile| tile.draw(tint(tile)));
        actors_buf.clear();
    }
}

pub fn draw_sprites<'a>(
    camera: &Camera,
    viewport: ScreenPoint,
    sprites: impl IntoIterator<Item = Sprite<'a>>,
) {
    let mut visible: Vec<_> = sprites.into_iter().filter_map(|s| project(camera, viewport, s)).collect();
    visible.sort_by(|(a, ..), (b, ..)| {
        a.sort_layer().cmp(&b.sort_layer()).then_with(|| a.position.y.total_cmp(&b.position.y))
            .then_with(|| if matches!(a.layer, Layer::Scenery(..)) {
                a.position.x.total_cmp(&b.position.x)
            } else { std::cmp::Ordering::Equal })
    });
    let first = visible.partition_point(|(s, ..)| s.sort_layer() < Layer::Object);
    let split = visible.partition_point(|(s, ..)| s.sort_layer() <= Layer::Object);
    let (actors, scenery) = visible[first..].split_at(split-first);
    visible[..first].iter().for_each(draw_visible);
    draw_ordered(&mut Vec::new(), actors, scenery, |(s, ..)| (s.position, s.layer), draw_visible, draw_visible);
}

fn draw_visible((sprite, pos, size): &(Sprite<'_>, Vec2, Vec2)) {
    draw_texture_ex(
        sprite.texture,
        pos.x,
        pos.y,
        sprite.tint,
        DrawTextureParams {
            dest_size: Some(*size),
            source: Some(sprite.source),
            flip_x: sprite.flip.0,
            flip_y: sprite.flip.1,
            ..Default::default()
        },
    );
}
