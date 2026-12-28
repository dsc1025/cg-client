use super::*;
use cg_core::resources::animation::Clip;

const TICK: f32 = 0.016;
const ESCAPE_WINDUP: f32 = 120.0*TICK;
const ESCAPE_STEP: f32 = 6.0;
const ESCAPE_DISTANCE: f32 = 300.0*std::f32::consts::SQRT_2;
const HIT_STEPS: usize = 14;
const RECOIL_STEPS: usize = HIT_STEPS*2-1;
const FALL_DELAY: f32 = (HIT_STEPS+54-1) as f32*TICK;

fn frame_step(clip: &Clip) -> f32 { scaled_step(clip,100) }

fn scaled_step(clip: &Clip, percent: u32) -> f32 {
    let n = clip.frames.len() as u32;
    let ms = (clip.frame_time*n as f32*1000.0).round() as u32;
    ((ms/(16*n)*percent/100).max(1)+1) as f32*TICK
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

pub(super) struct Burst {
    pub actor: Actor,
    pub targets: Vec<usize>,
    start: f32,
    next: usize,
    pub visible: bool,
}

impl Burst {
    fn load(resources: &Resources, id: u32, targets: Vec<usize>, start: f32) -> Option<Self> {
        if targets.is_empty() { return None; }
        let actor = online::actor(resources,id)?;
        if actor.animation.clips.first()?.frames.is_empty() { return None; }
        Some(Self { actor,targets,start,next:0,visible:false })
    }

    fn duration(&self) -> f32 {
        let clip = &self.actor.animation.clips[0];
        clip.frames.len() as f32*frame_step(clip)
    }

    fn tick(&mut self, time: f32, textures: &mut Textures, resources: &mut Resources, effects: &mut Effects) {
        if time < self.start { return; }
        let clip = &self.actor.animation.clips[0];
        let index = ((time-self.start)/frame_step(clip)) as usize;
        for frame in clip.frames.iter().take(index+1).skip(self.next) { effects.trigger(frame.sound()); }
        self.next = index+1;
        self.visible = index < clip.frames.len();
        if self.visible {
            self.actor.player.index = index;
            textures.prepare_entity((self.actor.pack,clip.frames[index].row as u64),clip.palette,resources);
        }
    }
}

pub(super) struct Shot {
    pub actor: Actor,
    from: usize,
    to: usize,
    heights: Vec2,
    victim: usize,
    pub(super) arrival: f32,
    sound: u16,
}

impl Shot {
    pub(super) fn position(&self, field: &Field, elapsed: f32, release: f32) -> Option<Vec2> {
        if elapsed < release || elapsed >= self.arrival { return None; }
        let start = field.point(self.from)-vec2(0.0,self.heights.x*field.scale);
        let delta = field.point(self.to)-vec2(0.0,self.heights.y*field.scale)-start;
        let distance = (20.0+10.0*((elapsed-release)/TICK).floor())*field.scale;
        Some(start+delta.normalize_or_zero()*distance)
    }
}

#[derive(Default)]
pub(super) struct Timing {
    pub bursts: Vec<Burst>,
    pub release: f32,
    pub shots: Vec<Shot>,
    pub(super) processed: Option<f32>,
    launched: bool,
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
    runs: [f32;20],
    returns: [f32;20],
    at_target: [bool;20],
    fall_end: f32,
}

impl Timing {
    pub(super) fn hit_time(&self, i: usize) -> f32 {
        self.shots.iter().find(|s| s.victim == i).map_or(self.impact,|s| s.arrival)
    }

    pub(super) fn advance_time(&self, time: f32, dt: f32) -> f32 {
        if !self.falling.contains(&true) { return time+dt; }
        let impact = self.shots.iter().filter(|s| self.falling[s.victim])
            .map(|s| s.arrival).fold(self.impact,f32::min);
        let end = impact+RECOIL_STEPS as f32*TICK;
        if time+dt <= impact || time >= end { return time+dt; }
        let start = time.max(impact);
        let remaining = dt-(start-time);
        let slow = remaining.min((end-start)*4.0);
        start+slow*0.25+(remaining-slow)
    }

    pub(super) fn recoil(&self, i: usize, since: f32) -> Option<f32> {
        let steps = if self.falling[i] { RECOIL_STEPS } else { HIT_STEPS-1 };
        if !(0.0..steps as f32*TICK).contains(&since) { return None; }
        Some(if (since/TICK) as usize%2 == 0 { 5.0 } else { -5.0 })
    }

    pub(super) fn reacting(&self, i: usize, time: f32) -> bool {
        self.falling[i] && (self.hit_time(i)..self.hit_time(i)+FALL_DELAY).contains(&time)
    }

    pub(super) fn duration(&self) -> f32 {
        let back = self.returns.iter().copied().fold(0.0_f32,f32::max);
        (self.end+back).max(self.fall_end)
    }

    fn spell(&mut self, event: &Event, resources: &Resources) {
        let Event::Skill { id,caster,visual,.. } = event else { return };
        if *caster >= 20 || visual.animation.is_none() || visual.effect.is_some() { return; }
        let group = id/100;
        let rank = id%100;
        let level = rank % (if rank >= 50 { 50 } else { 30 });
        let tier = 3-level.min(11)/3;
        let (cast,high) = match group {
            19..=31 | 86 | 97 => (110052,0x1b199),
            61..=66 | 68 | 83 => (110081,0x1b1a6),
            32..=60 | 67 | 88 | 98..=104 => (110056,0x1b1aa),
            12 => (110180,0x1b1a9),
            _ => return,
        };
        let cast = if level >= 12 { high } else { cast+tier };
        if let Some(burst) = Burst::load(resources,cast,vec![*caster],0.0) {
            self.release = self.release.max(burst.duration());
            self.bursts.push(burst);
        }
        self.impact = self.release;
        let (base,stride,high) = match group {
            19|23|27 => (110032,3,0x1b19a),
            20|24|28 => (110020,3,0x1b19d),
            21|25|29 => (110140,3,0x1b1a0),
            22|26|30 => (110044,1,0x1b1a3),
            31 => (110063,1,0x1b1a4),
            32..=49 => (0x1adf7,1,0x1b1d7),
            61..=63 | 83 => (0x1ae05,1,0x1ae05),
            67 => (0x1ae4d,0,0x1ae4d),
            _ => return,
        };
        let mut targets = Vec::new();
        for hit in event.results() {
            if hit.target < 20 && !targets.contains(&hit.target) { targets.push(hit.target); }
        }
        let image = if level >= 12 { high } else { base+stride*tier };
        if !targets.is_empty() && matches!(group,19|23|27) {
            self.deferred.push(262);
            match image {
                110032..=110034 => self.deferred.extend([263,132]),
                110035..=110037 => self.deferred.push(263),
                110038..=110040 => self.deferred.push(132),
                _ => self.deferred.push(131),
            }
        }
        if let Some(burst) = Burst::load(resources,image,targets,self.release) {
            let clip = &burst.actor.animation.clips[0];
            let strike = clip.frames.iter().position(|f| (10000..20000).contains(&f.event)).unwrap_or(clip.frames.len()/2);
            self.impact += strike as f32*frame_step(clip);
            self.fall_end = self.release+burst.duration();
            self.bursts.push(burst);
        }
    }

    fn hit_effects(&mut self, event: &Event, resources: &Resources) {
        for hit in event.results() {
            if hit.target >= 20 || hit.victim() >= 20 { continue; }
            let shield = match hit.flags & 0x7e000 {
                0x2000 => Some(0x1ae1d), 0x4000 => Some(0x1ae25), 0x8000 => Some(0x1ae2d),
                0x10000 => Some(0x1ae21), 0x20000 => Some(0x1ae29), 0x40000 => Some(0x1ae31),
                _ => None,
            };
            if let Some(id) = shield {
                if let Some(burst) = Burst::load(resources,id,vec![hit.target],self.hit_time(hit.victim())) {
                    self.fall_end = self.fall_end.max(self.impact+burst.duration());
                    self.bursts.push(burst);
                }
                if hit.victim() == hit.target { continue; }
            }
            if !hit.physical { continue; }
            if hit.flags & 0x100 != 0 && self.shots.is_empty() { self.deferred.push(210); }
            if hit.flags & 0x108 != 0 { continue; }
            if hit.amount.is_some_and(|n| n > 0) && shield.is_none() && matches!(event,Event::Skill { id,.. }
                if matches!(id/100,0|1|3|5|6|75..=81|84|85|87)) {
                self.deferred.push(143);
            }
            let i = hit.victim();
            let effect = if hit.flags & 4 != 0 { 110000 }
                else if hit.flags & 0x800 != 0 { 110099 }
                else if hit.flags & 0x400 != 0 { 110098 }
                else if let Event::Skill { id,.. } = event {
                    let high = id%100%30 >= 12;
                    match id/100 {
                        0 => if high { 0x1b1b5 } else { 0x1ae35 },
                        1 => if high { 0x1b1c7 } else { 0x1ae36 },
                        3 => if high { 0x1b1c6 } else { 0x1ae37 },
                        5 => if high { 0x1b1cc } else { 0x1ae3b },
                        6 => if high { 0x1b1ca } else { 0x1ae39 },
                        75..=80 => 0x1adfa,
                        81 => 0x1ae5e, 84 => 0x1ae5f, 85 => 0x1ae4f, 87 => 0x1ae50,
                        _ => 110001+(i as u32+hit.amount.unwrap_or(0)%3)%3,
                    }
                } else { 110001+(i%3) as u32 };
            for id in [Some(effect),(hit.flags & 2 != 0).then_some(110008)].into_iter().flatten() {
                if self.bursts.iter().any(|b| b.actor.animation.id == id && b.targets.contains(&i)) { continue; }
                if let Some(burst) = Burst::load(resources,id,vec![i],self.hit_time(i)) {
                    self.fall_end = self.fall_end.max(self.impact+burst.duration());
                    self.bursts.push(burst);
                }
            }
        }
    }

    pub(super) fn flight(&self, i: usize, time: f32) -> Option<Vec2> {
        let path = &self.flight[i].positions;
        if path.is_empty() || time < self.hit_time(i) { return None; }
        let tick = ((time-self.hit_time(i))/TICK) as usize;
        Some(path[tick.min(path.len()-1)]*vec2(screen_width(),screen_height()))
    }

    pub(super) fn escape_offset(&self, i: usize, actor: usize, time: f32) -> f32 {
        if i != actor && self.escape_pet != Some(i) { return 0.0; }
        let ticks = ((time-self.impact).max(0.0)/TICK).floor();
        (ticks*ESCAPE_STEP).min(ESCAPE_DISTANCE)*std::f32::consts::FRAC_1_SQRT_2
    }

    pub(super) fn travel(&self, i: usize, time: f32) -> f32 {
        let run = self.runs[i];
        if run > 0.0 && time < run { return time/run; }
        if self.returns[i] > 0.0 && time >= self.end {
            return (1.0-(time-self.end)/self.returns[i]).clamp(0.0,1.0);
        }
        if self.at_target[i] || run > 0.0 { 1.0 } else { 0.0 }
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

fn attack(event: &Event, i: usize) -> u16 {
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
        if !self.motion.shots.is_empty() {
            for id in [254,255,210] {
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
            for frame in &burst.actor.animation.clips[0].frames {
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
        let mut recovery = 0.0_f32;
        let mut fall_duration = 0.0_f32;
        for hit in event.results() {
            if hit.flags & 0x20 == 0 || matches!(event,Event::Item(6,..)) { continue; }
            let i = hit.victim();
            let Some(unit) = self.units.get(i).and_then(Option::as_ref) else { continue };
            if unit.dead() { continue; }
            let direction = if i/10 == self.display_me/10 { 0 } else { 4 };
            let duration = if hit.flags & 0x40 != 0 {
                let bounds = vec2(screen_width().max(1.0),screen_height().max(1.0))/field.scale;
                let origin = field.point(i)+event.destination(i).map_or(Vec2::ZERO,|to| field.approach(i,to));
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
            let direction = match event.destination(i) {
                Some(to) if to != i => field.facing(i,to),
                _ if event.ranged() && event.acts(i) => event.results().iter()
                    .find(|h| h.actor == Some(i) && h.target < 20)
                    .map_or(if i/10 == self.display_me/10 { 0 } else { 4 },|h| field.facing(i,h.target)),
                _ if i/10 == self.display_me/10 => 0,
                _ => 4,
            };
            timing.facing[i] = direction;
            if let Some(to) = event.destination(i) {
                let distance = field.approach(i,to).length()/field.scale;
                let run = (distance/8.0).ceil()*TICK;
                timing.at_target[i] = event.connected_strike(i,false);
                if !timing.at_target[i] { timing.runs[i] = run; }
                if !event.connected_strike(i,true) { timing.returns[i] = run; }
                timing.travel = timing.travel.max(timing.runs[i]);
            }
            if event.acts(i) {
                let action = attack(event,i);
                let clip = &actor.animation.clips[clip_index(actor,direction,action)];
                let frames = clip.frames.len();
                let strike = clip.frames.iter().position(|f| (10000..20000).contains(&f.event))
                    .unwrap_or(frames/2);
                let lead = strike as f32*frame_step(clip);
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
                recovery = recovery.max((frames-strike) as f32*frame_step(clip)+timing.hit_stop[i]);
            } else if !timing.falling[i] && event.hit(i) && !event.guarded(i) {
                let clip = &actor.animation.clips[clip_index(actor,direction,8)];
                if clip.action == 8 {
                    recovery = recovery.max((clip.frames.len() as f32*scaled_step(clip,50)).max((HIT_STEPS-1) as f32*TICK));
                }
            }
        }
        timing.impact += timing.travel;
        for start in &mut timing.starts { *start = timing.impact-*start; }
        timing.release = timing.impact;
        timing.spell(event,resources);
        if event.ranged() {
            for hit in event.results() {
                if let Some(actor) = hit.actor && actor < 20 && hit.target < 20 {
                    let distance = field.point(actor).distance(field.point(hit.target))/field.scale;
                    if let Event::Skill { id,.. } = event && id/100 == 4
                        && let Some(mut ball) = online::actor(resources,if id%100%50 >= 12 { 0x1b1cf } else { 110016 }) {
                        ball.clip = clip_index(&ball,field.facing(actor,hit.target),0);
                        let height = |i: usize| self.units[i].as_ref().and_then(|u| u.actor.as_ref())
                            .and_then(|a| self.textures.actor(a.pack,&a.animation.clips[a.clip],a.player.index,
                                WorldPoint { x:0.0,y:0.0 }))
                            .map_or(24.0,|s| s.size.y*0.5);
                        let heights = vec2(height(actor),height(hit.target));
                        let delta = (field.point(hit.target)-field.point(actor))/field.scale;
                        let distance = (delta+vec2(0.0,heights.x-heights.y)).length();
                        let arrival = timing.release+(((distance-40.0)/10.0).floor()+1.0).max(1.0)*TICK;
                        let sound = if hit.flags & 0x100 != 0 { 210 } else if hit.flags & 8 != 0 { 0 } else { 255 };
                        timing.shots.push(Shot { actor:ball,from:actor,to:hit.target,heights,victim:hit.victim(),arrival,sound });
                        timing.impact = timing.impact.max(arrival);
                    } else {
                        timing.impact = timing.impact.max(timing.release+(distance/20.0).ceil()*TICK);
                    }
                }
            }
        }
        timing.hit_effects(event,resources);
        timing.fall_end = timing.fall_end.max(timing.impact+fall_duration);
        let minimum = if matches!(event,Event::Skill { .. } | Event::Combination { .. }) { 0.0 } else { 0.6 };
        timing.end = (timing.impact+recovery.max(0.16)).max(minimum);
        self.motion = timing;
    }

    pub(super) fn finish_motion(&mut self) {
        for (i,slot) in self.units.iter_mut().enumerate() {
            if self.motion.escape_pet == Some(i) || !self.motion.flight[i].positions.is_empty() {
                *slot = None;
                if self.target == Some(i) { self.target = None; }
            }
        }
    }

    pub(super) fn animate_units(&mut self, resources: &mut Resources, dt: f32, effects: &mut Effects) {
        let event = self.playing.as_ref().map(|r| &r.event);
        if event.is_some() && dt > 0.0 {
            if !self.motion.shots.is_empty() && self.elapsed >= self.motion.release {
                if !self.motion.launched {
                    effects.trigger(254);
                    self.motion.launched = true;
                }
                for shot in &mut self.motion.shots {
                    if self.elapsed >= shot.arrival {
                        if shot.sound != 0 { effects.trigger(std::mem::take(&mut shot.sound)); }
                        continue;
                    }
                    let ball = &mut shot.actor;
                    let clip = &ball.animation.clips[ball.clip];
                    ball.player.index = (((self.elapsed-self.motion.release)/frame_step(clip)) as usize)%clip.frames.len();
                    self.textures.prepare_entity((ball.pack,clip.frames[ball.player.index].row as u64),clip.palette,resources);
                }
            }
            if self.elapsed >= self.motion.impact {
                for id in self.motion.deferred.drain(..) { effects.trigger(id); }
            }
            for burst in &mut self.motion.bursts { burst.tick(self.elapsed,&mut self.textures,resources,effects); }
        }
        for (i,unit) in self.units.iter_mut().enumerate() {
            let Some(unit) = unit else { continue };
            let impact = self.motion.hit_time(i);
            let falling = event.is_some() && self.motion.falling[i] && self.elapsed >= impact;
            if falling { unit.hp = 0; unit.guarding = false; }
            let dead = unit.dead();
            let Some(actor) = &mut unit.actor else { continue };
            let mut direction = if i/10 == self.display_me/10 { 0 } else { 4 };
            let mut time = self.elapsed;
            let mut pace = 100;
            let flying = falling && !self.motion.flight[i].positions.is_empty();
            let (action,start) = match event {
                Some(e) if flying => {
                    let tick = ((time-impact)/TICK) as usize;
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
                Some(e) if e.acts(i) || e.destination(i).is_some() => {
                    direction = self.motion.facing[i];
                    let start = self.motion.starts[i];
                    if time >= self.motion.end+self.motion.returns[i] {
                        direction = if i/10 == self.display_me/10 { 0 } else { 4 };
                        (0,None)
                    } else if self.motion.returns[i] > 0.0 && time >= self.motion.end {
                        direction ^= 4;
                        (3,Some(self.motion.end))
                    } else if time < self.motion.runs[i] {
                        (3,Some(0.0))
                    } else if !e.acts(i) || time < start { (0,None) }
                    else {
                        if self.motion.hit_stop[i] > 0.0 && time >= self.motion.impact {
                            time = (time-self.motion.hit_stop[i]).max(self.motion.impact);
                        }
                        (attack(e,i),Some(start))
                    }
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
                    let step = if action == 10 && matches!(event,Some(Event::Escape(_,0))) {
                        scaled_step(clip,30)
                    } else if !flying && matches!(action,8|9) && clip.action == action {
                        scaled_step(clip,50)
                    } else { frame_step(clip) };
                    let progress = (time-start)/step;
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
                        if strike && (!self.motion.shots.is_empty() || event.is_some_and(|e| e.missed(i))) { continue; }
                        if strike && time < self.motion.impact { self.motion.deferred.push(frame.sound()); }
                        else { effects.trigger(frame.sound()); }
                    }
                    actor.player.index = last;
                    if falling { actor.player.paused = true; }
                    self.motion.started[i] = Some(start);
                } else {
                    actor.player.advance(clip,dt*clip.frame_time/scaled_step(clip,pace),looping,|frame| effects.trigger(frame.sound()));
                }
            }
            self.textures.prepare_entity((actor.pack,clip.frames[actor.player.index].row as u64),clip.palette,resources);
        }
    }
}
