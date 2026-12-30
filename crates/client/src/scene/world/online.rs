use super::*;
use super::super::messages::Messages;
use crate::{audio::Audio, network::{Connection, integer, number}, render::sprite::Sprite, ui::Ui};
use std::collections::BTreeMap;

const WALK_INTERVAL: f64 = 0.250;
const TURN_PICKUP_INTERVAL: f64 = 0.500;
const REMOTE_WALK_BUFFER: f32 = 0.075;
pub(super) const STONE_PLAQUES: [(u16, i32, i32); 2] = [(17235, -1, 0), (17236, 0, 1)];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind { Player, Npc, Pet, Item, Gold }

struct Entity {
    kind: Kind,
    image: u32,
    name: String,
    titles: (String,String),
    level: u16,
    actor: Option<Actor>,
    picture: Option<Picture>,
    walker: Walker,
    facing: u16,
    speed: u16,
    start_delay: f32,
    walk_hold: f32,
    follower: Option<Box<RemotePet>>,
}

fn player_titles(fields: &[&str]) -> (String,String) {
    let decode = |s: &str| s.replace("\\c",",").replace("\\n"," ").replace("\\y","\\");
    let own = fields.get(9).copied().unwrap_or("").split("\\z").next().unwrap_or("");
    (decode(fields.get(13).copied().unwrap_or("")).replace("\\z","|"),decode(own))
}

fn draw_titles(ui: &Ui, (special,own): (&str,&str), x: f32, y: f32) {
    if y < 21.0 { return; }
    let draw = |label: &str| ui.name_label(label,x,y-21.0,GOLD,false);
    if special.is_empty() { draw(own); }
    else if own.is_empty() || own == special { draw(special); }
    else { ui.formatted(format_args!("{special} · {own}"), draw); }
}

impl Entity {
    fn is_city_stone(&self, map: &Map) -> bool {
        self.kind == Kind::Npc && matches!((map.id, self.image),
            (1000, 103010 | 103013) | (30149, 103013))
    }

    fn is_stone_part(&self, map: &Map) -> bool {
        if self.kind != Kind::Npc || !matches!(map.id, 1000 | 30149) { return false; }
        let Some(cell) = map.cell(self.walker.tile) else { return false };
        match self.image {
            17235..=17241 => cell.object as u32 == self.image,
            0 => map.id == 30149 && cell.object == 17236,
            _ => false,
        }
    }

    fn plaque(&self, map: &Map) -> Option<(Tile, Tile, u16)> {
        if !self.is_city_stone(map) || self.walker.destination().is_some() { return None; }
        let stone = self.walker.tile;
        STONE_PLAQUES.iter().find_map(|&(object, dx, dy)| {
            let tile = Tile { x: stone.x + dx, y: stone.y + dy };
            let stand = Tile { x: tile.x + dx, y: tile.y + dy };
            (map.cell(tile)?.object == object).then_some((tile, stand, object))
        })
    }

    fn pickup_tile(&self) -> Option<Tile> {
        matches!(self.kind, Kind::Item | Kind::Gold | Kind::Pet)
            .then(|| self.walker.destination().unwrap_or(self.walker.tile))
    }

    fn sprite<'a>(&self, textures: &'a Textures) -> Option<(&'a super::super::assets::ImageEntry, Sprite<'a>)> {
        let pos = self.walker.position();
        if let Some(actor) = &self.actor {
            let clip = &actor.animation.clips[actor.clip];
            let frame = actor.player.index;
            let image = textures.actor_image(actor.pack, clip, frame)?;
            Some((image, textures.actor(actor.pack, clip, frame, pos)?))
        } else {
            let image = textures.get(self.picture?.key)?;
            Some((image, image.sprite(pos, Layer::Object)))
        }
    }

    fn category(&self) -> &'static str {
        match self.kind {
            Kind::Player => "玩家", Kind::Npc => "NPC", Kind::Pet => "宠物",
            Kind::Item => "物品", Kind::Gold => "金币",
        }
    }

    fn label(&self) -> &str {
        if self.name.is_empty() { self.category() } else { &self.name }
    }
}

struct Follower {
    image: u32,
    actor: Option<Actor>,
    origin: Vec2,
    target: Vec2,
    progress: f32,
    direction: u16,
    frame_ticks: f64,
    ticks_per_frame: usize,
}

struct RemotePet {
    pet: Follower,
    name: String,
}

impl Follower {
    fn new(image: u32, tile: Tile, direction: u16, resources: &Resources) -> Self {
        let pos = vec2(tile.x as f32,tile.y as f32);
        Self {
            image, actor: actor(resources,image), origin: pos, target: pos, progress: 1.0, direction,
            frame_ticks: 0.0, ticks_per_frame: 0,
        }
    }

    fn placement<'a>(fields: &[&'a str], owner: Tile) -> Option<(u32,Tile,u16,&'a str)> {
        let flags = fields.get(16)?.parse::<i32>().ok()?;
        if flags & 4 == 0 { return None; }
        let mut extra = fields.get(17..)?;
        if flags & 0x10 != 0 {
            extra = extra.get(extra.iter().position(|&s| s == "EF")?+1..)?;
        } else if flags & 1 != 0 || extra.first() == Some(&"EF") {
            extra = extra.get(1..)?;
        }
        let image = extra.first()?.parse().ok()?;
        let packed = extra.get(1)?.parse::<u16>().ok()?;
        let direction = (packed/10).checked_sub(1)?;
        if direction >= 8 { return None; }
        let mut tile = owner;
        if let Some(offset) = (packed%10).checked_sub(1) {
            let &(dx,dy) = cg_core::movement::DIRECTIONS.get(usize::from(offset))?;
            tile.x += dx;
            tile.y += dy;
        }
        Some((image,tile,direction,*extra.get(4)?))
    }

    fn position(&self) -> WorldPoint {
        let pos = self.origin.lerp(self.target,self.progress);
        WorldPoint {
            x: (pos.x+pos.y)*(TILE_WIDTH*0.5),
            y: (pos.y-pos.x)*(TILE_HEIGHT*0.5),
        }
    }

    fn start_step(&mut self, from: Tile) {
        self.origin = self.origin.lerp(self.target,self.progress);
        self.target = vec2(from.x as f32,from.y as f32);
        let delta = self.target-self.origin;
        self.progress = if delta == Vec2::ZERO { 1.0 } else { 0.0 };
        if delta != Vec2::ZERO {
            let angle = delta.x.atan2(-delta.y);
            self.direction = ((angle/std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as u16;
        }
    }

    fn advance(&mut self, dt: f32, step: f32, continuing: bool, textures: &mut Textures, resources: &mut Resources) {
        let walking = self.progress < 1.0;
        if walking {
            let distance = self.origin.distance(self.target);
            let left = (1.0-self.progress)*distance;
            self.progress = if step >= left { 1.0 } else { self.progress+step/distance };
        }
        let position = self.position();
        let Some(pet) = &mut self.actor else { return };
        let keep_stride = continuing && pet.animation.clips[pet.clip].action == 1;
        let next = pet.motion_clip(self.direction,walking || keep_stride);
        let clip = &pet.animation.clips[next];
        // Sprite durations use 16 ms units, but the game loop advances at 60 Hz.
        if next != pet.clip || self.ticks_per_frame == 0 {
            pet.clip = next;
            pet.player = Playback::default();
            let count = clip.frames.len();
            let duration_ms = (clip.frame_time * count as f32 * 1000.0).round() as usize;
            self.ticks_per_frame = (duration_ms / (16*count)).max(1);
            self.frame_ticks = 0.5;
        } else {
            self.frame_ticks += f64::from(dt)*60.0;
            let period = self.ticks_per_frame as f64;
            if self.frame_ticks >= period {
                pet.player.index = (pet.player.index+1)%clip.frames.len();
                self.frame_ticks %= period;
            }
        }
        textures.prepare_actor(pet.pack,clip,pet.player.index,resources);
        if pet.name_height.is_none() {
            if let Some(sprite) = textures.actor(pet.pack,clip,pet.player.index,position) {
                let height = sprite.anchor.y * sprite.size.y;
                if height > 0.0 { pet.name_height = Some(height); }
            }
        }
    }
}

pub struct Online {
    pub(in crate::scene) bgm: u16,
    level: Level,
    cache: Option<map_cache::MapCache>,
    pub(in crate::scene) minimap: MiniMap,
    group: i32,
    sequence: i32,
    player: i32,
    actor: Option<Actor>,
    follower: Option<Follower>,
    pet_placement: Option<(u32,Tile,u16)>,
    entities: BTreeMap<i32, Entity>,
    hits: Vec<(i32, f32)>,
    labels: std::cell::RefCell<Vec<(bool, bool, f32, f32, i32)>>,
    hovered: Option<i32>,
    selected: Option<i32>,
    pending_npc: Option<i32>,
    #[cfg(all(windows, feature = "automation"))]
    automated_goal: Option<Tile>,
    sent: Option<Tile>,
    next_step_at: f64,
    next_turn_pickup_at: f64,
    pending: std::collections::VecDeque<Tile>,
    requested: Tile,
    event_sequence: i32,
    warp: Option<(i32, f64)>,
    name: String,
    message: String,
    ready: bool,
    deadline: f64,
}

pub(super) fn actor(resources: &Resources, image: u32) -> Option<Actor> {
    if image == 0 { return None; }
    let _timer = crate::timing::UpdateTimer::new("animation_load");
    resources.animations.iter().find_map(|archive| {
        let animation = archive.load_shared(archive.find(image)?).ok()?;
        Some(Actor { animation, pack: archive.pack, clip: 0, player: Playback::default(), name_height: None })
    })
}

fn cache_name_height(actor: &mut Actor, textures: &Textures, walker: &Walker) {
    if actor.name_height.is_some() { return; }
    let clip = &actor.animation.clips[actor.clip];
    if let Some(sprite) = textures.actor(actor.pack, clip, actor.player.index, walker.position()) {
        let height = sprite.anchor.y * sprite.size.y;
        if height > 0.0 { actor.name_height = Some(height); }
    }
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
    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn walk(&mut self, group:i32, floor:u32, x:i32, y:i32) -> Result<cg_pipe::Value,&'static str> {
        if group != self.group || floor != self.level.map.id { return Err("map changed"); }
        if self.stationary_tile().is_none() || self.pending_npc.is_some() { return Err("not stationary"); }
        let goal = Tile { x, y };
        if self.level.map.index(goal).is_none() { return Err("outside map"); }
        let walker = self.level.walker.as_mut().ok_or("missing player")?;
        if !walker.go(&self.level.map,goal) { return Err("unreachable"); }
        self.automated_goal = Some(goal);
        self.selected = None;
        self.message.clear();
        self.level.follow = true;
        Ok(cg_pipe::json!({"path_accepted":true,"x":x,"y":y}))
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn stop_automation(&mut self) {
        if let Some(goal) = self.automated_goal.take() {
            if self.level.walker.as_ref().and_then(|w|w.destination()) == Some(goal) {
                self.interrupt_walk();
            }
        }
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn snapshot(&self, entities: bool) -> cg_pipe::Value {
        let view = self.level.aligned_view();
        if entities {
            let objects = self.entities.iter().map(|(id,e)| {
                let p = self.level.camera.project(e.walker.position(), view);
                let kind = match e.kind {
                    Kind::Player => "player", Kind::Npc => "npc", Kind::Pet => "pet",
                    Kind::Item => "item", Kind::Gold => "gold",
                };
                cg_pipe::json!({"id":id,"kind":kind,"name":e.name,"level":e.level,
                    "x":e.walker.tile.x,"y":e.walker.tile.y,"screen":[p.x,p.y]})
            }).collect::<Vec<_>>();
            return cg_pipe::json!({"entities":objects,"hovered":self.hovered});
        }
        let player = self.level.walker.as_ref().map(|walker| {
            let t = walker.tile;
            let p = self.level.camera.project(t.center(), view);
            cg_pipe::json!({"x":t.x,"y":t.y,"screen":[p.x,p.y]})
        });
        cg_pipe::json!({"group":self.group,"floor":self.level.map.id,"name":self.name,
            "ready":self.ready(),"stationary":self.stationary_tile().is_some(),"player":player,
            "zoom":self.level.camera.zoom(),"pending_npc":self.pending_npc,"hovered":self.hovered,
            "width":self.level.map.width,"height":self.level.map.height,"message":self.message})
    }

    pub(in crate::scene) fn inherit(&mut self, previous: &mut Self) {
        self.minimap.inherit(&previous.minimap);
        self.level.textures = previous.level.textures.take_for_map();
    }

    pub fn player_image(&self) -> u32 { self.actor.as_ref().map_or(0,|a| a.animation.id) }

    pub fn gear_preview(&mut self, resources: &mut Resources) -> Option<GearPreview> {
        GearPreview::load(self.actor.as_ref()?,&mut Textures::default(),resources)
    }

    pub(in crate::scene) fn map_bytes(&self) -> (usize, usize) {
        (self.level.map.storage_bytes(), self.minimap.buffer_bytes())
    }

    pub fn new(text: &str, player: i32, image: u32, resources: &mut Resources, audio: &mut Audio,
               connection: &Connection, server: &str, account: &str, role: i32) -> Result<Self, String> {
        let header = numbers(text)?;
        let [group, floor, width, height, x, y, _, _, extended, music, source, sequence] = header;
        let area = i64::from(width) * i64::from(height);
        if !(1..=4_000_000).contains(&area) || !(0..width).contains(&x) || !(0..height).contains(&y)
            || floor < 0 || !(0..6).contains(&group) { return Err("地图尺寸或坐标无效".into()); }
        let art = if extended != 0 && source > 0 { source } else { floor } as u32;
        let mut step = crate::timing::UpdateTimer::new("map_open");
        let (cache, map) = map_cache::MapCache::open(server, &header, resources, art);
        step.next("minimap_open");
        let minimap = MiniMap::new(&map, map_cache::exploration_path(server,&header,account,role));
        step.next("world_init");
        let pos = Tile { x, y };
        let mut camera = Camera::default();
        camera.focus(pos.center());
        let mut level = Level {
            map, walker: Some(Walker::new(pos)), camera, follow: true, hover: pos,
            visible: Vec::new(), textures: Textures::default(), loading: Some(MapLoad::default()),
            streaming: None, prepared_view: None, map_keys: Vec::new(), sprites: Default::default(),
        };
        level.textures.indexed = true;
        let track = u16::try_from(music).unwrap_or(0);
        let world = Self {
            bgm: if track > 0 { track } else { audio.config.world_bgm },
            level, cache, minimap, group, sequence, player, actor: actor(resources, image),
            #[cfg(all(windows, feature = "automation"))]
            automated_goal: None,
            follower: None, pet_placement: None,
            entities: BTreeMap::new(), hits: Vec::new(), labels: Default::default(),
            hovered: None, selected: None, pending_npc: None,
            sent: None, next_step_at: 0.0, next_turn_pickup_at: 0.0,
            pending: Default::default(), requested: pos, name: String::new(),
            event_sequence: 0, warp: None,
            message: "正在加载地块".into(), ready: false, deadline: get_time() + 20.0,
        };
        world.request(pos, true, connection)?;
        audio.select_scene(world.bgm);
        Ok(world)
    }

    fn request(&self, pos: Tile, full: bool, connection: &Connection) -> Result<(), String> {
        let map = &self.level.map;
        let left = (pos.x-22).max(0);
        let right = (pos.x+23).min(map.width);
        let top = (pos.y-22).max(0);
        let bottom = (pos.y+23).min(map.height);
        let old = self.requested;
        if full || pos.x.abs_diff(old.x) >= 45 || pos.y.abs_diff(old.y) >= 45 {
            return self.request_rect([left, top, right, bottom], connection);
        }
        let x0 = left.max(old.x-22);
        let x1 = right.min(old.x+23);
        let y0 = top.max(old.y-22);
        let y1 = bottom.min(old.y+23);
        for rect in [[left,top,x0,bottom], [x1,top,right,bottom], [x0,top,x1,y0], [x0,y1,x1,bottom]] {
            self.request_rect(rect, connection)?;
        }
        Ok(())
    }

    fn request_rect(&self, [left,top,right,bottom]: [i32;4], connection: &Connection) -> Result<(), String> {
        if left >= right || top >= bottom { return Ok(()); }
        // Each reply must fit in the server's 16 KiB encrypted frame.
        let rows = 990 / (right-left);
        for y in (top..bottom).step_by(rows as usize) {
            connection.send(packet("UUN", &[self.group, self.level.map.id as i32, left, y, right, (y+rows).min(bottom)]))?;
        }
        Ok(())
    }

    fn region(&mut self, text: &str, resources: &mut Resources) -> Result<(), String> {
        let mut step = crate::timing::UpdateTimer::new("region_parse");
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
        if layers[0].len() != n || layers[1].len() != n || parts.next().is_some() {
            return Err("地图图层尺寸不符".into());
        }
        step.next("region_apply");
        let changed = resources.apply_region(map, Tile { x, y }, (right-x) as usize, &layers).map_err(|e| e.to_string())?;
        self.level.prepared_view = None;
        if changed { self.minimap.changed(); }
        if let Some(cache) = &mut self.cache {
            if let Err(e) = cache.store(map, [x,y,right,bottom], changed) {
                log::warn!("Cannot save map cache {group}/{floor}: {e}");
                self.cache = None;
            }
        }
        if let Some(w) = &self.level.walker {
            if (x..right).contains(&w.tile.x) && (y..bottom).contains(&w.tile.y) {
                if !self.ready { self.message.clear(); }
                self.ready = true;
            }
        }
        Ok(())
    }

    pub fn packet(&mut self, op: &str, rest: &str, resources: &mut Resources, connection: &Connection,
                  daylight: &mut Daylight) -> Result<(), String> {
        match op {
            "bJg" => {
                let [palette, duration] = numbers(rest)?;
                daylight.change(palette, duration, resources);
            }
            "TeD" => {
                let decoded = rest.replace("\\z", "|").replace("\\c", ",").replace("\\y", "\\");
                let mut fields = decoded.split('|');
                self.name = fields.next().unwrap_or_default().to_owned();
                let fixed = fields.next().and_then(|s| s.trim().parse::<i32>().ok()).filter(|&id| id >= 0);
                daylight.map(fixed, resources);
            }
            "aBS" => self.region(rest, resources)?,
            "jmb" if self.warp.is_none() => {
                let [group, floor, x, y, right, bottom, ground, object, flags] = numbers(rest)?;
                let map = &self.level.map;
                if group != self.group || floor != map.id as i32 || x < 0 || y < 0
                    || right <= x || bottom <= y || right > map.width || bottom > map.height
                    || right-x > 45 || bottom-y > 45 { return Ok(()); }
                let rect = [x,y,right,bottom];
                if map_cache::checksums(map, rect) != Some([ground,object,flags]) {
                    self.request_rect(rect, connection)?;
                }
            }
            "EZ" => {
                let [sequence, success] = numbers(rest)?;
                if success == 0 && self.warp.is_some_and(|(id, _)| id == sequence) {
                    self.warp = None;
                    self.message = "传送失败，按 Enter 重试".into();
                }
            }
            "QBt" => {
                let [x, y, direction] = numbers(rest)?;
                let tile = Tile { x, y };
                if self.level.map.index(tile).is_some() {
                    let mut walker = Walker::new(tile);
                    walker.direction = direction.rem_euclid(8) as u16;
                    self.level.walker = Some(walker);
                    self.follower = None;
                    self.pet_placement = None;
                    self.pending_npc = None;
                    self.sent = None;
                    self.pending.clear();
                    if self.warp.take().is_some() {
                        self.level.follow = true;
                        self.message.clear();
                    }
                    self.requested = tile;
                    self.request(tile, true, connection)?;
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
                        (*object, *x, *y, *direction, *graphic,
                            name.replace("\\c", ",").replace("\\z", "|").replace("\\n", " ").replace("\\y", "\\")),
                    _ => continue,
                };
                let (Some(id), Ok(x), Ok(y), Ok(dir), Ok(image)) = (integer(object), sx.parse(),
                    sy.parse(), direction.parse::<u16>(), graphic.parse::<u32>()) else { continue };
                let tile = Tile { x, y };
                if self.level.map.index(tile).is_none() { continue; }
                if id == self.player {
                    self.pet_placement = Follower::placement(&fields,tile)
                        .filter(|&(_,pos,_,_)| self.level.map.index(pos).is_some())
                        .map(|(image,pos,dir,_)| (image,pos,dir));
                    if let Some(walker) = &mut self.level.walker {
                        if walker.destination().is_none() && self.sent.is_none() && walker.tile == tile {
                            walker.direction = dir % 8;
                        }
                    }
                    if self.actor.as_ref().map(|a| a.animation.id) != Some(image) {
                        self.actor = actor(resources, image);
                    }
                    continue;
                }
                if self.entities.len() >= 512 && !self.entities.contains_key(&id) { continue; }
                let kind = match fields.len() {
                    4 => Kind::Gold,
                    7 => Kind::Item,
                    _ if fields[0] == "3" => Kind::Pet,
                    _ if fields[0] == "1" && fields[6] == "0" => Kind::Npc,
                    _ => Kind::Player,
                };
                let level = if fields.len() >= 9 { fields[6].parse().unwrap_or(0) } else { 0 };
                let titles = if kind == Kind::Player { player_titles(&fields) } else { Default::default() };
                let follower = if kind == Kind::Player {
                    Follower::placement(&fields,tile)
                        .filter(|&(_,pos,_,_)| self.level.map.index(pos).is_some())
                        .map(|(image,pos,direction,name)| {
                            let name = name.replace("\\c",",").replace("\\z","|").replace("\\y","\\");
                            if let Some(entity) = self.entities.get_mut(&id) {
                                if let Some(mut old) = entity.follower.take().filter(|f| f.pet.image == image) {
                                    old.name = name;
                                    if entity.walker.destination().unwrap_or(entity.walker.tile) == tile
                                        && (entity.walker.next_tile().is_some() || old.pet.progress < 1.0) {
                                        return old;
                                    }
                                    old.pet.origin = vec2(pos.x as f32,pos.y as f32);
                                    old.pet.target = old.pet.origin;
                                    old.pet.progress = 1.0;
                                    old.pet.direction = direction;
                                    return old;
                                }
                            }
                            Box::new(RemotePet { pet: Follower::new(image,pos,direction,resources), name })
                        })
                } else { None };
                if let Some(entity) = self.entities.get_mut(&id) {
                    if entity.kind == kind && entity.actor.as_ref().is_some_and(|a| a.animation.id == image) {
                        entity.name = name;
                        entity.titles = titles;
                        entity.follower = follower;
                        entity.level = level;
                        entity.facing = dir % 8;
                        if entity.walker.destination().unwrap_or(entity.walker.tile) != tile {
                            entity.walker = Walker::new(tile);
                            entity.start_delay = 0.0;
                            entity.walk_hold = 0.0;
                        }
                        continue;
                    }
                }
                let mut walker = Walker::new(tile);
                walker.direction = dir % 8;
                let animation = if fields.len() >= 9 { actor(resources, image) } else { None };
                let picture = if animation.is_none() && image != 0 {
                    resources.picture_by_serial(image).map_err(|e| e.to_string())?
                } else { None };
                if image != 0 && animation.is_none() && picture.is_none() {
                    log::warn!("Missing world graphic: object={id} image={image} fields={}", fields.len());
                }
                self.entities.insert(id, Entity { kind, image, name, titles, level, walker, actor: animation, picture,
                    facing: dir % 8, speed: 100, start_delay: 0.0, walk_hold: 0.0, follower });
            },
            "uSB" => for id in rest.split(',').filter_map(integer) {
                self.entities.remove(&id);
                if self.selected == Some(id) {
                    self.cancel_approach();
                    self.selected = None;
                    self.message.clear();
                }
                if self.hovered == Some(id) { self.hovered = None; }
            },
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
                        self.pending_npc = None;
                        self.sent = None;
                        let mut walker = Walker::new(tile);
                        walker.direction = dir % 8;
                        self.level.walker = Some(walker);
                        self.follower = None;
                        self.pet_placement = None;
                    }
                    continue;
                }
                let Some(entity) = self.entities.get_mut(&id) else { continue };
                if fields[3] == "1" {
                    let starting = entity.walker.destination().is_none() && entity.walk_hold == 0.0;
                    let previous = entity.walker.tile;
                    entity.walker.sync_step(tile);
                    if entity.walker.destination().is_none() {
                        if previous != tile {
                            if let Some(f) = &mut entity.follower {
                                f.pet.origin = vec2(tile.x as f32,tile.y as f32);
                                f.pet.target = f.pet.origin;
                                f.pet.progress = 1.0;
                                f.pet.direction = dir % 8;
                            }
                        }
                        entity.start_delay = 0.0;
                        entity.walk_hold = 0.0;
                    } else if entity.kind == Kind::Player && starting {
                        entity.start_delay = REMOTE_WALK_BUFFER;
                    }
                    entity.speed = fields.get(5).and_then(|s| s.parse().ok()).filter(|&v| v > 0).unwrap_or(100);
                }
                entity.facing = dir % 8;
            },
            _ => {}
        }
        Ok(())
    }

    fn cancel_approach(&mut self) {
        if self.pending_npc.take().is_some() {
            if let Some(walker) = &mut self.level.walker { walker.stop(); }
        }
    }

    pub fn interrupt_walk(&mut self) {
        self.pending_npc = None;
        if let Some(walker) = &mut self.level.walker { walker.stop(); }
        self.hovered = None;
        self.selected = None;
    }

    pub fn ready(&self) -> bool { self.ready && self.warp.is_none() && self.level.loading.is_none() }

    pub fn stationary_tile(&self) -> Option<Tile> {
        let walker = self.level.walker.as_ref()?;
        (self.ready() && walker.next_tile().is_none() && self.sent.is_none()).then_some(walker.tile)
    }

    pub fn open_dialog(&mut self, rest: &str, messages: &mut Messages, gold: Option<i32>, has_pet: bool) -> bool {
        if !messages.open(rest, |id| self.entities.get(&id).map_or("对话", Entity::label).to_owned(), gold, has_pet) {
            return false;
        }
        self.pending_npc = None;
        self.message.clear();
        self.hovered = None;
        if let Some(walker) = &mut self.level.walker { walker.stop(); }
        true
    }

    pub fn update(&mut self, dt: f32, input: &FrameInput, resources: &mut Resources,
                  effects: &mut Effects, connection: &Connection, messages: &mut Messages,
                  panel_input: bool, pet_image: Option<u32>) -> Result<(), String> {
        let mut step = crate::timing::UpdateTimer::new("messages");
        #[cfg(all(windows, feature = "automation"))]
        if self.automated_goal.is_some() && (input.left.pressed || input.right.pressed ||
            !input.keys_pressed.is_empty() || self.stationary_tile().is_some()) {
            self.stop_automation();
        }
        if !self.ready && get_time() > self.deadline { return Err("地图加载超时".into()); }
        if self.warp.is_some_and(|(_, deadline)| get_time() > deadline) {
            self.warp = None;
            self.message = "传送超时，按 Enter 重试".into();
        }
        let player = self.level.walker.as_ref().ok_or("缺少玩家坐标")?;
        let exit = self.level.map.cell(player.tile).is_some_and(|cell| cell.exit);
        let mut goal = None;
        let consumed = panel_input || messages.update(input, player.tile, exit, connection, resources)
            || self.minimap.input(input, &self.level.map, player.tile, &mut goal);
        step.next("navigation");
        if let Some(tile) = goal {
            self.cancel_approach();
            let walker = self.level.walker.as_mut().ok_or("缺少玩家坐标")?;
            if walker.go(&self.level.map, tile) {
                self.selected = None;
                self.message.clear();
                self.level.follow = true;
            } else {
                self.message = "目标位置无法到达".into();
            }
        }
        if consumed {
            self.hovered = None;
        } else {
            let ground = self.pointer(input, connection)?;
            if self.ready { self.level.control(input, dt, &mut self.message, ground); }
        }
        if self.sent.is_none() {
            if let Some(id) = self.pending_npc { self.approach_npc(id, connection)?; }
        }
        step.next("movement");
        self.sync_follower(pet_image,resources);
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
                if let Some(pet) = &mut self.follower { pet.start_step(walker.tile); }
                self.next_step_at = get_time() + WALK_INTERVAL;
                if self.pending.len() >= 32 { self.pending.pop_front(); }
                self.pending.push_back(next);
            }
        }
        if self.sent.is_some() && self.sent == walker.next_tile() {
            walker.update_online(dt, WALK_INTERVAL as f32);
        }
        let tile = walker.tile;
        step.next("minimap");
        if self.ready { self.minimap.update(&self.level.map, tile); }
        step.next("player");
        let stepped = self.sent == Some(tile);
        if stepped { self.sent = None; }
        if let Some(actor) = &mut self.actor { actor.update(walker, dt, effects); }
        if self.level.follow { self.level.camera.focus(walker.position()); }
        let event = self.level.map.cell(tile).filter(|cell| cell.exit)
            .map_or(0, |cell| i32::from(cell.flags & 0xff));
        if self.ready && self.warp.is_none()
            && (stepped || (!consumed && walker.destination().is_none() && input.keys_pressed.contains(&KeyCode::Enter)))
            && event != 0 {
            walker.stop();
            self.pending_npc = None;
            self.hovered = None;
            self.selected = None;
            self.event_sequence = self.event_sequence.wrapping_add(1);
            connection.send(packet("pg", &[event, self.event_sequence, tile.x, tile.y, 8]))?;
            self.warp = Some((self.event_sequence, get_time() + 5.0));
            self.message = "正在传送".into();
        } else if self.warp.is_none() && tile.x.abs_diff(self.requested.x).max(tile.y.abs_diff(self.requested.y)) >= 4 {
            self.request(tile, false, connection)?;
            self.requested = tile;
        }

        step.next("map_prepare");
        if self.ready { self.level.prepare(resources, self.actor.as_ref()); }
        if let Some(pet) = &mut self.follower {
            let continuing = self.level.walker.as_ref().is_some_and(|w| w.next_tile().is_some());
            pet.advance(dt.min(0.1),dt.min(0.1)/WALK_INTERVAL as f32,continuing,&mut self.level.textures,resources);
        }
        if let (Some(actor), Some(walker)) = (&mut self.actor, &self.level.walker) {
            cache_name_height(actor, &self.level.textures, walker);
        }
        step.next("entities");
        for entity in self.entities.values_mut() {
            let interval = WALK_INTERVAL as f32 * 100.0 / f32::from(entity.speed);
            let mut pet_dt = dt.min(0.1);
            if entity.walker.destination().is_some() {
                let elapsed = dt - entity.start_delay;
                pet_dt = elapsed.clamp(0.0,0.1);
                entity.start_delay = (-elapsed).max(0.0);
                if elapsed > 0.0 {
                    if let Some(f) = &mut entity.follower {
                        let from = entity.walker.tile;
                        if f.pet.target != vec2(from.x as f32,from.y as f32) { f.pet.start_step(from); }
                        pet_dt *= 1.0 + entity.walker.remaining_path().count().saturating_sub(2) as f32 * 0.15;
                    }
                    entity.walker.update_remote(elapsed,interval);
                    if entity.kind == Kind::Player { entity.walk_hold = REMOTE_WALK_BUFFER; }
                }
            } else {
                entity.walk_hold = (entity.walk_hold - dt).max(0.0);
            }
            if entity.walker.destination().is_none() { entity.walker.direction = entity.facing; }
            if let Some(f) = &mut entity.follower {
                f.pet.advance(dt.min(0.1),pet_dt/interval,entity.walk_hold > 0.0,&mut self.level.textures,resources);
            }
            if let Some(actor) = &mut entity.actor {
                if entity.start_delay == 0.0 && (entity.walker.destination().is_some()
                    || entity.walk_hold == 0.0 || entity.walker.direction != actor.animation.clips[actor.clip].direction) {
                    actor.select(&entity.walker);
                }
                let clip = &actor.animation.clips[actor.clip];
                actor.player.advance(clip, dt.min(0.1), true, |_| {});
                let key = (actor.pack, clip.frames[actor.player.index].row as u64);
                self.level.textures.prepare_entity(key, clip.palette, resources);
                cache_name_height(actor, &self.level.textures, &entity.walker);
            } else if let Some(pic) = entity.picture {
                self.level.textures.prepare_entity(pic.key, 0, resources);
            }
        }
        Ok(())
    }

    pub fn empty_ground(&mut self, pos: (f32,f32)) -> bool {
        if self.stationary_tile().is_none() || self.minimap.covers(pos)
            || !(0.0..screen_width()).contains(&pos.0) || !(38.0..screen_height()-38.0).contains(&pos.1)
            || (!self.message.is_empty() && pos.1 >= screen_height()-80.0) { return false; }
        let mouse = ScreenPoint { x: pos.0, y: pos.1 };
        if self.pick(mouse,false).is_some() { return false; }
        let level = &self.level;
        let view = level.aligned_view();
        let point = level.camera.unproject(mouse,view);
        let tile = point.tile();
        if !level.map.cell(tile).is_some_and(|c| c.ground != 0 && c.walkable && !c.exit && c.object == 0)
            || self.entities.values().any(|e| e.walker.position().tile() == tile) { return false; }
        let actor_hit = |position: WorldPoint| {
            let p = level.actor_point(position);
            let scale = level.camera.zoom();
            position.tile() == tile || Rect::new(p.x-28.0*scale,p.y-80.0*scale,56.0*scale,92.0*scale).contains(pos.into())
        };
        if level.walker.as_ref().is_some_and(|w| actor_hit(w.position()))
            || self.follower.iter().chain(self.entities.values().filter_map(|e| e.follower.as_ref().map(|f| &f.pet)))
                .any(|pet| actor_hit(pet.position())) { return false; }
        !level.visible.iter().any(|(tile,pic,layer)| {
            if *layer == Layer::Ground { return false; }
            let center = tile.center();
            Rect::new(center.x+pic.offset.0 as f32,center.y+pic.offset.1 as f32,
                pic.size.0 as f32,pic.size.1 as f32).contains(vec2(point.x,point.y))
        })
    }

    fn pick(&mut self, mouse: ScreenPoint, cycle: bool) -> Option<i32> {
        let view = self.level.aligned_view();
        let world = self.level.camera.unproject(mouse, view);
        let hits = &mut self.hits;
        hits.clear();
        for (&id, entity) in &self.entities {
            if entity.is_city_stone(&self.level.map) {
                let Some((tile, _, object)) = entity.plaque(&self.level.map) else { continue };
                let Some(pic) = self.level.map.pictures.get(&(object, true)) else { continue };
                let Some(image) = self.level.textures.get(pic.key) else { continue };
                let p = tile.center();
                if image.hit(&image.sprite(p, Layer::Object), vec2(world.x-p.x, world.y-p.y)) {
                    return Some(id);
                }
                continue;
            }
            if entity.is_stone_part(&self.level.map) { continue; }
            let pos = entity.walker.position();
            let hit = if entity.kind == Kind::Gold {
                let p = self.level.camera.project(pos, view);
                vec2(mouse.x - p.x, mouse.y - p.y + 5.0).length_squared() <= 81.0
            } else if let Some((image, mut sprite)) = entity.sprite(&self.level.textures) {
                if entity.kind != Kind::Item { self.level.align_actor(&mut sprite, view); }
                image.hit(&sprite, vec2(world.x - pos.x, world.y - pos.y))
            } else {
                world.tile() == pos.tile()
            };
            if hit { hits.push((id, pos.y)); }
        }
        hits.sort_unstable_by(|a,b| b.1.total_cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
        if let Some(i) = hits.iter().position(|&(id,_)| Some(id) == self.selected) {
            return Some(hits[(i + usize::from(cycle)) % hits.len()].0);
        }
        hits.first().map(|hit| hit.0)
    }

    fn turn_or_pickup(&mut self, to: Tile, pickup: bool, connection: &Connection) -> Result<(), String> {
        let Some(from) = self.stationary_tile() else { return Ok(()) };
        let now = get_time();
        let Some(walker) = &mut self.level.walker else { return Ok(()) };
        let facing = i32::from(walker.direction);
        let dx = to.x - from.x;
        let dy = to.y - from.y;
        if pickup && dx.abs().max(dy.abs()) > 1 {
            self.message = "请靠近目标，站在相邻一格内拾取".into();
            return Ok(());
        }
        let dir = if from == to {
            if !pickup { return Ok(()); }
            let (x, y) = cg_core::movement::DIRECTIONS[facing as usize];
            let front = Tile { x: from.x + x, y: from.y + y };
            if self.entities.values().any(|e| e.pickup_tile() == Some(front)) {
                self.message = "前方也有可拾取目标，请先转向空地再拾取脚下物品".into();
                return Ok(());
            }
            facing
        } else {
            let angle = (dx as f32).atan2(-dy as f32);
            ((angle / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8)
        };
        if !pickup && dir == facing { return Ok(()); }
        if now < self.next_turn_pickup_at || now < self.next_step_at {
            self.message = if pickup { "请稍后再右键拾取" } else { "请稍后再右键转向" }.into();
            return Ok(());
        }
        connection.send(packet("fIM", &[from.x, from.y, dir]))?;
        walker.direction = dir as u16;
        self.next_turn_pickup_at = now + TURN_PICKUP_INTERVAL;
        self.next_step_at = now + WALK_INTERVAL;
        if pickup && dir != facing {
            self.message = "已转向目标，再次右键拾取".into();
        }
        Ok(())
    }

    fn pointer(&mut self, input: &FrameInput, connection: &Connection) -> Result<bool, String> {
        let (x, y) = input.position;
        if !self.ready || y >= screen_height() - 38.0 || input.middle.down {
            self.hovered = None;
            return Ok(false);
        }
        self.hovered = self.pick(ScreenPoint { x, y }, input.left.pressed && !input.right.pressed);
        if input.right.pressed && self.hovered.is_none() {
            let tile = self.level.camera.unproject(ScreenPoint { x, y }, self.level.aligned_view()).tile();
            self.hovered = self.entities.iter().find_map(|(&id, entity)| {
                (entity.kind == Kind::Npc && entity.walker.tile == tile
                    && !entity.is_city_stone(&self.level.map) && !entity.is_stone_part(&self.level.map)
                    && entity.walker.destination().is_none()).then_some(id)
            });
        }
        if !input.left.pressed && !input.right.pressed { return Ok(true); }
        self.cancel_approach();
        self.selected = self.hovered;
        self.message.clear();
        let Some(id) = self.selected else {
            if !input.right.pressed { return Ok(true); }
            if self.stationary_tile().is_none() { return Ok(true); }
            let to = self.level.camera.unproject(ScreenPoint { x, y }, self.level.aligned_view()).tile();
            self.turn_or_pickup(to, false, connection)?;
            return Ok(false);
        };
        let target = &self.entities[&id];
        if !input.right.pressed && !target.is_city_stone(&self.level.map) {
            let tile = target.walker.tile;
            if target.kind == Kind::Npc && target.walker.destination().is_none()
                && self.level.map.cell(tile).is_some_and(|cell| cell.exit && cell.walkable) {
                let Some(walker) = &mut self.level.walker else { return Ok(false) };
                if walker.go(&self.level.map, tile) {
                    self.level.follow = true;
                } else {
                    self.message = "目标位置无法到达".into();
                }
                return Ok(false);
            }
            return Ok(matches!(target.kind, Kind::Item | Kind::Gold));
        }
        let Some(walker) = &mut self.level.walker else { return Ok(false) };
        if target.kind == Kind::Npc {
            self.pending_npc = Some(id);
            self.level.follow = true;
            return Ok(false);
        }
        if walker.destination().is_some() {
            walker.stop();
            self.message = "停稳后再右键交互".into();
            return Ok(false);
        }
        if let Some(to) = target.pickup_tile() {
            self.turn_or_pickup(to, true, connection)?;
            return Ok(false);
        }
        if target.kind == Kind::Player {
            let to = target.walker.position().tile();
            self.turn_or_pickup(to, false, connection)?;
            return Ok(false);
        }
        Ok(false)
    }

    fn approach_npc(&mut self, id: i32, connection: &Connection) -> Result<(), String> {
        let Some(walker) = &mut self.level.walker else { return Ok(()) };
        let Some(target) = self.entities.get(&id).filter(|e| e.kind == Kind::Npc) else {
            self.pending_npc = None;
            walker.stop();
            return Ok(());
        };
        let map = &self.level.map;
        let to = target.walker.destination().unwrap_or(target.walker.tile);
        let occupied = |tile| self.entities.values().any(|e| {
            matches!(e.kind, Kind::Npc | Kind::Pet)
                && (e.walker.tile == tile || e.walker.destination() == Some(tile))
        });
        let mut goals = [to; 9];
        let mut count = 0;
        let open = |tile| map.cell(tile).is_some_and(|c| c.walkable && !c.exit);
        if target.is_city_stone(map) {
            if let Some((_, stand, _)) = target.plaque(map) {
                if open(stand) && !occupied(stand) { goals[0] = stand; count = 1; }
            }
        } else {
            for (dir, (dx, dy)) in cg_core::movement::DIRECTIONS.into_iter().enumerate() {
                let near = Tile { x: to.x + dx, y: to.y + dy };
                if occupied(near) { continue; }
                if open(near) { goals[count] = near; count += 1; }
                if dir != target.facing as usize { continue; }
                let far = Tile { x: near.x + dx, y: near.y + dy };
                if (!map.walkable(near) || walker.tile == far) && open(far) && !occupied(far) {
                    goals[count] = far;
                    count += 1;
                }
            }
        }
        let goals = &goals[..count];
        if !goals.contains(&walker.tile) {
            if walker.destination().is_some_and(|end| goals.contains(&end))
                && !walker.remaining_path().any(|p| p == to) { return Ok(()); }
            if !walker.go_to_any(map, goals, &[to, target.walker.tile]) {
                walker.stop();
                self.pending_npc = None;
                self.message = "无法到达交互位置".into();
            }
            return Ok(());
        }
        walker.stop();
        if get_time() < self.next_step_at { return Ok(()); }
        self.pending_npc = None;
        let from = walker.tile;
        let delta = ((to.x - from.x).signum(), (to.y - from.y).signum());
        let dir = cg_core::movement::DIRECTIONS.iter().position(|&d| d == delta).ok_or("无效方向")?;
        let command = (b'A' + dir as u8) as char;
        connection.send(format!("zA {} {} {} {}", number(from.x), number(from.y), command, number(self.sequence)))?;
        walker.direction = dir as u16;
        self.next_step_at = get_time() + WALK_INTERVAL;
        self.message = format!("已请求交互  {}", target.label());
        Ok(())
    }

    pub(super) fn hovered_plaque(&self) -> Option<Tile> {
        let entity = self.entities.get(&self.hovered?)?;
        entity.plaque(&self.level.map).map(|(tile, _, _)| tile)
    }

    fn sync_follower(&mut self, image: Option<u32>, resources: &Resources) {
        let (Some(image),Some(owner)) = (image,self.level.walker.as_ref()) else {
            if self.follower.take().is_some() { self.pet_placement = None; }
            return;
        };
        let placement = self.pet_placement.take().filter(|&(id,_,_)| id == image);
        if let Some(pet) = self.follower.as_mut().filter(|pet| pet.image == image) {
            if let Some((_,tile,dir)) = placement {
                if self.sent.is_none() && pet.progress >= 1.0 {
                    pet.origin = vec2(tile.x as f32,tile.y as f32);
                    pet.target = pet.origin;
                    pet.direction = dir;
                }
            }
            return;
        }
        let (_,tile,direction) = placement.unwrap_or((image,owner.tile,owner.direction));
        let mut pet = Follower::new(image,tile,direction,resources);
        if self.sent.is_some() { pet.start_step(owner.tile); }
        self.follower = Some(pet);
    }

    pub(super) fn sprites(&self) -> impl Iterator<Item = Sprite<'_>> {
        let view = self.level.aligned_view();
        let followers = self.follower.iter().chain(self.entities.values()
            .filter_map(|entity| entity.follower.as_ref().map(|f| &f.pet)))
            .filter_map(move |pet| {
            let actor = pet.actor.as_ref()?;
            let mut sprite = self.level.textures.actor(actor.pack,&actor.animation.clips[actor.clip],
                actor.player.index,pet.position())?;
            self.level.align_actor(&mut sprite,view);
            Some(sprite)
        });
        self.entities.iter().filter_map(move |(&id, entity)| {
            let (_, mut sprite) = entity.sprite(&self.level.textures)?;
            if matches!(entity.kind, Kind::Player | Kind::Pet | Kind::Npc) {
                self.level.align_actor(&mut sprite, view);
            }
            if self.hovered == Some(id) && !entity.is_city_stone(&self.level.map) {
                sprite.tint = Color::new(1.0, 1.0, 0.72, 1.0);
            }
            Some(sprite)
        }).chain(followers)
    }

    pub fn draw(&self, ui: &Ui, resources: &Resources, messages: &Messages, player_name: &str,
                titles: (&str,&str), show_names: bool, pet_name: Option<&str>, daylight: &Daylight) {
        clear_background(Color::from_rgba(20, 26, 36, 255));
        daylight.draw(|| self.level.draw(self.actor.as_ref(), false, resources, Some(self)));
        let view = self.level.aligned_view();
        let above = |p: ScreenPoint, height: f32| p.y - height * self.level.camera.zoom() - 6.0;
        let names = ui.text_layer();
        if let (Some(pet),Some(name)) = (self.follower.as_ref(),pet_name.filter(|_| show_names)) {
            if let Some(actor) = &pet.actor {
                let p = self.level.actor_point(pet.position());
                let y = above(p,actor.name_height.unwrap_or(48.0));
                if y >= 0.0 && y <= screen_height()-42.0 { ui.name_label(name,p.x,y,WHITE,false); }
            }
        }
        if let Some(walker) = self.level.walker.as_ref().filter(|_| show_names) {
            let p = self.level.actor_point(walker.position());
            let height = self.actor.as_ref().and_then(|a| a.name_height).unwrap_or(48.0);
            let y = above(p, height);
            if y >= 0.0 && y <= screen_height()-42.0 {
                ui.name_label(player_name, p.x, y, SKYBLUE, false);
                draw_titles(ui,titles,p.x,y);
            }
        }
        let mut labels = self.labels.borrow_mut();
        labels.clear();
        for (&id, entity) in &self.entities {
            if let Some(f) = entity.follower.as_ref().filter(|_| show_names) {
                if let Some(actor) = &f.pet.actor {
                    let p = self.level.actor_point(f.pet.position());
                    let y = above(p,actor.name_height.unwrap_or(48.0));
                    if y >= 0.0 && y <= screen_height()-42.0 { ui.name_label(&f.name,p.x,y,WHITE,false); }
                }
            }
            let character = matches!(entity.kind, Kind::Player | Kind::Pet | Kind::Npc);
            let p = if character { self.level.actor_point(entity.walker.position()) }
                else { self.level.camera.project(entity.walker.position(), view) };
            let selected = self.selected == Some(id);
            let hover = self.hovered == Some(id);
            if selected {
                let pos = entity.plaque(&self.level.map).map_or_else(|| entity.walker.position(), |(tile, _, _)| tile.center());
                self.level.outline_at(pos, GOLD);
            }
            if entity.kind == Kind::Gold {
                draw_circle(p.x, p.y-5.0, 8.0, BROWN);
                draw_circle(p.x, p.y-6.0, 6.5, GOLD);
                draw_circle(p.x-2.0, p.y-8.0, 2.0, WHITE);
            }
            if !selected && !hover && (entity.name.is_empty() || (!show_names && character)) { continue; }
            let y = if character {
                let height = entity.actor.as_ref().and_then(|a| a.name_height).or_else(|| {
                    let image = self.level.textures.get(entity.picture?.key)?;
                    Some(-image.offset.y)
                });
                above(p, height.unwrap_or(48.0))
            } else { p.y + 18.0 };
            if y < 0.0 || y > screen_height()-42.0 { continue; }
            labels.push((hover, selected, p.x, y, id));
        }
        labels.sort_unstable_by_key(|&(hover,selected,_,_,id)| (hover,selected,id));
        for &(hover, selected, x, y, id) in labels.iter() {
            let entity = &self.entities[&id];
            let color = if selected { GOLD } else if hover { SKYBLUE } else { WHITE };
            let draw = |label: &str| ui.name_label(label, x, y, color, selected || hover);
            if (hover || selected) && !matches!(entity.kind, Kind::Gold | Kind::Npc) && !entity.name.is_empty() {
                if entity.level > 0 {
                    ui.formatted(format_args!("{}  Lv.{}  {}",entity.category(),entity.level,entity.name), draw);
                } else {
                    ui.formatted(format_args!("{}  {}",entity.category(),entity.name), draw);
                }
            } else { draw(entity.label()); }
            if show_names && entity.kind == Kind::Player {
                draw_titles(ui,(&entity.titles.0,&entity.titles.1),x,y);
            }
        }
        drop(names);
        let panel = Color::from_rgba(10, 16, 24, 190);
        let (hour, minute, phase) = daylight.clock();
        let period = ["白天", "黄昏", "夜晚", "清晨"][phase as usize];
        ui.formatted(format_args!("{}  {hour:02}:{minute:02} {period}",self.name), |text| {
            let width = (ui.width(text,18)+18.0).max(182.0);
            let x = screen_width()-width-8.0;
            draw_rectangle(x,8.0,width,26.0,Color::from_rgba(8,15,24,128));
            ui.label(text,x+9.0,28.0,18,WHITE);
        });
        draw_rectangle(0.0, screen_height()-38.0, screen_width(), 38.0, panel);
        if !messages.modal() {
            ui.center(&self.message, screen_height()-56.0, 18, GOLD);
            if let Some(walker) = self.level.walker.as_ref().filter(|_| self.ready) {
                self.minimap.draw(ui, walker);
            }
        }
        messages.draw(ui);
    }
}
