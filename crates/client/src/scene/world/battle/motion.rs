use super::*;
use cg_core::resources::animation::Clip;

const TICK: f32 = 0.016;
const SUMMON_TIME: f32 = 50.0*TICK;
const ESCAPE_WINDUP: f32 = 120.0*TICK;
const ESCAPE_STEP: f32 = 6.0;
const ESCAPE_DISTANCE: f32 = 300.0*std::f32::consts::SQRT_2;
const HIT_STEPS: usize = 14;
const VOLLEY_REACTION: f32 = 44.0*TICK;
const RECOIL_STEPS: usize = HIT_STEPS*2-1;
const FALL_DELAY: f32 = (HIT_STEPS+54-1) as f32*TICK;

fn frame_step(clip: &Clip) -> f32 { scaled_step(clip,100) }

fn frame_countdown(clip: &Clip, percent: u32) -> u32 {
    let n = clip.frames.len() as u32;
    let ms = (clip.frame_time*n as f32*1000.0).round() as u32;
    (ms/(16*n)*percent/100).max(1)
}

fn scaled_step(clip: &Clip, percent: u32) -> f32 {
    (frame_countdown(clip,percent)+1) as f32*TICK
}

#[derive(Default)]
struct Flight {
    positions: Vec<Vec2>,
    sounds: Vec<(usize,u16)>,
    next_sound: usize,
}

impl Flight {
    fn launch(&mut self, origin: Vec2, mut axis: Vec2, bounds: Vec2, inset: Vec2) {
        let mut pos = origin;
        for step in 0..RECOIL_STEPS {
            pos += axis*if step%2 == 0 { 5.0 } else { -5.0 };
            self.positions.push(pos/bounds);
        }
        self.sounds.push((self.positions.len(),207));
        let mut bounces = 0;
        while pos.x >= -200.0 && pos.x <= bounds.x+200.0 && pos.y >= -200.0 && pos.y <= bounds.y+200.0 {
            pos += axis*15.0;
            if bounces < 3 {
                if (pos.x <= inset.x && axis.x < 0.0) || (pos.x >= bounds.x-inset.x && axis.x > 0.0) {
                    axis.x = -axis.x;
                } else if (pos.y <= inset.y && axis.y < 0.0) || (pos.y >= bounds.y && axis.y > 0.0) {
                    axis.y = -axis.y;
                } else {
                    self.positions.push(pos/bounds);
                    continue;
                }
                self.sounds.push((self.positions.len(),208));
                bounces += 1;
            }
            self.positions.push(pos/bounds);
        }
    }
}

struct SpellPath {
    points: Vec<Vec2>,
    contact: usize,
    hold: usize,
}

impl SpellPath {
    fn meteor(target: usize, height: f32, hold: usize) -> Self {
        let mut pos = vec2(if target < 10 { -100.0 } else { 100.0 },-200.0);
        let axis = -pos.normalize();
        let mut points = Vec::new();
        let mut speed = 0.0;
        while pos.y < 0.0 {
            points.push(pos-vec2(0.0,height));
            pos += axis*speed;
            speed += 0.5;
        }
        let contact = points.len();
        points.resize(contact+hold+1,vec2(0.0,-height));
        Self { points,contact,hold }
    }

    fn wind(field: &Field, target: usize, hold: usize) -> Self {
        let origin = vec2(screen_width()*0.5,screen_height()*0.5+20.0*field.scale);
        let mut pos = (origin-field.point(target))/field.scale;
        let speed = macroquad::rand::gen_range(4,9) as f32;
        let mut angle = (-pos.y).atan2(-pos.x)+(macroquad::rand::gen_range(-90,91) as f32).to_radians();
        let mut points = Vec::new();
        while pos.length() > 8.0 {
            points.push(pos);
            let turn = if points.len() >= 360 { std::f32::consts::PI } else { (points.len() as f32*0.1).to_radians() };
            let delta = (-pos.y).atan2(-pos.x)-angle;
            angle += delta.sin().atan2(delta.cos()).clamp(-turn,turn);
            pos += vec2(angle.cos(),angle.sin())*speed;
        }
        let contact = points.len();
        points.resize(contact+hold+1,pos);
        let axis = vec2(angle.cos(),angle.sin())*speed;
        let center = field.point(target);
        let bounds = vec2(screen_width(),screen_height());
        for _ in 0..360 {
            pos += axis;
            let point = center+pos*field.scale;
            if point.x < 0.0 || point.x > bounds.x || point.y < 0.0 || point.y > bounds.y { break; }
            points.push(pos);
        }
        Self { points,contact,hold }
    }
}

pub(super) struct Burst {
    pub actor: Actor,
    pub targets: Vec<usize>,
    start: f32,
    next: usize,
    pub visible: bool,
    pub offsets: Vec<(Vec2,usize)>,
    particles: bool,
    path: Option<SpellPath>,
    pub displacement: Option<Vec2>,
    pub hit_offset: Option<Vec2>,
}

impl Burst {
    pub(super) fn field_effect(&self) -> bool {
        matches!(self.actor.animation.id,0x1ae09..=0x1ae0c|0x1ae4b)
    }

    fn start_sound(&self) -> u16 {
        if self.particles { return if self.actor.animation.id == 110060 { 280 } else { 281 }; }
        match self.actor.animation.id {
            id @ 110420..=110461 => {
                let offset = id-110420;
                match offset%12 {
                    0|1 => 425+2*(offset/12) as u16,
                    3|4 => 426+2*(offset/12) as u16,
                    _ => 0,
                }
            }
            110052..=110055 | 0x1b199 => 259,
            110056..=110059 | 0x1b1aa => 260,
            110081..=110084 | 110180..=110183 | 0x1b1a6 | 0x1b1a9 => 261,
            110032..=110043 | 0x1b19a..=0x1b19c => 262,
            110044 | 0x1b1a3 => 269,
            110045..=110047 => 268,
            0x1ae09..=0x1ae0c | 0x1ae4b => 275,
            _ => 0,
        }
    }

    fn load(resources: &Resources, id: u32, targets: Vec<usize>, start: f32) -> Option<Self> {
        if targets.is_empty() { return None; }
        let actor = online::actor(resources,id)?;
        if actor.animation.clips.first()?.frames.is_empty() { return None; }
        Some(Self { actor,targets,start,next:0,visible:false,offsets:Vec::new(),particles:false,path:None,displacement:None,hit_offset:None })
    }

    fn duration(&self) -> f32 {
        if let Some(path) = &self.path { return (path.contact+path.hold+1) as f32*TICK; }
        if self.particles { return if self.actor.animation.id == 110060 { 125.0*TICK } else { 109.0*TICK }; }
        let clip = &self.actor.animation.clips[self.actor.clip];
        clip.frames.len() as f32*frame_step(clip)
    }

    fn strike_time(&self) -> f32 {
        if let Some(path) = &self.path { return self.start+path.contact as f32*TICK; }
        let clip = &self.actor.animation.clips[self.actor.clip];
        let strike = clip.frames.iter().position(|f| (10000..20000).contains(&f.event)).unwrap_or(clip.frames.len()/2);
        self.start+strike as f32*frame_step(clip)
    }

    fn tick(&mut self, time: f32, textures: &mut Textures, resources: &mut Resources, effects: &mut Effects) {
        if time < self.start { return; }
        let clip = &self.actor.animation.clips[self.actor.clip];
        if self.particles {
            if self.next == 0 {
                effects.trigger(self.start_sound());
                self.next = 1;
            }
            const X: [i32;16] = [48,44,34,18,0,-18,-34,-44,-48,-44,-34,-18,0,18,34,44];
            const Y: [i32;16] = [0,14,26,44,47,44,26,14,0,-14,-26,-44,-47,-44,-26,-14];
            let revive = self.actor.animation.id == 110060;
            let tick = ((time-self.start)/TICK) as usize;
            self.offsets.clear();
            let mut prepared = 0u64;
            for n in 0..32 {
                let i = if revive { 15-n%16 } else { n%16 };
                for j in 0..if revive { 4 } else { 1 } {
                    let spawn = if revive { (n+j+1)*3 } else { (n+1)*2 };
                    let Some(age) = tick.checked_sub(spawn) else { continue };
                    let t = age as f32;
                    let y = if revive { -100.0+3.0*t } else { -0.05*t*(t+1.0) };
                    if (revive && y > -40.0) || y < -100.0 { continue; }
                    let frame = ((t*TICK/frame_step(clip)) as usize)%clip.frames.len();
                    self.offsets.push((vec2(X[i] as f32,Y[i] as f32+y),frame));
                    if frame < 64 {
                        if prepared & (1u64 << frame) != 0 { continue; }
                        prepared |= 1u64 << frame;
                    }
                    textures.prepare_entity((self.actor.pack,clip.frames[frame].row as u64),clip.palette,resources);
                }
            }
            self.visible = !self.offsets.is_empty();
            return;
        }
        let index = ((time-self.start)/frame_step(clip)) as usize;
        if self.next == 0 { effects.trigger(self.start_sound()); }
        if let Some(path) = &self.path {
            let tick = ((time-self.start)/TICK) as usize;
            if self.next <= path.contact && tick >= path.contact {
                match self.actor.animation.id {
                    110044 | 0x1b1a3 => effects.trigger(269),
                    110045..=110047 => effects.trigger(268),
                    110032..=110034 => { effects.trigger(263); effects.trigger(132); }
                    110035..=110037 => effects.trigger(263),
                    110038..=110040 => effects.trigger(132),
                    _ => effects.trigger(131),
                }
            }
            self.next = tick+1;
            self.displacement = path.points.get(tick).copied();
            self.visible = self.displacement.is_some();
            if self.visible {
                let paused = tick.saturating_sub(path.contact).min(path.hold);
                let age = (tick-paused) as f32*TICK;
                self.actor.player.index = ((age/frame_step(clip)) as usize)%clip.frames.len();
                textures.prepare_entity((self.actor.pack,clip.frames[self.actor.player.index].row as u64),clip.palette,resources);
            }
            return;
        }
        for frame in clip.frames.iter().take(index+1).skip(self.next) { effects.trigger(frame.sound()); }
        self.next = index+1;
        self.visible = index < clip.frames.len();
        if self.visible {
            self.actor.player.index = index;
            textures.prepare_entity((self.actor.pack,clip.frames[index].row as u64),clip.palette,resources);
        }
    }
}

fn bomb(item: u32) -> (u32,Option<u32>) {
    match item {
        40779..=40799 => (99510+(item-40779),Some(104201+(item-40779))),
        48111..=48120 => (99772+(item-48111),Some(111058+(item-48111))),
        61027..=61047 => bomb(40779+(item-61027)),
        61048..=61052 => bomb(48111+(item-61048)),
        _ => (26220,None),
    }
}

const THROW_TICKS: f32 = 60.0;

pub(super) enum Projectile {
    Bomb(u32,Option<Key>),
    Ball(Actor),
    Missile(Actor,Vec2,f32),
    Weapon(u32,Option<Key>),
}

pub(super) struct Shot {
    pub visual: Projectile,
    offset: f32,
    start: f32,
    from: usize,
    to: usize,
    heights: Vec2,
    arrival: f32,
    sound: u16,
}

impl Shot {
    pub(super) fn position(&self, field: &Field, elapsed: f32, volley: bool) -> Option<Vec2> {
        if elapsed < self.start || elapsed >= self.arrival { return None; }
        let mut start = field.point(self.from)-vec2(0.0,self.heights.x*field.scale);
        if volley {
            let axis = (field.point(self.to)-field.point(self.from)).normalize_or_zero();
            start += axis*self.offset*field.scale;
            let aim = field.point(self.to)-vec2(0.0,self.heights.y*field.scale);
            let tick = ((elapsed-self.start)/TICK).round();
            return Some(start+(aim-start).normalize_or_zero()*10.0*tick*field.scale);
        }
        let delta = field.point(self.to)-vec2(0.0,self.heights.y*field.scale)-start;
        let tick = ((elapsed-self.start)/TICK).floor();
        if matches!(self.visual,Projectile::Bomb(..)) {
            let t = tick/THROW_TICKS;
            return Some(start+delta*t-vec2(0.0,400.0*t*(1.0-t)*field.scale));
        }
        let mut point = start+delta.normalize_or_zero()*((self.offset+10.0*tick)*field.scale);
        if let Projectile::Missile(_,axis,half) = &self.visual {
            let radius = (half.powi(2)-(tick+2.0-half).powi(2)).max(0.0);
            point += *axis*radius*field.scale;
        }
        Some(point)
    }
}

const QUAKE_TICKS: usize = 270;

pub(super) struct Stone {
    pub slot: usize,
    pub offset: Vec2,
    pub variant: usize,
    pub frame: usize,
    spawn: usize,
}

pub(super) struct Quake {
    pub actors: [Actor;2],
    pub stones: Vec<Stone>,
    first: usize,
    next: usize,
}

impl Quake {
    fn tick(&mut self, age: f32, textures: &mut Textures, resources: &mut Resources, effects: &mut Effects) {
        if age < 0.0 { return; }
        let tick = (age/TICK) as usize;
        if self.next == 0 { effects.trigger(5); }
        let radius = if self.first == 10 { 30 } else { 40 };
        while self.next <= tick && self.next < QUAKE_TICKS {
            for slot in self.first..self.first+10 {
                if macroquad::rand::gen_range(0,3) != 0 { continue; }
                let x = macroquad::rand::gen_range(-radius,radius+1);
                let y = macroquad::rand::gen_range(-2*radius,1);
                let variant = macroquad::rand::gen_range(0usize,2);
                self.stones.push(Stone { slot,offset:vec2(x as f32,y as f32),variant,frame:0,spawn:self.next });
                if macroquad::rand::gen_range(0,31) == 0 { effects.trigger(263); }
            }
            self.next += 1;
        }
        let mut prepared = [0u64;2];
        self.stones.retain_mut(|stone| {
            let actor = &self.actors[stone.variant];
            let clip = &actor.animation.clips[0];
            stone.frame = ((tick-stone.spawn) as f32*TICK/frame_step(clip)) as usize;
            let Some(frame) = clip.frames.get(stone.frame) else { return false };
            let mask = 1u64.checked_shl(stone.frame as u32).unwrap_or(0);
            if prepared[stone.variant] & mask == 0 {
                textures.prepare_entity((actor.pack,frame.row as u64),clip.palette,resources);
                prepared[stone.variant] |= mask;
            }
            true
        });
    }
}

pub(super) struct Ride {
    pub rider: usize,
    pub pet: usize,
    pub separating: bool,
    pub actors: [Actor;2],
}

impl Ride {
    pub(super) fn positions(&self, field: &Field, time: f32) -> [Vec2;2] {
        let tick = (time/TICK).floor().clamp(0.0,30.0);
        let origin = field.point(self.rider);
        let companion = field.point(self.pet);
        let (from,to) = if self.separating { (origin,companion) } else { (companion,origin) };
        let step = (tick*8.0*field.scale).min(from.distance(to));
        let pet = from+(to-from).normalize_or_zero()*step;
        let height = 225.0-(tick-15.0).powi(2);
        [origin-vec2(0.0,height*field.scale),pet]
    }
}

fn strike_frame(clip: &Clip) -> usize {
    clip.frames.iter().position(|f| (10000..20000).contains(&f.event)).unwrap_or(clip.frames.len()/2)
}

struct BowDraw {
    start: f32,
    facing: u16,
    release: f32,
    sound: u16,
}

#[derive(Default)]
struct Volley {
    draws: Vec<BowDraw>,
    finish: f32,
    slow: Vec<std::ops::Range<u32>>,
    remainder: f32,
    phase: u32,
    delta: f32,
}

impl Volley {
    fn frame_ticks(clip: &Clip) -> u32 {
        frame_countdown(clip,33)
    }

    fn advance(&mut self, time: f32, dt: f32) -> f32 {
        let mut tick = (time/TICK).round() as u32;
        self.remainder += dt;
        while self.remainder >= TICK {
            self.remainder -= TICK;
            self.phase = (self.phase+1)%4;
            if self.phase == 0 || !self.slow.iter().any(|window| window.contains(&tick)) {
                tick += 1;
            }
        }
        let next = tick as f32*TICK;
        self.delta = next-time;
        next
    }
}

#[derive(Default)]
pub(super) struct Timing {
    pub ride: Option<Ride>,
    pub quake: Option<Quake>,
    pub bursts: Vec<Burst>,
    pub release: f32,
    pub shots: Vec<Shot>,
    impacts: Vec<(usize,f32)>,
    pub(super) processed: Option<f32>,
    launched: bool,
    death_sound_at: Option<f32>,
    summoning: [bool;20],
    withdrawing: Option<usize>,
    deferred: Vec<u16>,
    travel: f32,
    pub(super) impact: f32,
    pub(super) resolved: bool,
    end: f32,
    starts: [f32;20],
    hit_stop: [f32;20],
    escape_pet: Option<usize>,
    facing: [u16;20],
    started: [Option<f32>;20],
    falling: [bool;20],
    flight: [Flight;20],
    volley: Volley,
    held: [Option<usize>;20],
    run_from: [Vec2;20],
    runs: [f32;20],
    returns: [f32;20],
    at_target: [bool;20],
    fall_end: f32,
}

impl Timing {
    pub(super) fn result_time(&self, index: usize) -> f32 {
        self.impacts.get(index).map_or(self.impact,|&(_,at)| at)
    }

    pub(super) fn hit_time(&self, i: usize) -> f32 {
        self.impacts.iter().filter(|&&(victim,_)| victim == i)
            .map(|&(_,at)| at).reduce(f32::max).unwrap_or(self.impact)
    }

    pub(super) fn reaction_time(&self, i: usize, time: f32) -> f32 {
        let mut latest: Option<f32> = None;
        let mut first = self.impact;
        for &(victim,at) in &self.impacts {
            if victim != i { continue; }
            first = first.min(at);
            if at <= time { latest = Some(latest.map_or(at,|prev| prev.max(at))); }
        }
        latest.unwrap_or(first)
    }

    pub(super) fn advance_time(&mut self, time: f32, dt: f32) -> f32 {
        if !self.volley.draws.is_empty() { return self.volley.advance(time,dt); }
        if !self.falling.contains(&true) { return time+dt; }
        let impact = (0..20).filter(|&i| self.falling[i]).map(|i| self.hit_time(i)).fold(self.impact,f32::min);
        let end = impact+RECOIL_STEPS as f32*TICK;
        if time+dt <= impact || time >= end { return time+dt; }
        let start = time.max(impact);
        let remaining = dt-(start-time);
        let slow = remaining.min((end-start)*4.0);
        start+slow*0.25+(remaining-slow)
    }

    fn reaction_tick(&self, since: f32) -> usize {
        let tick = since/TICK;
        if self.volley.draws.is_empty() { tick as usize } else { tick.round() as usize }
    }

    pub(super) fn recoil(&self, i: usize, since: f32) -> Option<f32> {
        let steps = if self.falling[i] { RECOIL_STEPS } else { HIT_STEPS-1 };
        let tick = self.reaction_tick(since);
        if since < 0.0 || tick >= steps { return None; }
        Some(if tick%2 == 0 { 5.0 } else { -5.0 })
    }

    pub(super) fn reacting(&self, i: usize, time: f32) -> bool {
        self.falling[i] && (self.hit_time(i)..self.hit_time(i)+FALL_DELAY).contains(&time)
    }

    pub(super) fn summon_scale(&self, slot: usize, elapsed: f32) -> f32 {
        if elapsed < self.impact { return 1.0; }
        let progress = ((elapsed-self.impact+TICK)/SUMMON_TIME).min(1.0);
        if self.withdrawing == Some(slot) { 1.0-progress } else if self.summoning[slot] { progress } else { 1.0 }
    }

    pub(super) fn duration(&self) -> f32 {
        let back = self.returns.iter().copied().fold(0.0_f32,f32::max);
        (self.end+back).max(self.fall_end)
    }

    fn spell(&mut self, event: &Event, resources: &Resources, field: &Field, battle: &Battle) {
        let Event::Skill { id,caster,visual,.. } = event else { return };
        if *caster >= 20 || (visual.animation.is_none() && !matches!(id/100,400..=402)) { return; }
        let group = match visual.effect {
            Some(0..=5) => 32,
            Some(10) => 67,
            Some(11) => 68,
            Some(13) => 83,
            Some(_) => return,
            None => id/100,
        };
        let level = skill_level(*id);
        let tier = 3-level.min(11)/3;
        let (cast,high) = match group {
            19..=31 | 86 | 97 | 267 | 400 | 402 => (110052,0x1b199),
            61..=66 | 68 | 83 | 401 => (110081,0x1b1a6),
            32..=60 | 67 | 88 | 98..=104 => (110056,0x1b1aa),
            12 => (110180,0x1b1a9),
            _ => return,
        };
        let cast = if level >= 12 { high } else { cast+tier };
        if let Some(burst) = Burst::load(resources,cast,vec![*caster],0.0) {
            if group == 267 {
                self.starts[*caster] += burst.duration();
                self.release += burst.duration();
            } else {
                self.release = self.release.max(burst.duration());
            }
            self.bursts.push(burst);
        }
        self.impact = self.release;
        if group == 86 {
            if event.results().iter().any(|hit| hit.flags & 0x80020 == 0x80020) {
                self.death_sound_at = Some(self.impact+8.0*TICK);
            }
            return;
        }
        if group == 97 {
            if let (Some(a),Some(b)) = (online::actor(resources,110006),online::actor(resources,110007)) {
                let actors = [a,b];
                let tail = actors.iter().map(|actor| {
                    let clip = &actor.animation.clips[0];
                    frame_step(clip)*clip.frames.len() as f32
                }).fold(0.0,f32::max);
                self.quake = Some(Quake { actors,stones:Vec::new(),first:if *caster < 10 { 10 } else { 0 },next:0 });
                self.impact = self.release+QUAKE_TICKS as f32*TICK;
                self.fall_end = self.impact+tail;
                self.deferred.push(263);
            }
            return;
        }
        if matches!(group,50..=53|88) {
            let image = match group { 50 => 0x1ae0c, 51 => 0x1ae09, 52 => 0x1ae0a, 53 => 0x1ae0b, _ => 0x1ae4b };
            if let Some(burst) = Burst::load(resources,image,vec![*caster],self.release) {
                self.fall_end = self.fall_end.max(self.release+burst.duration());
                self.bursts.push(burst);
            }
            return;
        }
        let (base,stride,high) = match group {
            19|23|27 => (110032,3,0x1b19a),
            20|24|28 => (110020,3,0x1b19d),
            21|25|29 => (110140,3,0x1b1a0),
            22|26|30|400 => (110044,1,0x1b1a3),
            401 => (0x1adfa,0,0x1adfa),
            31 => (110063,1,0x1b1a4),
            32..=49 => (0x1adf7,1,0x1b1d7),
            61..=63 | 83 => (0x1ae05,1,0x1ae05),
            54 => (0x1ae51,1,0x1b199),
            55..=60 => (0x1ae19,1,0x1b1ad),
            64..=66 => (0x1ae60,1,0x1b1ab),
            67 => (110011,0,110011),
            68 => (110060,0,110060),
            99..=104 => (0x1ae6d,0,0x1b1d1),
            _ => return,
        };
        let mut targets = Vec::new();
        for hit in event.results() {
            if group == 401 && hit.flags & 0x80000 == 0 { continue; }
            if hit.target < 20 && !targets.contains(&hit.target) { targets.push(hit.target); }
        }
        if group == 401 {
            if targets.is_empty() { return; }
            self.deferred.push(255);
        }
        let image = if level >= 12 { high } else { base+stride*tier };
        if (99..=104).contains(&group) && event.results().iter().any(|hit| hit.flags & 0x80000 != 0) {
            self.deferred.push(if group%2 == 1 { 253 } else { 274 });
        }
        if matches!(group,67|68) {
            if let Some(mut burst) = Burst::load(resources,image,targets,self.release) {
                burst.particles = true;
                self.impact = self.release+burst.duration();
                self.fall_end = self.fall_end.max(self.impact);
                self.bursts.push(burst);
            }
            return;
        }
        if matches!(group,19..=30|400) {
            for (index,target) in targets.into_iter().enumerate() {
                let start = self.release+if index == 0 { 0.0 } else { macroquad::rand::gen_range(0,31) as f32*TICK };
                let variant = if stride == 3 { macroquad::rand::gen_range(0u32,3) } else { 0 };
                let Some(mut burst) = Burst::load(resources,image+variant,vec![target],start)
                    .or_else(|| Burst::load(resources,image,vec![target],start)) else { continue };
                let hold = if event.results().iter().any(|h| h.target == target && h.flags & 8 == 0 && h.amount.unwrap_or(0) > 0) {
                    if self.falling[target] { 28 } else { 14 }
                } else { 0 };
                let (top,height) = battle.units[target].as_ref().and_then(|u| u.actor.as_ref())
                    .and_then(|a| battle.textures.actor(a.pack,&a.animation.clips[a.clip],a.player.index,WorldPoint { x:0.0,y:0.0 }))
                    .map_or((-48.0,48.0),|s| (-s.anchor.y*s.size.y,s.size.y));
                match group {
                    19|23|27 => burst.path = Some(SpellPath::meteor(target,-top-height*0.5,hold)),
                    20|24|28 => burst.displacement = Some(vec2(0.0,1.0)),
                    21|25|29 => burst.displacement = Some(vec2(0.0,(top*0.5).trunc())),
                    22|26|30|400 => burst.path = Some(SpellPath::wind(field,target,hold)),
                    _ => {}
                }
                let at = burst.strike_time();
                for (n,hit) in event.results().iter().enumerate() {
                    if hit.target == target { self.impacts[n].1 = at; }
                }
                self.impact = self.impact.max(at);
                self.fall_end = self.fall_end.max(start+burst.duration());
                self.bursts.push(burst);
            }
            return;
        }
        if let Some(burst) = Burst::load(resources,image,targets,self.release) {
            self.impact = burst.strike_time();
            self.fall_end = self.release+burst.duration();
            self.bursts.push(burst);
        }
    }

    fn hit_effects(&mut self, event: &Event, resources: &Resources, battle: &Battle) {
        for (n,hit) in event.results().iter().enumerate() {
            if hit.target >= 20 || hit.victim() >= 20 { continue; }
            let shield = match hit.flags & 0x7e000 {
                0x2000 => Some(0x1ae1d), 0x4000 => Some(0x1ae25), 0x8000 => Some(0x1ae2d),
                0x10000 => Some(0x1ae21), 0x20000 => Some(0x1ae29), 0x40000 => Some(0x1ae31),
                _ => None,
            };
            if let Some(id) = shield {
                if let Some(burst) = Burst::load(resources,id,vec![hit.cover.unwrap_or(hit.target)],self.result_time(n)) {
                    self.fall_end = self.fall_end.max(burst.start+burst.duration());
                    self.bursts.push(burst);
                }
                if hit.victim() == hit.target { continue; }
            }
            let barrier = matches!(event,Event::Skill { id,.. } if id/100 == 402);
            if !barrier && !hit.physical && !matches!(event,Event::Skill { id,.. }
                if matches!(id/100,19..=30|267) && hit.amount.is_some()) { continue; }
            if hit.flags & 0x100 != 0 && self.shots.is_empty() { self.deferred.push(210); }
            if hit.flags & 0x108 != 0 { continue; }
            if hit.flags & 0x10 == 0 && hit.amount.is_some_and(|n| n > 0) && shield.is_none() && matches!(event,Event::Skill { id,.. }
                if matches!(id/100,0|1|3|5|6|75..=81|84|85|87)) {
                self.deferred.push(143);
            }
            let i = hit.victim();
            let size = battle.units[i].as_ref().and_then(|unit| unit.actor.as_ref())
                .and_then(|actor| battle.textures.actor(actor.pack,&actor.animation.clips[actor.clip],
                    actor.player.index,WorldPoint { x:0.0,y:0.0 }))
                .map_or(vec2(40.0,48.0),|sprite| vec2(sprite.size.x,sprite.size.y*sprite.anchor.y));
            let mut overlay = None;
            let mut direction = 0;
            let effect = if barrier { 0x1af8a }
                else if hit.flags & 4 != 0 { 110000 }
                else if hit.flags & 0x800 != 0 { 110099 }
                else if hit.flags & 0x400 != 0 { 110098 }
                else if hit.physical && hit.flags & 0x10 != 0 { macroquad::rand::gen_range(110001u32,110004) }
                else if let Event::Skill { id,.. } = event {
                    let level = skill_level(*id);
                    let high = level >= 12;
                    match id/100 {
                        0 => if high { 0x1b1b5 } else { 0x1ae35 },
                        1 => if high { 0x1b1c7 } else { 0x1ae36 },
                        3 => if high { 0x1b1c6 } else { 0x1ae37 },
                        5 => if high { 0x1b1cc } else { 0x1ae3b },
                        6 => if high { 0x1b1ca } else { 0x1ae39 },
                        75..=80 | 110 => 0x1adfa,
                        2002 => hit.thrown_item.and_then(|item| bomb(item).1).unwrap_or(110000),
                        257 if (9..12).contains(&level) => {
                            overlay = Some(0x1af8c);
                            0x1adbe
                        }
                        257 => if high { 0x1b1cb } else { 0x1af8c },
                        258 => 0x1af8d,
                        259 => {
                            overlay = Some(0x1af86);
                            macroquad::rand::gen_range(110001u32,110004)
                        }
                        260 => if high { 0x1b1ce } else { 0x1af89 },
                        262 if high => 0x1b1c9,
                        262 => {
                            direction = 1;
                            0x1af89
                        }
                        81 => 0x1ae5e, 84 => 0x1ae5f, 85 => 0x1ae4f, 87 => 0x1ae50,
                        _ => macroquad::rand::gen_range(110001u32,110004),
                    }
                } else { 110001+(i%3) as u32 };
            for id in [Some(effect),overlay,(hit.flags & 2 != 0).then_some(110008)].into_iter().flatten() {
                if self.bursts.iter().any(|b| b.actor.animation.id == id && b.targets.contains(&i) && b.start == self.result_time(n)) { continue; }
                if let Some(mut burst) = Burst::load(resources,id,vec![i],self.result_time(n)) {
                    let x = macroquad::rand::gen_range(0,(size.x*0.5) as i32+1)-(size.x*0.25) as i32;
                    let y = macroquad::rand::gen_range(0,(size.y/3.0) as i32+1)-(size.y*0.25) as i32;
                    burst.hit_offset = Some(vec2(x as f32,y as f32));
                    if direction != 0 && id == effect {
                        burst.actor.clip = clip_index(&burst.actor,direction,0);
                    }
                    self.fall_end = self.fall_end.max(burst.start+burst.duration());
                    self.bursts.push(burst);
                }
            }
        }
    }

    pub(super) fn flight(&self, i: usize, time: f32) -> Option<Vec2> {
        let path = &self.flight[i].positions;
        if path.is_empty() || time < self.hit_time(i) { return None; }
        let tick = self.reaction_tick(time-self.hit_time(i));
        Some(path[tick.min(path.len()-1)]*vec2(screen_width(),screen_height()))
    }

    pub(super) fn escape_offset(&self, i: usize, actor: usize, time: f32) -> f32 {
        if i != actor && self.escape_pet != Some(i) { return 0.0; }
        let ticks = ((time-self.impact).max(0.0)/TICK).floor();
        (ticks*ESCAPE_STEP).min(ESCAPE_DISTANCE)*std::f32::consts::FRAC_1_SQRT_2
    }

    pub(super) fn approach_offset(&self, i: usize, time: f32, offset: Vec2) -> Vec2 {
        let run = self.runs[i];
        if run > 0.0 && time < run { return self.run_from[i].lerp(offset,time/run); }
        if self.returns[i] > 0.0 && time >= self.end {
            return offset*(1.0-(time-self.end)/self.returns[i]).clamp(0.0,1.0);
        }
        if self.at_target[i] || run > 0.0 { offset } else { Vec2::ZERO }
    }
}

fn clip_index(actor: &Actor, direction: u16, action: u16) -> usize {
    let clips = &actor.animation.clips;
    let find = |a| clips.iter().position(|c| c.direction == direction && c.action == a);
    if action == 10 && let Some(index) = find(10)
        .or_else(|| clips.iter().position(|c| c.action == 10)).or_else(|| find(8)) {
        return index;
    }
    find(action).or_else(|| clips.iter().position(|c| c.action == action))
        .or_else(|| find(match action { 3 => 1, 6 => 5, _ => 0 }))
        .or_else(|| find(0)).or_else(|| clips.iter().position(|c| c.action == 0))
        .or_else(|| clips.iter().position(|c| c.action != 10)).unwrap_or(0)
}

fn skill_level(id: u32) -> u32 {
    let rank = id%100;
    (rank % if rank >= 50 { 50 } else { 30 }).min(14)
}

fn attack(event: &Event, i: usize) -> u16 {
    if matches!(event,Event::Skill { id,.. } if id/100 == 267) { return 6; }
    if event.destination(i).is_some() || (event.ranged() && matches!(event,Event::Skill { .. })) { 5 } else { 6 }
}

impl Battle {
    pub(in crate::scene) fn prepare_sounds(&self, resources: &Resources, audio: &mut crate::audio::Audio) {
        if self.elapsed != 0.0 { return; }
        if self.playing.is_none() && self.display_turn.is_none() {
            for id in [51,57] {
                if let Some(path) = resources.sounds.get(&id) { audio.prepare_effect(id,path); }
            }
        }
        let Some(record) = &self.playing else { return };
        if self.motion.death_sound_at.is_some() && let Some(path) = resources.sounds.get(&218) {
            audio.prepare_effect(218,path);
        }
        if self.motion.quake.is_some() && let Some(path) = resources.sounds.get(&5) {
            audio.prepare_effect(5,path);
        }
        if self.motion.ride.is_some() {
            for id in [465,462] {
                if let Some(path) = resources.sounds.get(&id) { audio.prepare_effect(id,path); }
            }
        }
        if !self.motion.shots.is_empty() {
            for id in [141,142,254,255,210,267,268] {
                if let Some(path) = resources.sounds.get(&id) { audio.prepare_effect(id,path); }
            }
        }
        for &id in &self.motion.deferred {
            if let Some(path) = resources.sounds.get(&id) { audio.prepare_effect(id,path); }
        }
        if self.motion.flight.iter().any(|f| !f.positions.is_empty()) {
            for id in [207,208] {
                if let Some(path) = resources.sounds.get(&id) { audio.prepare_effect(id,path); }
            }
        }
        for burst in &self.motion.bursts {
            let id = burst.start_sound();
            if let Some(path) = resources.sounds.get(&id) { audio.prepare_effect(id,path); }
            if id == 262 {
                for id in [263,132,131] {
                    if let Some(path) = resources.sounds.get(&id) { audio.prepare_effect(id,path); }
                }
            }
            for frame in &burst.actor.animation.clips[burst.actor.clip].frames {
                let id = frame.sound();
                if let Some(path) = resources.sounds.get(&id) { audio.prepare_effect(id,path); }
            }
        }
        for (i,unit) in self.units.iter().enumerate() {
            let Some(actor) = unit.as_ref().and_then(|u| u.actor.as_ref()) else { continue };
            let direction = self.motion.facing[i];
            let fall = if self.motion.flight[i].positions.is_empty() { 10 }
                else if record.event.guarded(i) { 9 } else { 8 };
            let reaction = if self.motion.falling[i] { Some(fall) }
                else if record.event.guarded(i) { Some(9) }
                else if record.event.hit(i) { Some(8) } else { None };
            let actions = [record.event.acts(i).then(|| attack(&record.event,i)),reaction,
                self.motion.falling[i].then_some(if record.event.guarded(i) { 9 } else { 8 }),
                (self.motion.runs[i] > 0.0).then_some(3)];
            for action in actions.into_iter().flatten() {
                let clip = &actor.animation.clips[clip_index(actor,direction,action)];
                for frame in &clip.frames {
                    let id = frame.sound();
                    if let Some(path) = resources.sounds.get(&id) { audio.prepare_effect(id,path); }
                }
            }
        }
    }

    pub(super) fn start_motion(&mut self, resources: &Resources) {
        let Some(record) = &self.playing else { return };
        let event = &record.event;
        let mut timing = Timing::default();
        let field = Field::new(self.display_me);
        if let Event::Ride(i,j,Some(rider),pet) = event && *i < 20 && *j < 20 {
            let images = if let Some(pet) = pet { Some((rider.image,pet.image)) }
                else { self.units[*i].as_ref().zip(self.units[*j].as_ref()).map(|(r,p)| (r._image,p._image)) };
            if let Some((r,p)) = images && let Some(rider) = online::actor(resources,r)
                && let Some(mount) = online::actor(resources,p) {
                timing.ride = Some(Ride { rider:*i,pet:*j,separating:pet.is_some(),actors:[rider,mount] });
                timing.impact = 30.0*TICK;
                timing.end = timing.impact+TICK;
                self.motion = timing;
                return;
            }
        }
        let transition = match event {
            Event::Transform(i,_,active,element) if *i < 20 => {
                let element = if *active { *element } else { self.units[*i].as_ref().and_then(|u| u.spirit) };
                let side = u32::from(i/10 != self.display_me/10);
                let base = if *active { 0x1af54 } else { 0x1af57 };
                element.map(|e| (*i,base+12*e+side))
            }
            _ => None,
        };
        if let Some((slot,image)) = transition && let Some(burst) = Burst::load(resources,image,vec![slot],0.0) {
            timing.end = burst.duration();
            timing.impact = timing.end;
            timing.bursts.push(burst);
            for i in 0..20 { timing.facing[i] = if i/10 == self.display_me/10 { 0 } else { 4 }; }
            self.motion = timing;
            return;
        }
        if let Event::Escape(i,code) = event && *i < 20 {
            timing.impact = ESCAPE_WINDUP;
            let direction = if *i/10 == self.display_me/10 { 4 } else { 0 };
            let actor = self.units[*i].as_ref();
            if let Some(burst) = Burst::load(resources,22320,vec![*i],0.0) {
                timing.bursts.push(burst);
            }
            if *code == 0 {
                let fall = actor.and_then(|u| u.actor.as_ref()).map_or(0.0,|a| {
                    let clip = &a.animation.clips[clip_index(a,direction,10)];
                    clip.frames.len() as f32*scaled_step(clip,30)
                });
                timing.end = timing.impact+fall+60.0*TICK;
            } else {
                let pet = *i/10*10+(*i+5)%10;
                if actor.is_some_and(|u| u.status & 4 != 0)
                    && self.units[pet].as_ref().is_some_and(|u| u.status & 8 != 0) {
                    timing.escape_pet = Some(pet);
                }
                timing.deferred.push(211);
                timing.end = timing.impact+(ESCAPE_DISTANCE/ESCAPE_STEP).ceil()*TICK;
            }
            self.motion = timing;
            return;
        }
        let exchange = event.counter_exchange();
        let mut recovery = 0.0_f32;
        let mut fall_duration = 0.0_f32;
        for hit in event.results() {
            if hit.flags & 0x20 == 0 || matches!(event,Event::Item(6,..)) { continue; }
            let i = hit.victim();
            let Some(unit) = self.units.get(i).and_then(Option::as_ref) else { continue };
            if unit.dead() || timing.falling[i] { continue; }
            let direction = if i/10 == self.display_me/10 { 0 } else { 4 };
            let duration = if hit.flags & 0x40 != 0 {
                let bounds = vec2(screen_width().max(1.0),screen_height().max(1.0))/field.scale;
                let origin = if hit.cover == Some(i) { field.cover_point(hit.target,hit.actor) }
                    else { field.point(i)+event.approach_target(i).map_or(Vec2::ZERO,|to| field.approach(i,to)) };
                let source = hit.actor.filter(|&a| a != i && a < 20).unwrap_or(hit.target);
                let mut axis = (origin-field.point(source)).normalize_or_zero();
                if axis == Vec2::ZERO {
                    axis = vec2(0.8,0.6)*if direction == 0 { 1.0 } else { -1.0 };
                }
                let inset = unit.actor.as_ref().and_then(|a| self.textures.actor(a.pack,
                    &a.animation.clips[a.clip],a.player.index,WorldPoint { x:0.0,y:0.0 }))
                    .map_or(Vec2::ZERO,|s| vec2(s.size.x*0.5,s.size.y*s.anchor.y));
                let flight = &mut timing.flight[i];
                if !flight.positions.is_empty() { continue; }
                flight.launch(origin/field.scale,axis,bounds,inset);
                flight.positions.len() as f32*TICK
            } else {
                FALL_DELAY+unit.actor.as_ref().map_or(0.8,|actor| {
                    let clip = &actor.animation.clips[clip_index(actor,direction,10)];
                    clip.frames.len() as f32*frame_step(clip)
                })
            };
            timing.falling[i] = true;
            fall_duration = fall_duration.max(duration);
        }
        for (i,unit) in self.units.iter().enumerate() {
            let Some(actor) = unit.as_ref().and_then(|u| u.actor.as_ref()) else { continue };
            let direction = match event.destination(i).or_else(|| event.approach_target(i)) {
                Some(to) if to != i => field.facing(i,to),
                _ if event.ranged() && event.acts(i) => event.results().iter()
                    .find(|h| h.actor == Some(i) && h.target < 20)
                    .map_or(if i/10 == self.display_me/10 { 0 } else { 4 },|h| field.facing(i,h.target)),
                _ if i/10 == self.display_me/10 => 0,
                _ => 4,
            };
            timing.facing[i] = direction;
            if let Some(to) = event.approach_target(i) {
                let offset = field.approach(i,to);
                let run_time = |delta: Vec2| (delta.length()/field.scale/8.0).ceil()*TICK;
                let combo = matches!(event,Event::Skill { id:0..=99,.. });
                timing.at_target[i] = exchange.is_some_and(|(_,_,counter,_)| counter) || event.connected_strike(i,false);
                if combo && timing.at_target[i] && let Some(prev) = self.motion.held[i] {
                    timing.run_from[i] = field.approach(i,prev);
                    timing.runs[i] = run_time(offset-timing.run_from[i]);
                } else if !timing.at_target[i] {
                    timing.runs[i] = run_time(offset);
                }
                if event.connected_strike(i,true) {
                    if combo { timing.held[i] = Some(to); }
                } else if !exchange.is_some_and(|(_,_,_,more)| more || timing.falling[i]) {
                    timing.returns[i] = run_time(offset);
                }
                timing.travel = timing.travel.max(timing.runs[i]);
            }
            if event.acts(i) {
                let action = attack(event,i);
                let clip = &actor.animation.clips[clip_index(actor,direction,action)];
                let frames = clip.frames.len();
                let strike = strike_frame(clip);
                let volley = matches!(event,Event::Skill { id:9500..=9599,caster,.. } if *caster == i) && event.ranged();
                let step = if volley { Volley::frame_ticks(clip) as f32*TICK } else { frame_step(clip) };
                let lead = strike as f32*step;
                timing.starts[i] = lead;
                timing.impact = timing.impact.max(lead);
                if clip.action == 5 && event.destination(i).is_some() {
                    let drain = matches!(event,Event::Skill { id,.. } if id/100 == 6);
                    for hit in event.results() {
                        if hit.actor != Some(i) || !hit.physical || hit.target >= 20 || hit.victim() == i
                            || hit.flags & 0x108 != 0 || (!drain && hit.amount.unwrap_or(0) == 0) { continue; }
                        let ticks = if hit.flags & 0x20 != 0 { RECOIL_STEPS } else { HIT_STEPS-1 };
                        timing.hit_stop[i] = timing.hit_stop[i].max(ticks as f32*TICK);
                    }
                }
                recovery = recovery.max((frames-strike) as f32*step+timing.hit_stop[i]);
            }
            if !timing.falling[i] && event.hit(i) && !event.guarded(i) {
                let clip = &actor.animation.clips[clip_index(actor,direction,8)];
                if clip.action == 8 {
                    recovery = recovery.max((clip.frames.len() as f32*scaled_step(clip,50)).max((HIT_STEPS-1) as f32*TICK));
                }
            }
        }
        timing.impact += timing.travel;
        for start in &mut timing.starts { *start = timing.impact-*start; }
        timing.release = timing.impact;
        if event.ranged() || matches!(event,Event::Skill { id,.. } if matches!(id/100,19..=30|400)) {
            timing.impacts = event.results().iter().map(|h| (h.victim(),timing.release)).collect();
        }
        if event.piercing() {
            let hits = event.results();
            timing.impact += TICK;
            timing.impacts = vec![(hits[0].victim(),timing.release),(hits[1].victim(),timing.impact)];
        }
        let slots = match event {
            Event::Pet(i,pet) if *i < 20 => {
                let slot = i/10*10+(i+5)%10;
                if pet.is_none() { timing.withdrawing = Some(slot); }
                vec![slot]
            }
            Event::Skill { visual,.. } => visual.summons.iter().map(|&(slot,_)| slot).collect(),
            _ => Vec::new(),
        };
        if !slots.is_empty() {
            let (image,sound) = if timing.withdrawing.is_some() { (0x1ae11,205) } else {
                for &slot in &slots { timing.summoning[slot] = true; }
                (0x1ae10,204)
            };
            timing.deferred.push(sound);
            timing.fall_end = timing.impact+SUMMON_TIME;
            if let Some(burst) = Burst::load(resources,image,slots,timing.impact) {
                timing.bursts.push(burst);
            }
        }
        if let Event::Skill { id,caster,.. } = event && *caster < 20 && id/100 == 2002 {
            let level = skill_level(*id);
            let image = if level >= 12 { 0x1b1a8 } else { 110103-level/3 };
            if let Some(mut burst) = Burst::load(resources,image,vec![*caster],0.0) {
                let height = self.units[*caster].as_ref().and_then(|u| u.actor.as_ref())
                    .and_then(|a| self.textures.actor(a.pack,&a.animation.clips[a.clip],a.player.index,
                        WorldPoint { x:0.0,y:0.0 }))
                    .map_or(24.0,|s| (s.size.y*s.anchor.y*0.5).trunc());
                burst.displacement = Some(vec2(0.0,-height));
                timing.fall_end = timing.fall_end.max(burst.duration());
                timing.bursts.push(burst);
            }
        }
        timing.spell(event,resources,&field,self);
        let boomerang = event.ranged() && matches!(event,Event::Skill { id,visual,.. } if matches!(id/100,73|266) && visual.weapon == Some(2));
        if boomerang && let Event::Skill { caster,.. } = event && *caster < 20
            && online::actor(resources,103000).is_some() {
            let mut from = *caster;
            let mut start = timing.release;
            let returning = event.results().last().is_some_and(|h| h.target == *caster);
            let targets = event.results().iter().enumerate().filter(|(_,h)| h.target < 20 && h.victim() < 20)
                .map(|(n,h)| (h.target,Some((n,h)))).chain((!returning).then_some((*caster,None)));
            for (to,hit) in targets {
                if hit.is_none() && from == to { break; }
                let Some(mut ball) = online::actor(resources,103000) else { break };
                ball.clip = clip_index(&ball,field.facing(from,to),0);
                let distance = field.point(from).distance(field.point(to))/field.scale;
                let arrival = start+(distance/10.0).ceil().max(1.0)*TICK;
                let mut sound = 0;
                if let Some((n,hit)) = hit {
                    timing.impacts[n].1 = arrival;
                    timing.impact = arrival;
                    sound = if hit.flags & 0x100 != 0 { 210 } else if hit.flags & 8 != 0 { 0 } else { 255 };
                }
                timing.shots.push(Shot { visual:Projectile::Ball(ball),offset:0.0,start,from,to,
                    heights:vec2(24.0,24.0),arrival,sound });
                from = to;
                start = arrival;
            }
            timing.fall_end = timing.fall_end.max(start);
        } else if event.ranged() {
            let mut draw = 0u32;
            for (n,hit) in event.results().iter().enumerate() {
                if let Some(actor) = hit.actor && actor < 20 && hit.target < 20 {
                    let distance = field.point(actor).distance(field.point(hit.target))/field.scale;
                    let half_size = |i: usize| self.units[i].as_ref().and_then(|u| u.actor.as_ref())
                        .and_then(|a| self.textures.actor(a.pack,&a.animation.clips[a.clip],a.player.index,
                            WorldPoint { x:0.0,y:0.0 }))
                        .map_or(vec2(20.0,24.0),|s| s.size*0.5);
                    let source = half_size(actor);
                    let heights = vec2(source.y,half_size(hit.target).y);
                    let delta = (field.point(hit.target)-field.point(actor))/field.scale+vec2(0.0,heights.x-heights.y);
                    if let Some(item) = hit.thrown_item {
                        let arrival = timing.release+THROW_TICKS*TICK;
                        let sound = if hit.flags & 0x100 != 0 { 210 }
                            else if hit.flags & 0xe008 != 0 || hit.amount.unwrap_or(0) == 0 { 0 } else { 267 };
                        timing.shots.push(Shot { visual:Projectile::Bomb(bomb(item).0,None),offset:0.0,
                            start:timing.release,from:actor,to:hit.target,heights:vec2(source.y,0.0),arrival,sound });
                        timing.impacts[n].1 = arrival;
                        timing.impact = timing.impact.max(arrival);
                        continue;
                    }
                    if let Event::Skill { id,.. } = event && id/100 == 267 {
                        let level = skill_level(*id);
                        let image = if level >= 12 { 0x1be14 } else { 0x1be01 };
                        let start = timing.release+6.0*n as f32*TICK;
                        let ticks = ((delta.length()-20.0)/10.0).floor().max(2.0);
                        let arrival = start+(ticks-1.0)*TICK;
                        let half = (ticks*0.5).floor();
                        let angle = delta.y.atan2(delta.x);
                        for k in 0..=level.min(11)/3 {
                            let Some(ball) = online::actor(resources,image) else { break };
                            let spread = macroquad::rand::gen_range(135,225) as f32;
                            let theta = angle+spread.to_radians();
                            let visual = Projectile::Missile(ball,vec2(theta.cos(),theta.sin()),half);
                            let sound = if k != 0 || hit.flags & 8 != 0 { 0 } else if hit.flags & 0x100 != 0 { 210 } else { 255 };
                            timing.shots.push(Shot { visual,offset:20.0,start,from:actor,to:hit.target,heights,arrival,sound });
                        }
                        timing.impacts[n].1 = arrival;
                        timing.impact = timing.impact.max(arrival);
                        continue;
                    }
                    let projectile = match event {
                        Event::Skill { id,.. } if matches!(id/100,4|2005) => {
                            let (normal,high) = if id/100 == 4 { (110016,0x1b1cf) } else { (104222,111030) };
                            online::actor(resources,if skill_level(*id) >= 12 { high } else { normal }).map(|mut ball| {
                                ball.clip = clip_index(&ball,field.facing(actor,hit.target),0);
                                (Projectile::Ball(ball),20.0,255)
                            })
                        }
                        Event::Skill { id,visual,.. } if !matches!(*id,200200..=200210)
                            && (id/100 == 95 || matches!(visual.weapon,Some(1|3))) => {
                            let knife = visual.weapon == Some(1) && id/100 != 95;
                            let axis = if id/100 == 95 { field.point(hit.target)-field.point(actor) } else { delta };
                            let angle = axis.y.atan2(axis.x).to_degrees();
                            let direction = ((angle+11.25)/22.5).floor().rem_euclid(16.0) as u32;
                            let serial = if knife { 22090 } else { 22050 };
                            Some((Projectile::Weapon(serial+direction,None),source.x,if knife { 141 } else { 142 }))
                        }
                        _ => None,
                    };
                    if let Some((visual,offset,sound)) = projectile {
                        let volley = matches!(event,Event::Skill { id:9500..=9599,.. });
                        let range = if volley { distance } else { delta.length() };
                        let flight = (((range-offset-20.0)/10.0).floor()+1.0).max(1.0);
                        let (start,arrival) = if volley
                            && let Some(a) = self.units[actor].as_ref().and_then(|u| u.actor.as_ref()) {
                            let facing = field.facing(actor,hit.target);
                            let clip = &a.animation.clips[clip_index(a,facing,5)];
                            let strike = strike_frame(clip);
                            let sound = clip.frames.get(strike).filter(|f| (10000..20000).contains(&f.event))
                                .map_or(0,|f| f.sound());
                            let step = Volley::frame_ticks(clip);
                            let fire = draw+strike as u32*step;
                            let release = fire as f32*TICK;
                            if timing.volley.draws.is_empty() { timing.release = release; }
                            timing.volley.draws.push(BowDraw { start:draw as f32*TICK,facing,release,sound });
                            timing.volley.finish = (draw+clip.frames.len() as u32*step) as f32*TICK;
                            draw = fire+1;
                            (release,(fire as f32+flight)*TICK)
                        } else { (timing.release,timing.release+flight*TICK) };
                        let sound = if hit.flags & 0x100 != 0 { 210 } else if hit.flags & 8 != 0 { 0 } else { sound };
                        timing.shots.push(Shot { visual,offset,start,from:actor,to:hit.target,heights,arrival,sound });
                        timing.impacts[n].1 = arrival;
                        timing.impact = timing.impact.max(arrival);
                    } else {
                        timing.impacts[n].1 = timing.release+(distance/20.0).ceil()*TICK;
                        timing.impact = timing.impact.max(timing.impacts[n].1);
                    }
                }
            }
        }
        if let Some((_,_,true,_)) = exchange
            && let Some(hit) = event.results().first() && let Some(actor) = hit.actor {
            let image = if hit.flags & 0x1000 != 0 { 0x1ae49 } else { 0x1adb9 };
            if let Some(burst) = Burst::load(resources,image,vec![actor],0.0) {
                timing.fall_end = timing.fall_end.max(burst.duration());
                timing.bursts.push(burst);
            }
        }
        if exchange.is_some_and(|(_,_,_,more)| more)
            && event.results().first().is_some_and(|hit| hit.flags & 0x108 != 0) {
            recovery = 0.26;
        }
        if !timing.volley.draws.is_empty() {
            for i in 0..20 {
                if !timing.falling[i] { continue; }
                let tick = (timing.hit_time(i)/TICK).round() as u32;
                timing.volley.slow.push(tick..tick+RECOIL_STEPS as u32);
            }
            for (n,hit) in event.results().iter().enumerate() {
                if hit.flags & 0x128 == 0 && hit.amount.unwrap_or(0) > 0 {
                    timing.fall_end = timing.fall_end.max(timing.result_time(n)+VOLLEY_REACTION);
                }
            }
        }
        timing.hit_effects(event,resources,self);
        timing.fall_end = timing.fall_end.max(timing.impact+fall_duration);
        let minimum = if matches!(event,Event::Skill { .. } | Event::Combination { .. }) { 0.0 } else { 0.6 };
        timing.end = (timing.impact+recovery.max(0.16)).max(minimum).max(timing.volley.finish);
        self.motion = timing;
    }

    pub(super) fn finish_motion(&mut self, dt: f32, effects: &mut Effects) {
        if self.motion.ride.take().is_some() { effects.trigger(462); }
        for mut burst in self.motion.bursts.drain(..) {
            if let Some(path) = &burst.path && burst.start+path.points.len() as f32*TICK > self.elapsed {
                burst.start -= self.elapsed-dt;
                self.lingering.push(burst);
            }
        }
        for (i,slot) in self.units.iter_mut().enumerate() {
            if self.motion.escape_pet == Some(i) || !self.motion.flight[i].positions.is_empty() {
                *slot = None;
                if self.target == Some(i) { self.target = None; }
            }
        }
    }

    pub(super) fn animate_units(&mut self, resources: &mut Resources, dt: f32, effects: &mut Effects) {
        let event = self.playing.as_ref().map(|r| &r.event);
        self.lingering.retain_mut(|burst| {
            burst.start -= dt;
            burst.tick(0.0,&mut self.textures,resources,effects);
            burst.visible
        });
        if event.is_some() && dt > 0.0 {
            if let Some(quake) = &mut self.motion.quake {
                quake.tick(self.elapsed-self.motion.release,&mut self.textures,resources,effects);
            }
            if let Some(ride) = &mut self.motion.ride {
                if !self.motion.launched {
                    effects.trigger(465);
                    self.motion.launched = true;
                }
                let field = Field::new(self.display_me);
                let (from,to) = if ride.separating { (ride.rider,ride.pet) } else { (ride.pet,ride.rider) };
                let moving = ride.positions(&field,self.elapsed)[1].distance(field.point(to)) > 0.5;
                for (index,actor) in ride.actors.iter_mut().enumerate() {
                    let action = if index == 0 { 11 } else if moving { 3 } else { 0 };
                    let direction = if index == 1 && moving { field.facing(from,to) }
                        else if ride.rider/10 == self.display_me/10 { 0 } else { 4 };
                    actor.clip = clip_index(actor,direction,action);
                    let clip = &actor.animation.clips[actor.clip];
                    let frame = (self.elapsed/frame_step(clip)) as usize;
                    actor.player.index = if index == 0 { frame.min(clip.frames.len()-1) } else { frame%clip.frames.len() };
                    self.textures.prepare_entity((actor.pack,clip.frames[actor.player.index].row as u64),clip.palette,resources);
                }
            }
            if !self.motion.shots.is_empty() && self.elapsed >= self.motion.release {
                if !self.motion.launched {
                    if let Some(Event::Skill { id,.. }) = event {
                        match id/100 { 4 => effects.trigger(254), 2005 => effects.trigger(268), _ => {} }
                    }
                    self.motion.launched = true;
                }
                for draw in &mut self.motion.volley.draws {
                    if self.elapsed >= draw.release && draw.sound != 0 {
                        effects.trigger(std::mem::take(&mut draw.sound));
                    }
                }
                for shot in &mut self.motion.shots {
                    if self.elapsed < shot.start { continue; }
                    if self.elapsed >= shot.arrival {
                        if shot.sound != 0 { effects.trigger(std::mem::take(&mut shot.sound)); }
                        continue;
                    }
                    let bomb = matches!(shot.visual,Projectile::Bomb(..));
                    let ball = match &mut shot.visual {
                        Projectile::Ball(ball) => ball,
                        Projectile::Missile(ball,..) => {
                            let direction = ((self.elapsed-shot.start)/TICK) as u16%8;
                            ball.clip = clip_index(ball,direction,0);
                            ball
                        }
                        Projectile::Weapon(serial,key) | Projectile::Bomb(serial,key) => {
                            if key.is_none() {
                                let picture = resources.picture_by_serial(*serial).ok().flatten()
                                    .or_else(|| if bomb { resources.picture_by_serial(26220).ok().flatten() } else { None });
                                if let Some(picture) = picture {
                                    *key = Some(picture.key);
                                    self.textures.prepare_icon(picture.key,resources);
                                }
                            }
                            continue;
                        }
                    };
                    let clip = &ball.animation.clips[ball.clip];
                    let age = if ball.animation.id == 103000 { self.elapsed-self.motion.release } else { self.elapsed-shot.start };
                    ball.player.index = ((age/frame_step(clip)) as usize)%clip.frames.len();
                    self.textures.prepare_entity((ball.pack,clip.frames[ball.player.index].row as u64),clip.palette,resources);
                }
            }
            if self.motion.death_sound_at.is_some_and(|at| self.elapsed >= at) {
                self.motion.death_sound_at = None;
                effects.trigger(218);
            }
            if self.elapsed >= self.motion.impact {
                for id in self.motion.deferred.drain(..) { effects.trigger(id); }
            }
            for burst in &mut self.motion.bursts { burst.tick(self.elapsed,&mut self.textures,resources,effects); }
        }
        let volley = event.is_some() && !self.motion.volley.draws.is_empty();
        let unit_dt = if volley { self.motion.volley.delta } else { dt };
        for (i,unit) in self.units.iter_mut().enumerate() {
            let Some(unit) = unit else { continue };
            let impact = self.motion.reaction_time(i,self.elapsed);
            let falling = event.is_some() && self.motion.falling[i] && self.elapsed >= self.motion.hit_time(i);
            if falling { unit.hp = 0; unit.guarding = false; }
            let dead = unit.dead();
            if !dead {
                for (_,layer) in &mut unit.spirit_layers {
                    let clip = &layer.animation.clips[0];
                    layer.player.advance(clip,dt*clip.frame_time/frame_step(clip),true,|frame| effects.trigger(frame.sound()));
                    self.textures.prepare_entity((layer.pack,clip.frames[layer.player.index].row as u64),clip.palette,resources);
                }
            }
            let Some(actor) = &mut unit.actor else { continue };
            let mut direction = if i/10 == self.display_me/10 { 0 } else { 4 };
            let mut time = self.elapsed;
            let mut pace = 100;
            let flying = falling && !self.motion.flight[i].positions.is_empty();
            let (action,start) = match event {
                Some(e) if flying => {
                    let tick = self.motion.reaction_tick(time-impact);
                    let flight = &mut self.motion.flight[i];
                    while let Some(&(at,id)) = flight.sounds.get(flight.next_sound) {
                        if tick < at { break; }
                        effects.trigger(id);
                        flight.next_sound += 1;
                    }
                    direction = (direction+((tick+1).saturating_sub(RECOIL_STEPS)%8) as u16)%8;
                    (if e.guarded(i) { 9 } else { 8 },Some(impact))
                }
                Some(e) if self.motion.reacting(i,time) => {
                    (if e.guarded(i) { 9 } else { 8 },Some(impact))
                }
                _ if falling => (10,Some(impact+FALL_DELAY)),
                Some(Event::Escape(pos,code)) if *pos == i
                    || (self.motion.escape_pet == Some(i) && time >= self.motion.impact) => {
                    direction ^= 4;
                    if *code == 0 && time >= self.motion.impact {
                        (10,Some(self.motion.impact))
                    } else if dead {
                        (10,None)
                    } else {
                        pace = if time >= self.motion.impact { 20 } else { 100-((time/TICK) as u32).min(70) };
                        (1,None)
                    }
                }
                _ if dead => (10,None),
                Some(Event::Swap(pos)) if *pos == i || (*pos < 20 && *pos/10 == i/10 && *pos%5 == i%5) => {
                    direction = Field::new(self.display_me).facing(i,i/10*10+(i+5)%10);
                    (3,Some(0.0))
                }
                Some(e) if time >= impact && time < self.motion.end && e.acts(i) && e.hit(i)
                    && e.results().iter().any(|h| h.victim() == i && (h.flags & 0x12000 != 0 || h.target == i)) => {
                    (8,Some(impact))
                }
                Some(e) if e.acts(i) || e.destination(i).is_some()
                    || (time >= self.motion.end && self.motion.returns[i] > 0.0) => {
                    direction = self.motion.facing[i];
                    let start = self.motion.starts[i];
                    if (volley && time >= self.motion.volley.finish)
                        || time >= self.motion.end+self.motion.returns[i] {
                        direction = if i/10 == self.display_me/10 { 0 } else { 4 };
                        (0,None)
                    } else if self.motion.returns[i] > 0.0 && time >= self.motion.end {
                        direction ^= 4;
                        (3,Some(self.motion.end))
                    } else if time < self.motion.runs[i] {
                        if self.motion.run_from[i] != Vec2::ZERO && let Some(to) = e.approach_target(i) {
                            let field = Field::new(self.display_me);
                            direction = Field::direction(field.approach(i,to)-self.motion.run_from[i]);
                        }
                        (3,Some(0.0))
                    } else if !e.acts(i) || time < start { (0,None) }
                    else {
                        if let Some(draw) = self.motion.volley.draws.iter().rev().find(|d| d.start <= time) {
                            direction = draw.facing;
                            (5,Some(draw.start))
                        } else {
                            if self.motion.hit_stop[i] > 0.0 && time >= self.motion.impact {
                                time = (time-self.motion.hit_stop[i]).max(self.motion.impact);
                            }
                            (attack(e,i),Some(start))
                        }
                    }
                }
                Some(_) if volley && (time < impact || time >= impact+VOLLEY_REACTION) => {
                    (if unit.guarding { 9 } else { 0 },None)
                }
                Some(Event::Guard(pos)) if *pos == i => (9,None),
                Some(e) if e.guarded(i) => (9,None),
                Some(e) if e.hit(i) && time >= impact => (8,Some(impact)),
                _ if unit.guarding => (9,None),
                _ => (0,None),
            };
            let index = clip_index(actor,direction,action);
            let restart = start.is_some() && (start != self.motion.started[i] || index != actor.clip);
            let frozen = !dead && unit.status & 0x40 != 0 && action == 0;
            let looping = matches!(action,0|1|3) && matches!(actor.animation.clips[index].action,0|1|3)
                && actor.animation.clips[index].frames.len() > 1;
            if index != actor.clip || restart || (looping && actor.player.paused) {
                actor.clip = index;
                actor.player = Playback::default();
            }
            let clip = &actor.animation.clips[index];
            if dt > 0.0 && !frozen {
                if let Some(start) = start {
                    let step = if action == 5 && volley {
                        Volley::frame_ticks(clip) as f32*TICK
                    } else if action == 10 && matches!(event,Some(Event::Escape(_,0))) {
                        scaled_step(clip,30)
                    } else if !flying && matches!(action,8|9) && clip.action == action {
                        scaled_step(clip,50)
                    } else { frame_step(clip) };
                    let progress = if volley { ((time-start)/TICK).round()/(step/TICK).round() }
                        else { (time-start)/step };
                    let frame = if action == 5 && self.motion.hit_stop[i] > 0.0 && time == self.motion.impact {
                        progress.round() as usize
                    } else { progress.floor() as usize };
                    let last = if looping { frame%clip.frames.len() } else { frame.min(clip.frames.len()-1) };
                    let first = if restart { 0 } else if looping && last < actor.player.index {
                        for frame in &clip.frames[actor.player.index+1..] { effects.trigger(frame.sound()); }
                        0
                    } else { actor.player.index+1 };
                    for frame in clip.frames.iter().take(last+1).skip(first) {
                        if flying { continue; }
                        let strike = (10000..20000).contains(&frame.event) && event.is_some_and(|e| e.acts(i));
                        if strike && !self.motion.shots.is_empty() {
                            if !matches!(event,Some(Event::Skill { id,.. }) if matches!(id/100,4|95|2005)) { effects.trigger(frame.sound()); }
                            continue;
                        }
                        if strike && event.is_some_and(|e| e.missed(i)) { continue; }
                        if strike && time < self.motion.impact { self.motion.deferred.push(frame.sound()); }
                        else { effects.trigger(frame.sound()); }
                    }
                    actor.player.index = last;
                    if falling { actor.player.paused = true; }
                    self.motion.started[i] = Some(start);
                } else {
                    actor.player.advance(clip,unit_dt*clip.frame_time/scaled_step(clip,pace),looping,|frame| effects.trigger(frame.sound()));
                }
            }
            self.textures.prepare_entity((actor.pack,clip.frames[actor.player.index].row as u64),clip.palette,resources);
        }
    }
}
