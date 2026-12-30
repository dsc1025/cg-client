use super::*;
use super::super::{messages::operations::Operations, pets::Pets, skills::Skills};
use crate::{network::{Connection, integer}, ui::{Ui, clicked}};
use std::collections::VecDeque;

mod protocol;
mod playback;
mod field;
mod motion;
mod commands;
mod panel;
use super::super::bag::Bag;
use field::Field;
use protocol::{Event, Record, Snapshot};

struct Unit {
    guarding: bool,
    spirit: Option<u32>,
    spirit_layers: Vec<(f32,Actor)>,
    name: String,
    level: u32,
    hp: u32,
    max_hp: u32,
    mp: u32,
    max_mp: u32,
    status: u32,
    _image: u32,
    _weapon: u32,
    _extra: u32,
    _head: [u32;6],
    actor: Option<Actor>,
}

impl Unit {
    fn dead(&self) -> bool { self.hp == 0 || self.status & 2 != 0 }
}

#[derive(Default,PartialEq)]
enum Phase {
    #[default]
    Closed,
    AwaitScene,
    AwaitReady,
    Input,
    Settling,
}

#[derive(Clone,Copy,PartialEq)]
enum Action { Player, Second, Pet }

enum Step {
    Scene(Box<[Option<Unit>;20]>,usize,u32,u32),
    Round(u32),
    Record(Record),
}

#[derive(Default)]
pub struct Battle {
    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) runner: Option<crate::automation::combat::Run>,
    pub active: bool,
    _category: i32,
    background_id: u32,
    background: Option<Key>,
    background_loaded: bool,
    magic: u32,
    entrance: f32,
    units: [Option<Unit>;20],
    guardians: [Option<Unit>;2],
    display_me: usize,
    display_turn: Option<u32>,
    display_flags: u32,
    textures: Textures,
    me: usize,
    flags: u32,
    masks: [u32;2],
    _extra: u32,
    mount: Option<u32>,
    pub(in crate::scene) pet_details_slot: Option<usize>,
    active_pet_slot: Option<usize>,
    ready: u32,
    turn: Option<u32>,
    submitted: Option<Action>,
    changed_position: bool,
    phase: Phase,
    target: Option<usize>,
    menu: commands::Menu,
    panel: panel::Panel,
    fever: u32,
    transformed: bool,
    queue: VecDeque<Step>,
    playing: Option<Record>,
    elapsed: f32,
    motion: motion::Timing,
    lingering: Vec<motion::Burst>,
    numbers: Vec<playback::Number>,
    finished: bool,
    settle_age: f32,
    leaving: Option<f32>,
    rewards: Vec<String>,
    drops: Vec<(String,usize)>,
    skill_rewards: Vec<(i32,i32,bool)>,
    reward_page: usize,
    settlement: Option<Vec<String>>,
    escaped: bool,
    notice: String,
}

fn hex(s: &str) -> Option<u32> { u32::from_str_radix(s,16).ok() }

impl Battle {
    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn snapshot(&self, skills: &Skills, pets: &Pets) -> cg_pipe::Value {
        if !self.active { return cg_pipe::json!({"active":false}); }
        let field = Field::new(self.display_me);
        let units = self.units.iter().enumerate().filter_map(|(i,u)| {
            let unit = u.as_ref()?;
            let pos = self.feet(&field,i);
            let animation = unit.actor.as_ref().map(|a|[a.animation.id as usize,a.clip,a.player.index]);
            Some(cg_pipe::json!({"position":i,"name":unit.name,"level":unit.level,
                "hp":unit.hp,"max_hp":unit.max_hp,"mp":unit.mp,"max_mp":unit.max_mp,
                "status":unit.status,"dead":unit.dead(),"feet":[pos.x,pos.y],"animation":animation}))
        }).collect::<Vec<_>>();
        let phase = match self.phase {
            Phase::Closed=>"closed", Phase::AwaitScene=>"await_scene", Phase::AwaitReady=>"await_ready",
            Phase::Input=>"input", Phase::Settling=>"settling",
        };
        let action = self.action().filter(|&a| !self.blocked(a)).map(|a|match a {
            Action::Player=>"player", Action::Second=>"second", Action::Pet=>"pet",
        });
        cg_pipe::json!({"active":true,"phase":phase,"turn":self.turn,"display_turn":self.display_turn,
            "me":self.me,"display_me":self.display_me,"pet_slot":self.active_pet_slot,"action":action,
            "panel":self.main_panel_visible().then(||self.panel.snapshot()),
            "menu":self.command_snapshot(skills,pets),"target":self.target,"units":units,
            "playing":self.playing.as_ref().map(|r|r.event.label()),"pending":self.queue.len(),
            "elapsed":self.elapsed,"finished":self.finished,"escaped":self.escaped,"notice":self.notice})
    }

    pub(in crate::scene) fn reset(&mut self) {
        *self = Self { fever:self.fever, ..Self::default() };
    }

    fn scene(&mut self, magic: u32, fields: &[&str], resources: &Resources, pets: &mut Pets) -> Option<()> {
        let mut units = std::array::from_fn(|_| None);
        let width = [17,12].into_iter().find(|&n| {
            if fields.is_empty() || fields.len()%n != 0 || fields.len()/n > 20 { return false; }
            let mut seen = 0u32;
            fields.chunks_exact(n).all(|f| {
                let Some(pos) = hex(f[0]).filter(|&pos| pos < 20) else { return false };
                if seen & (1 << pos) != 0 { return false; }
                seen |= 1 << pos;
                f[2..].iter().all(|field| hex(field).is_some())
            })
        })?;
        for f in fields.chunks_exact(width) {
            let pos = hex(f[0])? as usize;
            let image = hex(f[2])?;
            let mut head = [0;6];
            for (value,field) in head.iter_mut().zip(&f[11..]) { *value = hex(field)?; }
            units[pos] = Some(Unit {
                guarding: false,
                spirit: None,
                spirit_layers: Vec::new(),
                name: f[1].replace("\\z","|").replace("\\c",",").replace("\\n","\n").replace("\\y","\\"),
                level: hex(f[4])?, hp: hex(f[5])?, max_hp: hex(f[6])?, mp: hex(f[7])?,
                max_mp: hex(f[8])?, status: hex(f[9])?, _extra: hex(f[10])?,
                _image: image, _weapon: hex(f[3])?, _head: head,
                actor: online::actor(resources,image),
            });
        }
        if self.flags & 0x10040 == 0 && let Some(owner) = &units[self.me] && owner.status & 4 != 0 {
            if owner.status & 0x400 != 0 {
                pets.battle_pet_changed(None);
                self.active_pet_slot = None;
            } else if let Some(slot) = self.active_pet_slot
                && let Some(pet) = &units[self.pet_position()] && pet.status & 8 != 0 {
                pets.sync_battle_vitals(slot,pet.hp,pet.max_hp,pet.mp,pet.max_mp);
            }
        }
        self.queue.push_back(Step::Scene(Box::new(units),self.me,self.flags,magic));
        Some(())
    }

    pub fn receive(&mut self, op: &str, text: &str, resources: &Resources, pets: &mut Pets) -> Option<()> {
        if op == "MTg" {
            self.fever = integer(text.split_whitespace().next()?)?.max(0) as u32;
            return Some(());
        }
        if op == "dAgg" {
            let mut fields = text.split_whitespace();
            let category = integer(fields.next()?)?;
            let background = integer(fields.next()?)? as u32;
            self._category = category;
            if self.background_id != background {
                self.background_id = background;
                self.background_loaded = false;
            }
            return Some(());
        }
        if op == "Gn" {
            if !self.active || self.settlement.is_some() { return Some(()); }
            let mut rewards = Vec::new();
            let mut summary = Vec::new();
            let mut parts = text.split(',');
            for i in 0..4 {
                let Some(row) = parts.next() else { break };
                if row.is_empty() { continue; }
                let mut f = row.split('|');
                let slot = f.next()?.parse::<i32>().ok()?;
                let up = if f.next()? == "1" { "  升级" } else { "" };
                let exp = integer(f.next()?)?;
                let who = if i == 0 { "人物".to_owned() } else { format!("宠物 {}",slot+1) };
                rewards.push(format!("{who}  经验 +{exp}{up}"));
                if exp > 0 { summary.push(format!("{who}经验 +{exp}")); }
            }
            let mut drops: Vec<(String,usize)> = Vec::new();
            for item in parts.next().unwrap_or("").split('|') {
                if let Some((_,name)) = item.split_once("\\z") {
                    let name = name.replace("\\yc",",").replace("\\yz","|");
                    if name.is_empty() { continue; }
                    if let Some((_,count)) = drops.iter_mut().find(|(n,_)| n == &name) {
                        *count += 1;
                    } else { drops.push((name,1)); }
                }
            }
            if !drops.is_empty() {
                let items = drops.iter().map(|(name,n)| if *n == 1 { name.clone() } else { format!("{name} ×{n}") })
                    .collect::<Vec<_>>().join("、");
                summary.push(format!("获得{items}"));
            }
            self.drops = drops;
            self.skill_rewards = parts.enumerate().filter_map(|(slot,row)| {
                let (up,amount) = row.split_once('|')?;
                let amount = integer(amount)?;
                (amount > 0).then_some((slot as i32,amount,up == "1"))
            }).collect();
            self.reward_page = 0;
            self.rewards = rewards;
            self.settlement = Some(summary);
            self.finished = true;
            return Some(());
        }
        let f: Vec<_> = text.split_terminator('|').collect();
        match *f.first()? {
            "P" if !self.finished && self.phase != Phase::Settling => {
                self.phase = Phase::Closed;
                let details = self.pet_details_slot.take();
                let pos = hex(f.get(1)?)? as usize;
                if pos >= 20 { return Some(()); }
                let flags = hex(f.get(2)?)?;
                let player = hex(f.get(3)?)?;
                let (pet,extra,mount) = match f.len() {
                    4 | 5 if flags & 0x40 != 0 => (0,0,None),
                    7 => (hex(f[4])?,hex(f[5])?,Some(hex(f[6])?).filter(|&slot| slot < 5)),
                    _ => return None,
                };
                self.active = true;
                self.me = pos;
                self.flags = flags;
                self.active_pet_slot = if flags & 0x60 == 0x20 { mount.map(|i| i as usize).or(details) } else { None };
                if self.active_pet_slot.is_some() { pets.battle_pet_changed(self.active_pet_slot); }
                self.masks = [player,pet];
                self._extra = extra;
                self.mount = mount;
                if flags & 0x40 == 0 { self.phase = Phase::AwaitScene; }
                self.menu = Default::default();
                self.notice.clear();
            }
            "C" if self.active => {
                let magic = hex(f.get(1)?)?;
                if f.len() == 2 && magic == 0x20 {
                    self.phase = Phase::Settling;
                } else {
                    self.scene(magic,f.get(2..)?,resources,pets)?;
                    if self.phase == Phase::AwaitScene { self.phase = Phase::AwaitReady; }
                }
            }
            "A" if self.active => {
                let ready = hex(f.get(1)?)?;
                let turn = hex(f.get(2)?)?;
                if self.phase == Phase::AwaitReady {
                    if self.turn.is_some_and(|old| turn < old) { return Some(()); }
                    if self.turn != Some(turn) {
                        self.turn = Some(turn);
                        self.queue.push_back(Step::Round(turn));
                        self.submitted = None;
                        self.changed_position = false;
                        self.ready = 0;
                    }
                    self.phase = Phase::Input;
                }
                if self.phase == Phase::Input && self.turn == Some(turn) {
                    self.ready |= ready;
                }
            }
            "M" if self.active => {
                let records = protocol::records(&f[1..]);
                for record in &records {
                    if let Event::Pet(owner,pet) = &record.event
                        && self.flags & 0x40 == 0 && owner/10 == self.me/10 && owner%5 == self.me%5 {
                        self.active_pet_slot = pet.as_ref().map(|(slot,_)| *slot);
                        pets.battle_pet_changed(self.active_pet_slot);
                    }
                }
                if records.iter().any(|r| matches!(r.event,Event::End)) {
                    self.phase = Phase::Settling;
                } else if self.phase != Phase::Settling { self.phase = Phase::Closed; }
                self.queue.extend(records.into_iter().map(Step::Record));
            }
            "CHT" if self.active => self.queue.extend(protocol::records(&f).into_iter().map(Step::Record)),
            "BU" if self.active => self.finished = true,
            _ => {}
        }
        Some(())
    }

    pub fn returned(&mut self) {
        if self.active { self.finished = true; }
    }

    fn action(&self) -> Option<Action> {
        if self.phase != Phase::Input || self.finished || self.playing.is_some() || !self.queue.is_empty() {
            return None;
        }
        let player = self.units[self.me].as_ref()?;
        let player_ready = self.ready & (1 << self.me) != 0;
        if !player_ready && self.submitted.is_none() { return Some(Action::Player); }
        if self.submitted.is_some_and(|last| last != Action::Player) { return None; }
        let mounted = self.flags & 0x10000 != 0 && self.mount.is_some();
        if mounted {
            return (!player_ready).then_some(Action::Pet);
        }
        let companion = self.me/10*10+(self.me+5)%10;
        let has_pet = self.flags & 0x20 != 0 || self.units[companion].as_ref().is_some_and(|u| u.status & 8 != 0);
        if has_pet {
            return (player_ready && self.ready & (1 << companion) == 0).then_some(Action::Pet);
        }
        let no_pet = player.status & 0x400 != 0;
        (!player_ready && (self.flags & 0x10 == 0 || no_pet)).then_some(Action::Second)
    }

    fn blocked(&self, action: Action) -> bool {
        match action {
            Action::Player => self.flags & 4 != 0,
            Action::Second => self.flags & 0x10 != 0,
            Action::Pet => self.flags & 8 != 0,
        }
    }

    fn submit(&mut self, connection: &Connection, action: Action, command: &str) -> Result<(),String> {
        connection.send(format!("Rg {command}"))?;
        if command == "P" { self.changed_position = true; }
        self.submitted = Some(action);
        self.target = None;
        self.menu = Default::default();
        self.notice.clear();
        Ok(())
    }

    fn animate(&mut self, resources: &mut Resources, dt: f32, effects: &mut Effects, ops: &mut Operations) {
        self.advance(dt.min(0.1),resources,ops,effects);
        if self.units.iter().any(Option::is_some) { self.entrance = (self.entrance+dt).min(0.32); }
        self.textures.indexed = true;
        self.textures.begin();
        self.prepare_background(resources);
        self.animate_units(resources,dt.min(0.1),effects);
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection, skills: &Skills,
                  pets: &Pets, bag: &Bag, resources: &mut Resources, dt: f32, effects: &mut Effects,
                  ops: &mut Operations) -> Result<(),String> {
        self.animate(resources,dt,effects,ops);
        if dt <= 0.0 { return Ok(()); }
        if self.playing.is_some() {
            self.settle_age = 0.0;
            return Ok(());
        }
        if self.finished {
            self.settle_age += dt.min(0.1);
            if self.settle_age < 0.36 || !self.queue.is_empty() { return Ok(()); }
            #[cfg(all(windows, feature = "automation"))]
            let mut confirmation = FrameInput::default();
            #[cfg(all(windows, feature = "automation"))]
            let input = if let Some(mut run) = self.runner.take() {
                let leave = run.return_to_map && !run.expired();
                run.observe(self.combat_stats());
                run.finish("battle ended");
                if leave {
                    confirmation.keys_pressed.insert(KeyCode::Enter);
                    &confirmation
                } else { input }
            } else { input };
            if let Some(age) = &mut self.leaving {
                *age += dt.min(0.1);
                if *age < 0.16 { return Ok(()); }
                connection.send("eL".into())?;
                let mut text = if self.escaped { "逃跑成功".to_owned() } else { "战斗结束".to_owned() };
                for part in self.settlement.iter().flatten() {
                    text.push_str("，");
                    text.push_str(part);
                }
                ops.action(format!("{text}。"),GOLD);
                self.reset();
            } else if self.result_input(input) {
                self.leaving = Some(0.0);
                effects.trigger(57);
            }
            return Ok(());
        }
        let Some(action) = self.action() else { return Ok(()) };
        let pet = action == Action::Pet;
        let pass = if pet { "W|FF" } else { "N" };
        if self.blocked(action) {
            #[cfg(all(windows, feature = "automation"))]
            if let Some(run) = self.runner.take() { run.finish("actor blocked"); }
            return self.submit(connection,action,pass);
        }
        #[cfg(all(windows, feature = "automation"))]
        let auto_input = self.automatic_input(action,skills,pets);
        #[cfg(all(windows, feature = "automation"))]
        let input = auto_input.as_ref().unwrap_or(input);
        let before = self.menu.navigation();
        self.command_input(input,connection,action,skills,pets,bag,resources,dt)?;
        #[cfg(all(windows, feature = "automation"))]
        if self.submitted == Some(action) {
            if let Some(mut run) = self.runner.take() {
                if run.submitted() { run.finish("submitted"); }
                else { self.runner = Some(run); }
            }
        }
        let after = self.menu.navigation();
        if self.submitted == Some(action) {
            effects.trigger(57);
        } else if before != after && (input.left.pressed || input.right.pressed || input.keys_pressed.contains(&KeyCode::Escape)) {
            effects.trigger(if input.right.pressed || input.keys_pressed.contains(&KeyCode::Escape) { 57 } else { 51 });
        }
        Ok(())
    }

    pub fn draw(&self, ui: &Ui, skills: &Skills, pets: &Pets, bag: &Bag, daylight: &Daylight) {
        self.draw_field(ui,daylight);
        let _text = ui.text_layer();
        let bottom = screen_height();
        if !self.finished || self.playing.is_some() { self.draw_status(ui); }
        if let Some(record) = &self.playing { panel::message(ui,record.event.label(),bottom-42.0); }
        else if self.finished {
            if self.settle_age >= 0.32 && self.queue.is_empty() {
                ui.flush_text();
                self.draw_result(ui,skills);
                if let Some(age) = self.leaving {
                    ui.flush_text();
                    draw_rectangle(0.0,0.0,screen_width(),screen_height(),Color::new(0.0,0.0,0.0,(age/0.16).min(1.0)));
                }
            }
        } else if let Some(action) = self.action().filter(|&action| !self.blocked(action)) {
            self.draw_commands(ui,action,skills,pets,bag);
        } else {
            let message = match self.phase {
                Phase::AwaitScene | Phase::AwaitReady => "等待战斗开始",
                Phase::Input if self.action().is_some() => "跳过本次行动",
                Phase::Input => "等待其他玩家输入指令",
                Phase::Closed => "等待回合结束",
                Phase::Settling => "等待战斗结算",
            };
            panel::message(ui,message,bottom-42.0);
        }
    }
}
