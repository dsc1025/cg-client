use super::*;
use crate::{audio::Audio, network::{Connection, integer, number}, render::sprite::Sprite, ui::Ui};
use std::collections::HashMap;

const WALK_INTERVAL: f64 = 0.250;

struct Entity {
    name: String,
    actor: Option<Actor>,
    picture: Option<Picture>,
    walker: Walker,
}

pub struct Online {
    level: Level,
    group: i32,
    sequence: i32,
    player: i32,
    actor: Option<Actor>,
    entities: HashMap<i32, Entity>,
    sent: Option<Tile>,
    next_step_at: f64,
    pending: std::collections::VecDeque<Tile>,
    requested: Tile,
    name: String,
    message: String,
    ready: bool,
    deadline: f64,
}

fn actor(resources: &Resources, image: u32) -> Option<Actor> {
    if image == 0 { return None; }
    resources.animations.iter().find_map(|archive| {
        let animation = archive.load(archive.find(image)?).ok()?;
        Some(Actor { animation, pack: archive.pack, clip: 0, player: Playback::default() })
    })
}

fn numbers<const N: usize>(text: &str) -> Result<[i32; N], String> {
    let mut words = text.split_whitespace();
    let mut values = [0; N];
    for value in &mut values { *value = words.next().and_then(integer).ok_or("地图字段无效")?; }
    Ok(values)
}

fn packet(op: &str, fields: &[i32]) -> String {
    format!("{op} {}", fields.iter().copied().map(number).collect::<Vec<_>>().join(" "))
}

impl Online {
    pub fn new(text: &str, player: i32, image: u32, resources: &mut Resources, audio: &mut Audio,
               connection: &Connection) -> Result<Self, String> {
        let [group, floor, width, height, x, y, _, _, _, music, _, sequence] = numbers(text)?;
        let area = i64::from(width) * i64::from(height);
        if !(1..=4_000_000).contains(&area) || !(0..width).contains(&x) || !(0..height).contains(&y)
            || floor < 0 || !(0..6).contains(&group) { return Err("地图尺寸或坐标无效".into()); }
        let cached = resources.maps.iter().position(|m| group == 0 && m.id == floor as u32)
            .and_then(|i| resources.load_map(i).ok())
            .filter(|m| m.width == width && m.height == height);
        let map = cached.unwrap_or_else(|| Map {
            id: floor as u32, width, height, cells: vec![Default::default(); area as usize],
            pictures: HashMap::new(), margin: (32.0, 24.0),
        });
        let pos = Tile { x, y };
        let mut camera = Camera::default();
        camera.focus(pos.center());
        let level = Level {
            map, walker: Some(Walker::new(pos)), camera, follow: true, hover: pos,
            visible: Vec::new(), textures: Textures::default(),
        };
        let world = Self {
            level, group, sequence, player, actor: actor(resources, image),
            entities: HashMap::new(), sent: None, next_step_at: 0.0, pending: Default::default(), requested: pos, name: String::new(),
            message: "正在加载地块".into(), ready: false, deadline: get_time() + 20.0,
        };
        world.request(pos, connection)?;
        let track = u16::try_from(music).unwrap_or(0);
        audio.select_scene(if track > 0 { track } else { audio.config.world_bgm });
        Ok(world)
    }

    fn request(&self, pos: Tile, connection: &Connection) -> Result<(), String> {
        let map = &self.level.map;
        let left = (pos.x-22).max(0);
        let right = (pos.x+23).min(map.width);
        let top = (pos.y-22).max(0);
        let bottom = (pos.y+23).min(map.height);
        // Each reply must fit in the server's 16 KiB encrypted frame.
        for y in (top..bottom).step_by(22) {
            connection.send(packet("UUN", &[self.group, map.id as i32, left, y, right, (y+22).min(bottom)]))?;
        }
        Ok(())
    }

    fn region(&mut self, text: &str, resources: &mut Resources) -> Result<(), String> {
        let [group, floor, x, y, right, bottom] = numbers(text)?;
        let map = &mut self.level.map;
        if group != self.group || floor != map.id as i32 { return Ok(()); }
        if x < 0 || y < 0 || right <= x || bottom <= y || right > map.width || bottom > map.height
            || right-x > 45 || bottom-y > 45 { return Err("地图区域越界".into()); }
        let n = ((right-x) * (bottom-y)) as usize;
        let mut parts = text.splitn(7, ' ').nth(6).ok_or("缺少地图数据")?.split('|');
        let mut layers: [Vec<u16>; 3] = Default::default();
        for layer in &mut layers {
            let data = parts.next().ok_or("地图图层不完整")?;
            for v in data.split(',') {
                if layer.len() == n { return Err("地图图层过长".into()); }
                layer.push(if v.is_empty() { 0 } else {
                    integer(v).and_then(|i| u16::try_from(i).ok()).ok_or("无效地块")?
                });
            }
        }
        resources.apply_region(map, Tile { x, y }, (right-x) as usize, &layers).map_err(|e| e.to_string())?;
        if let Some(w) = &self.level.walker {
            if (x..right).contains(&w.tile.x) && (y..bottom).contains(&w.tile.y) {
                if !self.ready { self.message.clear(); }
                self.ready = true;
            }
        }
        Ok(())
    }

    pub fn packet(&mut self, op: &str, rest: &str, resources: &mut Resources, connection: &Connection) -> Result<(), String> {
        match op {
            "TeD" => self.name = rest.replace("\\z", "|").replace("\\c", ",").replace("\\y", "\\"),
            "aBS" => self.region(rest, resources)?,
            "QBt" => {
                let [x, y, direction] = numbers(rest)?;
                let tile = Tile { x, y };
                if self.level.map.index(tile).is_some() {
                    let mut walker = Walker::new(tile);
                    walker.direction = direction.rem_euclid(8) as u16;
                    self.level.walker = Some(walker);
                    self.sent = None;
                    self.pending.clear();
                    self.requested = tile;
                    self.request(tile, connection)?;
                }
            }
            "nsY" => for record in rest.split('\t') {
                let fields: Vec<_> = record.split('|').collect();
                let (object, sx, sy, direction, graphic, name) = match fields.as_slice() {
                    [object, x, y, graphic, _, name, count] => {
                        let label = match count.parse::<u32>() {
                            Ok(n) if n > 1 => format!("{name} ×{n}"),
                            _ => name.to_string(),
                        };
                        (*object, *x, *y, "0", *graphic, label)
                    }
                    [object, x, y, amount] => {
                        let Ok(gold) = amount.parse::<u32>() else { continue };
                        (*object, *x, *y, "0", "0", format!("金币 ×{gold}"))
                    }
                    [_, object, x, y, direction, graphic, _, _, name, ..] =>
                        (*object, *x, *y, *direction, *graphic, name.to_string()),
                    _ => continue,
                };
                let (Some(id), Ok(x), Ok(y), Ok(dir), Ok(image)) = (integer(object), sx.parse(),
                    sy.parse(), direction.parse::<u16>(), graphic.parse::<u32>()) else { continue };
                let tile = Tile { x, y };
                if self.level.map.index(tile).is_none() { continue; }
                if id == self.player {
                    if let Some(walker) = &mut self.level.walker {
                        if walker.destination().is_none() { walker.direction = dir % 8; }
                    }
                    if self.actor.as_ref().map(|a| a.animation.id) != Some(image) {
                        self.actor = actor(resources, image);
                    }
                    continue;
                }
                if self.entities.len() >= 512 && !self.entities.contains_key(&id) { continue; }
                let mut walker = Walker::new(tile);
                walker.direction = dir % 8;
                let animation = if fields.len() >= 9 { actor(resources, image) } else { None };
                let picture = if animation.is_none() && image != 0 {
                    resources.picture_by_serial(image).map_err(|e| e.to_string())?
                } else { None };
                if image != 0 && animation.is_none() && picture.is_none() {
                    log::warn!("Missing world graphic: object={id} image={image} fields={}", fields.len());
                }
                self.entities.insert(id, Entity { name, walker, actor: animation, picture });
            },
            "uSB" => for id in rest.split(',').filter_map(integer) { self.entities.remove(&id); },
            "NI" => for record in rest.split(',') {
                let fields: Vec<_> = record.split('|').collect();
                if fields.len() < 5 { continue; }
                let (Some(id), Ok(x), Ok(y), Ok(dir)) = (integer(fields[0]), fields[1].parse(),
                    fields[2].parse(), fields[4].parse::<u16>()) else { continue };
                let tile = Tile { x, y };
                if self.level.map.index(tile).is_none() { continue; }
                if id == self.player && fields[3] == "1" {
                    if let Some(i) = self.pending.iter().position(|t| *t == tile) {
                        self.pending.drain(..=i);
                    } else {
                        self.pending.clear();
                        self.sent = None;
                        let mut walker = Walker::new(tile);
                        walker.direction = dir % 8;
                        self.level.walker = Some(walker);
                    }
                    continue;
                }
                let Some(entity) = self.entities.get_mut(&id) else { continue };
                if fields[3] == "1" {
                    entity.walker.sync_step(tile);
                }
                entity.walker.direction = dir % 8;
            },
            _ => {}
        }
        Ok(())
    }

    pub fn update(&mut self, dt: f32, input: &FrameInput, resources: &mut Resources,
                  effects: &mut Effects, connection: &Connection) -> Result<(), String> {
        if !self.ready && get_time() > self.deadline { return Err("地图加载超时".into()); }
        if self.ready { self.level.control(input, dt, &mut self.message); }
        let walker = self.level.walker.as_mut().ok_or("缺少玩家坐标")?;
        if let Some(next) = walker.next_tile() {
            if self.sent != Some(next) && get_time() >= self.next_step_at {
                let delta = (next.x-walker.tile.x, next.y-walker.tile.y);
                let direction = cg_core::movement::DIRECTIONS
                    .iter().position(|d| *d == delta).ok_or("无效方向")?;
                let command = (b'a' + direction as u8) as char;
                connection.send(format!("zA {} {} {} {}", number(walker.tile.x), number(walker.tile.y),
                    command, number(self.sequence)))?;
                self.sent = Some(next);
                self.next_step_at = get_time() + WALK_INTERVAL;
                if self.pending.len() >= 32 { self.pending.pop_front(); }
                self.pending.push_back(next);
            }
        }
        let arrived = self.sent.is_some() && self.sent == walker.next_tile()
            && walker.update_online(dt, WALK_INTERVAL as f32);
        let tile = walker.tile;
        if self.sent == Some(tile) { self.sent = None; }
        if let Some(actor) = &mut self.actor { actor.update(walker, dt, effects); }
        if self.level.follow { self.level.camera.focus(walker.position()); }
        if (arrived || (walker.destination().is_none() && input.keys_pressed.contains(&KeyCode::Enter)))
            && self.level.map.cell(tile).is_some_and(|cell| cell.exit) {
            connection.send(packet("pg", &[10, 0, tile.x, tile.y, 8]))?;
        }
        if tile.x.abs_diff(self.requested.x).max(tile.y.abs_diff(self.requested.y)) >= 4 {
            self.request(tile, connection)?;
            self.requested = tile;
        }
        self.level.prepare(resources, self.actor.as_ref());
        for entity in self.entities.values_mut() {
            entity.walker.update(dt);
            if let Some(actor) = &mut entity.actor {
                actor.select(&entity.walker);
                let clip = &actor.animation.clips[actor.clip];
                actor.player.advance(clip, dt.min(0.1), true, |_| {});
                self.level.textures.prepare((actor.pack, clip.frames[actor.player.index].row as u64), resources);
            } else if let Some(pic) = entity.picture {
                self.level.textures.prepare(pic.key, resources);
            }
        }
        Ok(())
    }

    pub(super) fn add_sprites<'a>(&'a self, sprites: &mut Vec<Sprite<'a>>) {
        for entity in self.entities.values() {
            if let Some(actor) = &entity.actor {
                if let Some(sprite) = self.level.textures.actor(actor.pack, &actor.animation.clips[actor.clip],
                    actor.player.index, entity.walker.position()) { sprites.push(sprite); }
            } else if let Some(pic) = entity.picture {
                if let Some(image) = self.level.textures.get(pic.key) {
                    sprites.push(image.sprite(entity.walker.position(), Layer::Object));
                }
            }
        }
    }

    pub fn draw(&self, ui: &Ui, resources: &Resources) {
        clear_background(Color::from_rgba(20, 26, 36, 255));
        self.level.draw(self.actor.as_ref(), false, resources, Some(self));
        for entity in self.entities.values() {
            let p = self.level.camera.project(entity.walker.position(), viewport());
            if p.y > screen_height()-58.0 { continue; }
            ui.label(&entity.name, p.x - ui.width(&entity.name, 16)*0.5, p.y+18.0, 16, WHITE);
        }
        let width = ui.width(&self.name, 22) + 30.0;
        let panel = Color::from_rgba(10, 16, 24, 190);
        draw_rectangle((screen_width()-width)*0.5, 8.0, width, 32.0, panel);
        ui.center(&self.name, 32.0, 22, WHITE);
        draw_rectangle(0.0, screen_height()-38.0, screen_width(), 38.0, panel);
        ui.center(&self.message, screen_height()-56.0, 18, GOLD);
        ui.center("左键移动    右键停止    空格跟随    Enter 使用出口    F2 返回标题", screen_height()-12.0, 18, SKYBLUE);
    }
}
