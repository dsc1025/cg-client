use cg_core::camera::Camera;
use cg_core::coords::{ScreenPoint, Tile, WorldPoint, TILE_HEIGHT, TILE_WIDTH};
use cg_core::movement::Walker;
use cg_core::resources::{Resources, animation::{Animation, Playback}, map::{Map, Picture}};
use macroquad::prelude::*;

use super::assets::{Effects, Key, MapLoad, Textures};
use super::centered_text;
use crate::input::FrameInput;
use crate::render::sprite::{Layer, MapSprite, MapSprites, Sprite, draw_sprites};

mod online;
mod daylight;
pub(super) use daylight::Daylight;
mod map_cache;
mod minimap;
pub(in crate::scene) use minimap::MiniMap;
mod battle;
pub(super) use battle::Battle;
pub(super) use online::Online;

struct Actor {
    animation: std::sync::Arc<Animation>,
    pack: usize,
    clip: usize,
    player: Playback,
    name_height: Option<f32>,
}

pub(super) struct RolePreview {
    actor: Actor,
    textures: Textures,
}

pub(super) struct GearPreview {
    texture: Texture2D,
    flags: u16,
    anchor: Vec2,
}

impl GearPreview {
    fn load(actor: &Actor, textures: &mut Textures, resources: &mut Resources) -> Option<Self> {
        let clips = &actor.animation.clips;
        let clip = clips.iter().find(|c| c.action == 0 && c.direction == 5)
            .or_else(|| clips.iter().find(|c| c.action == 0))?;
        if clip.frames.is_empty() { return None; }
        textures.prepare_actor(actor.pack,clip,0,resources);
        let frame = textures.actor(actor.pack,clip,0,WorldPoint { x:0.0, y:0.0 })?;
        Some(Self { texture: frame.texture.clone(), flags: clip.flags, anchor: frame.anchor })
    }

    pub fn pet(resources: &mut Resources, image: u32) -> Option<Self> {
        let actor = online::actor(resources,image)?;
        Self::load(&actor,&mut Textures::default(),resources)
    }

    pub fn draw_in(&self, rect: Rect) {
        let size = self.texture.size();
        let fit = size*(rect.w/size.x).min(rect.h/size.y).min(1.6);
        self.draw_at(vec2(rect.x+(rect.w-fit.x)*0.5,rect.y+rect.h-fit.y),fit);
    }

    pub fn draw_player(&self, feet: Vec2, scale: f32) {
        let size = self.texture.size()*(1.6*scale);
        self.draw_at(feet-self.anchor*size,size);
    }

    fn draw_at(&self, pos: Vec2, size: Vec2) {
        draw_texture_ex(&self.texture,pos.x,pos.y,WHITE,
            DrawTextureParams { dest_size: Some(size), flip_x: self.flags & 1 != 0,
                flip_y: self.flags & 2 != 0, ..Default::default() });
    }
}

impl RolePreview {
    pub fn new(resources: &Resources, image: u32) -> Option<Self> {
        let mut actor = online::actor(resources,image)?;
        let clips = &actor.animation.clips;
        actor.clip = clips.iter().position(|c| c.action == 0 && c.direction == 4)
            .or_else(|| clips.iter().position(|c| c.action == 0))?;
        if clips[actor.clip].frames.is_empty() { return None; }
        Some(Self { actor, textures: Textures::default() })
    }

    pub fn update(&mut self, resources: &mut Resources, dt: f32) {
        let a = &mut self.actor;
        let clip = &a.animation.clips[a.clip];
        a.player.advance(clip,dt.min(0.1),true,|_| {});
        self.textures.begin();
        self.textures.prepare_actor(a.pack,clip,a.player.index,resources);
    }

    pub fn draw(&self, x: f32, y: f32) -> bool {
        let a = &self.actor;
        let clip = &a.animation.clips[a.clip];
        let Some(sprite) = self.textures.actor(a.pack,clip,a.player.index,WorldPoint { x:0.0, y:0.0 })
            else { return false };
        draw_sprites(&Camera::default(),ScreenPoint { x, y },[sprite]);
        true
    }
}

impl Actor {
    fn load(resources: &Resources) -> Option<Self> {
        let archive = resources.animations.first()?;
        let animation = archive.load_shared(archive.find(100000)?).map_err(|err| log::warn!("Actor: {err}")).ok()?;
        Some(Self { animation, pack: archive.pack, clip: 0, player: Playback::default(), name_height: None })
    }

    fn motion_clip(&self, direction: u16, walking: bool) -> usize {
        let action = if walking { 1 } else { 0 };
        let clips = &self.animation.clips;
        clips.iter().position(|c| c.action == action && c.direction == direction)
            .or_else(|| clips.iter().position(|c| c.action == action)).unwrap_or(0)
    }

    fn select(&mut self, walker: &Walker) {
        let clip = self.motion_clip(walker.direction,walker.destination().is_some());
        if self.clip != clip {
            self.clip = clip;
            self.player = Playback::default();
        }
    }

    fn update(&mut self, walker: &Walker, dt: f32, effects: &mut Effects) {
        self.select(walker);
        self.player.advance(&self.animation.clips[self.clip], dt.min(0.1), true, |frame| {
            effects.trigger(frame.sound());
        });
    }
}

struct Level {
    map: Map,
    walker: Option<Walker>,
    camera: Camera,
    follow: bool,
    hover: Tile,
    visible: Vec<(Tile, Picture, Layer)>,
    prepared_view: Option<[f32; 5]>,
    map_keys: Vec<Key>,
    sprites: std::cell::RefCell<MapSprites>,
    textures: Textures,
    loading: Option<MapLoad>,
    streaming: Option<(MapLoad, Vec<Key>)>,
}

fn viewport() -> ScreenPoint {
    ScreenPoint { x: screen_width() * 0.5, y: screen_height() * 0.5 }
}

impl Level {
    fn actor_point(&self, position: WorldPoint) -> ScreenPoint {
        let point = self.camera.project(position, viewport());
        let scale = macroquad::miniquad::window::dpi_scale();
        ScreenPoint { x: (point.x*scale).round()/scale, y: (point.y*scale).round()/scale }
    }

    fn align_actor(&self, sprite: &mut Sprite<'_>, view: ScreenPoint) {
        let point = self.camera.project(sprite.position, view);
        let anchor = self.actor_point(sprite.position);
        sprite.anchor += vec2(point.x-anchor.x, point.y-anchor.y) / (sprite.size*self.camera.zoom());
    }

    fn aligned_view(&self) -> ScreenPoint {
        let view = viewport();
        let origin = self.camera.project(WorldPoint { x: 0.0, y: 0.0 }, view);
        ScreenPoint {
            x: view.x + (origin.x.round() - origin.x),
            y: view.y + (origin.y.round() - origin.y),
        }
    }

    fn new(map: Map, destination: Option<Tile>) -> Self {
        let center = Tile { x: map.width / 2, y: map.height / 2 };
        let spawn = map.spawn(destination.unwrap_or(center));
        let mut camera = Camera::default();
        camera.focus(spawn.unwrap_or(center).center());
        Self {
            map, walker: spawn.map(Walker::new), camera,
            follow: true, hover: center, visible: Vec::new(), textures: Textures::default(), loading: None,
            streaming: None, prepared_view: None, map_keys: Vec::new(), sprites: Default::default(),
        }
    }

    fn prepare(&mut self, resources: &mut Resources, actor: Option<&Actor>) {
        self.textures.begin();
        let view = viewport();
        let center = self.camera.unproject(view, self.aligned_view());
        let zoom = self.camera.zoom();
        let signature = [center.x, center.y, view.x, view.y, zoom];
        if self.prepared_view != Some(signature) || !self.map_keys.iter().all(|&key| self.textures.icon_cached(key)) {
            let cacheable = self.loading.is_none() && self.streaming.is_none();
            self.prepare_map(resources, center, vec2(view.x, view.y) / zoom);
            self.prepared_view = (cacheable && self.streaming.is_none()).then_some(signature);
        }
        if let Some(actor) = actor {
            let clip = &actor.animation.clips[actor.clip];
            self.textures.prepare_actor(actor.pack, clip, actor.player.index, resources);
        }
    }

    fn prepare_map(&mut self, resources: &mut Resources, center: WorldPoint, half: Vec2) {
        self.sprites.get_mut().invalidate();
        self.visible.clear();
        self.map_keys.clear();
        let mut missing = Vec::new();
        let span_x = half.x + self.map.margin.0;
        let span_y = half.y + self.map.margin.1;
        let radius = (span_x / TILE_WIDTH + span_y / TILE_HEIGHT).ceil() as i32 + 1;
        let mid = center.tile();
        for y in mid.y.saturating_sub(radius).max(0)..=mid.y.saturating_add(radius).min(self.map.height - 1) {
            for x in mid.x.saturating_sub(radius).max(0)..=mid.x.saturating_add(radius).min(self.map.width - 1) {
                let tile = Tile { x, y };
                let pos = tile.center();
                if (pos.x - center.x).abs() > span_x || (pos.y - center.y).abs() > span_y {
                    continue;
                }
                let cell = &self.map.cells[(y * self.map.width + x) as usize];
                for (id, object) in [(cell.ground, false), (cell.object, true)] {
                    if id == 0 { continue; }
                    let Some(&pic) = self.map.pictures.get(&(id, object)) else { continue };
                    let left = pos.x + pic.offset.0 as f32 - center.x;
                    let top = pos.y + pic.offset.1 as f32 - center.y;
                    let outside = (left - half.x).max(-half.x - left - pic.size.0 as f32)
                        .max(top - half.y).max(-half.y - top - pic.size.1 as f32);
                    if outside > 64.0 { continue; }
                    // Cropped tiles can reference a much larger source image.
                    let stream = self.loading.is_none() && (pic.crop.is_some() || MapLoad::large(pic.size));
                    if stream || outside <= 0.0 { self.map_keys.push(pic.key); }
                    if stream && !self.textures.icon_cached(pic.key) && self.streaming.is_none() {
                        missing.push(pic.key);
                    }
                    if outside > 0.0 { continue; }
                    let layer = if !object || pic.ground { Layer::Ground }
                        else { Layer::Scenery(pic.footprint.0,pic.footprint.1) };
                    if object && matches!(self.map.id, 1000 | 30149) && online::STONE_PLAQUES.iter().any(|p| p.0 == id) {
                        self.textures.prepare_entity(pic.key, 0, resources);
                    } else if self.loading.is_none() && !stream { self.textures.prepare(pic.key, resources); }
                    self.visible.push((tile, pic, layer));
                }
            }
        }
        if !missing.is_empty() {
            self.streaming = Some((MapLoad::default(), missing));
        }
        if let Some((load, keys)) = &mut self.streaming {
            if !load.pending(self.map.id, resources, &mut self.textures, keys.iter().copied()) {
                for &key in keys.iter() {
                    if !self.textures.icon_cached(key) { self.textures.prepare(key, resources); }
                }
                self.streaming = None;
            }
        }
        if let Some(load) = &mut self.loading {
            let keys = self.visible.iter().map(|(_, pic, _)| pic.key);
            if !load.pending(self.map.id, resources, &mut self.textures, keys) {
                self.loading = None;
                for (_, pic, _) in &self.visible { self.textures.prepare(pic.key, resources); }
            }
        }
        self.map_keys.dedup();
        self.visible.sort_by_key(|(tile, _, layer)| {
            (*layer != Layer::Ground, tile.y - tile.x, tile.x + tile.y)
        });
    }

    fn control(&mut self, input: &FrameInput, dt: f32, message: &mut String, ground_input: bool) {
        let mouse = ScreenPoint { x: input.position.0, y: input.position.1 };
        let held = |key| if input.keys_down.contains(&key) { 1.0 } else { 0.0 };
        let direction = vec2(held(KeyCode::D) - held(KeyCode::A), held(KeyCode::S) - held(KeyCode::W));
        if direction != Vec2::ZERO || input.middle.down {
            self.follow = false;
            let pan = direction.normalize_or_zero() * 480.0 * dt.min(0.1);
            self.camera.pan_pixels(pan.x, pan.y);
            if input.middle.down && !input.middle.pressed {
                self.camera.pan_pixels(-input.movement.0, -input.movement.1);
            }
        }
        if input.keys_pressed.contains(&KeyCode::Home) {
            self.camera = Camera::default();
            self.follow = true;
        }
        if input.keys_pressed.contains(&KeyCode::Space) { self.follow = true; }
        self.hover = self.camera.unproject(mouse, self.aligned_view()).tile();
        if !ground_input { return; }
        if let Some(walker) = &mut self.walker {
            if input.right.pressed {
                walker.stop();
                message.clear();
            } else if input.left.pressed {
                if walker.go(&self.map, self.hover) {
                    message.clear();
                } else {
                    *message = "Blocked or unreachable".into();
                }
            }
        }
    }

    fn draw(&self, actor: Option<&Actor>, collision: bool, resources: &Resources, online: Option<&Online>) {
        let view = self.aligned_view();
        let plaque = online.and_then(Online::hovered_plaque);
        let tiles = self.visible.iter().enumerate().filter_map(|(i, &(tile, ref pic, layer))| {
            let image = self.textures.get(pic.key)?;
            let mut sprite = image.sprite(tile.center(), layer);
            if let Some([x, y, w, h]) = pic.crop {
                sprite.source = Rect::new(sprite.source.x+x as f32, sprite.source.y+y as f32, w as f32, h as f32);
                sprite.size = vec2(w as f32, h as f32);
                sprite.anchor = -vec2(pic.offset.0 as f32, pic.offset.1 as f32) / sprite.size;
            }
            Some((i, sprite))
        });
        let position = self.walker.as_ref().map(|w| w.position());
        let tint = |sprite: &MapSprite| {
            if sprite.layer == Layer::Ground && !collision { return WHITE; }
            let (tile, pic, layer) = &self.visible[sprite.index];
            let mut color = WHITE;
            if *layer != Layer::Ground {
                if let Some(pos) = position {
                    let left = sprite.position.x + pic.offset.0 as f32;
                    let top = sprite.position.y + pic.offset.1 as f32;
                    if layer.depth_at(sprite.position, pos.x) > pos.y && (left..left + sprite.size.x).contains(&pos.x)
                        && (top..top + sprite.size.y).contains(&(pos.y - 24.0))
                    {
                        color.a = 0.45;
                    }
                }
                if plaque == Some(*tile) { color = Color::new(1.0, 1.0, 0.72, color.a); }
            } else if let Some(cell) = self.map.cell(*tile) {
                color = if cell.exit { GOLD } else if cell.walkable { GREEN } else { RED };
            }
            color
        };
        let mut player = None;
        let mut marker = None;
        if let Some(walker) = &self.walker {
            let pos = walker.position();
            if let Some(mut sprite) = actor.and_then(|a| self.textures.actor(
                a.pack, &a.animation.clips[a.clip], a.player.index, pos,
            )) {
                if online.is_some() { self.align_actor(&mut sprite, view); }
                player = Some(sprite);
            } else {
                marker = Some(self.camera.project(pos, view));
            }
        }
        self.sprites.borrow_mut().draw(&self.camera, view, tiles,
            player.into_iter().chain(online.into_iter().flat_map(Online::sprites)), tint);
        if let Some(p) = marker { draw_circle(p.x, p.y, 8.0, ORANGE); }
        if let Some(goal) = self.walker.as_ref().and_then(Walker::destination) {
            self.outline(goal, GOLD);
        }
        if online.is_some() { return; }
        draw_rectangle(
            0.0, screen_height() - 148.0, screen_width(), 148.0,
            Color::from_rgba(10, 16, 24, 205),
        );
        if let Some(cell) = self.map.cell(self.hover) {
            self.outline(self.hover, if cell.walkable { SKYBLUE } else { RED });
            let state = if cell.exit { "Exit" } else if cell.walkable { "Open" } else { "Blocked" };
            let label = format!("({}, {})   Ground {}   Object {}   {state}",
                self.hover.x, self.hover.y, cell.ground, cell.object);
            centered_text(&label, screen_height() - 72.0, 20, WHITE);
        }
        let player = self.walker.as_ref().map(|w| format!("Player ({}, {})", w.tile.x, w.tile.y))
            .unwrap_or_else(|| "No walkable tiles".into());
        let heading = format!("Map {}   {} x {}   {player}   {}   {}",
            self.map.id, self.map.width, self.map.height,
            if self.follow { "Follow" } else { "Free" }, resources.palette_name());
        centered_text(&heading, screen_height() - 98.0, 22, WHITE);
    }

    fn outline(&self, tile: Tile, color: Color) {
        self.outline_at(tile.center(), color);
    }

    fn outline_at(&self, position: WorldPoint, color: Color) {
        let p = self.camera.project(position, self.aligned_view());
        let w = TILE_WIDTH * self.camera.zoom() * 0.5;
        let h = TILE_HEIGHT * self.camera.zoom() * 0.5;
        for dx in [-w, w] {
            for dy in [-h, h] {
                draw_line(p.x + dx, p.y, p.x, p.y + dy, 2.0, color);
            }
        }
    }
}

pub struct Viewer {
    index: usize,
    level: Option<Level>,
    actor: Option<Actor>,
    collision: bool,
    message: String,
}

impl Viewer {
    pub(super) fn map_bytes(&self) -> usize {
        self.level.as_ref().map_or(0, |level| level.map.storage_bytes())
    }

    pub(super) fn index(&self) -> usize { self.index }

    pub fn new(resources: &mut Resources) -> Self {
        let mut viewer = Self {
            index: 0, level: None, actor: Actor::load(resources),
            collision: false, message: String::new(),
        };
        let index = resources.maps.iter().position(|map| map.id == 1512).unwrap_or(0);
        viewer.load(resources, index, None);
        viewer
    }

    fn load(&mut self, resources: &mut Resources, index: usize, target: Option<Tile>) {
        match resources.load_map(index) {
            Ok(map) => {
                if target.is_some_and(|t| !map.walkable(t)) {
                    self.message = "Destination unavailable in local map".into();
                    return;
                }
                let mut level = Level::new(map, target);
                if let (Some(actor), Some(walker)) = (&mut self.actor, &level.walker) {
                    actor.player = Playback::default();
                    actor.select(walker);
                }
                level.prepare(resources, self.actor.as_ref());
                self.message.clear();
                self.index = index;
                log::info!("Opened map {}", level.map.id);
                self.level = Some(level);
            }
            Err(error) => {
                self.message = format!("Map load failed: {error}");
                log::warn!("{}", self.message);
            }
        }
    }

    pub fn update(&mut self, dt: f32, input: &FrameInput, res: &mut Resources, effects: &mut Effects) {
        let pressed = &input.keys_pressed;
        let n = res.maps.len();
        if n == 0 { return; }
        if pressed.contains(&KeyCode::PageUp) || pressed.contains(&KeyCode::PageDown) {
            let step = if pressed.contains(&KeyCode::PageUp) { n - 1 } else { 1 };
            let index = (self.index + step) % n;
            self.index = index;
            self.load(res, index, None);
            return;
        }
        let Some(level) = &mut self.level else { return };
        if pressed.contains(&KeyCode::C) { self.collision = !self.collision; }
        if pressed.contains(&KeyCode::P) {
            res.cycle_palette(1);
            level.textures = Textures::default();
        }
        if input.wheel.1 != 0.0 {
            let anchor = if level.follow { viewport() } else {
                ScreenPoint { x: input.position.0, y: input.position.1 }
            };
            let factor = if input.wheel.1 > 0.0 { 1.25 } else { 0.8 };
            level.camera.zoom_at(anchor, viewport(), factor);
        }
        level.control(input, dt, &mut self.message, true);
        if let Some(walker) = &mut level.walker {
            let arrived = walker.update(dt);
            if let Some(actor) = &mut self.actor { actor.update(walker, dt, effects); }
            if level.follow { level.camera.focus(walker.position()); }
            let use_exit = walker.destination().is_none() && pressed.contains(&KeyCode::Enter);
            if (arrived || use_exit) && level.map.cell(walker.tile).is_some_and(|c| c.exit) {
                if let Some(&(id, pos)) = res.warps.get(&(level.map.id, walker.tile)) {
                    if let Some(index) = res.maps.iter().position(|m| m.id == id) {
                        self.load(res, index, Some(pos));
                        return;
                    }
                    self.message = format!("Map {id} is not cached locally");
                } else {
                    self.message = "No offline destination for this exit".into();
                }
            }
        }
        let mouse = ScreenPoint { x: input.position.0, y: input.position.1 };
        level.hover = level.camera.unproject(mouse, level.aligned_view()).tile();
        level.prepare(res, self.actor.as_ref());
    }

    pub fn draw(&self, resources: &Resources) {
        clear_background(Color::from_rgba(20, 26, 36, 255));
        if let Some(level) = &self.level {
            level.draw(self.actor.as_ref(), self.collision, resources, None);
        }
        let bottom = screen_height();
        let on_exit = self.level.as_ref().is_some_and(|level| {
            level.walker.as_ref().is_some_and(|walker| {
                walker.destination().is_none() && level.map.cell(walker.tile).is_some_and(|c| c.exit)
            })
        });
        let message = if on_exit && self.message.is_empty() { "Enter: use exit" } else { &self.message };
        centered_text(message, bottom - 124.0, 20, ORANGE);
        centered_text("Left: walk   Right: stop   WASD/Middle: pan   Wheel: zoom   Space: follow   Home: reset", bottom - 44.0, 18, WHITE);
        centered_text("PgUp/Dn: map   P: palette   C: collision   F9: title", bottom - 18.0, 18, SKYBLUE);
    }
}
