use super::*;
use super::super::{pets::Pets, skills::Skills};
use crate::{network::{Connection, integer}, ui::{Ui, clicked}};
use std::collections::VecDeque;

struct Unit {
    name: String,
    level: u32,
    hp: u32,
    max_hp: u32,
    mp: u32,
    actor: Option<Actor>,
}

#[derive(Default)]
pub struct Battle {
    pub active: bool,
    units: [Option<Unit>;20],
    next_units: Option<[Option<Unit>;20]>,
    textures: Textures,
    me: usize,
    flags: u32,
    masks: [u32;2],
    ready: u32,
    turn: u32,
    sent: usize,
    waiting: bool,
    accepting: bool,
    target: Option<usize>,
    choice: usize,
    motions: VecDeque<(usize,Option<usize>)>,
    elapsed: f32,
    finished: bool,
    rewards: Vec<String>,
    settlement: Option<Vec<String>>,
    escaped: bool,
    notice: String,
}

fn hex(s: &str) -> Option<u32> { u32::from_str_radix(s,16).ok() }

fn point(pos: usize, side: usize) -> Vec2 {
    let own = pos/10 == side;
    let sign = if own { 1.0 } else { -1.0 };
    let col = (pos%5) as f32-2.0;
    let depth = if pos%10 >= 5 { 0.14 } else { 0.31 };
    let height = screen_height()-130.0;
    vec2(screen_width()*(0.5+sign*(depth+col*0.064)),
         50.0+height*(0.50+sign*(depth*0.57-col*0.10)))
}

fn button(i: usize) -> Rect {
    let w = (screen_width()/5.0).min(155.0);
    Rect::new((screen_width()-w*5.0)*0.5+i as f32*w+2.0,screen_height()-49.0,w-4.0,40.0)
}

fn cycle(right: bool) -> Rect {
    Rect::new(screen_width()*0.5+if right { 159.0 } else { -199.0 },screen_height()-91.0,40.0,32.0)
}

impl Battle {
    fn scene(&mut self, fields: &[&str], resources: &Resources) -> Option<()> {
        let mut units = std::array::from_fn(|_| None);
        let width = [17,12].into_iter().find(|&n| fields.len()%n == 0 &&
            fields.chunks_exact(n).all(|f| hex(f[0]).is_some_and(|i| i<20)))?;
        for f in fields.chunks_exact(width) {
            let pos = hex(f[0])? as usize;
            let image = hex(f[2])?;
            if units[pos].is_some() { return None; }
            units[pos] = Some(Unit {
                name: f[1].replace("\\z","|").replace("\\c",",").replace("\\y","\\"),
                level: hex(f[4])?, hp: hex(f[5])?, max_hp: hex(f[6])?, mp: hex(f[7])?,
                actor: online::actor(resources,image),
            });
        }
        self.next_units = Some(units);
        Some(())
    }

    fn show_scene(&mut self) {
        let Some(units) = self.next_units.take() else { return };
        self.units = units;
        self.target = self.units.iter().enumerate().position(|(i,u)|
            i/10 != self.me/10 && u.as_ref().is_some_and(|unit| unit.hp > 0));
    }

    pub fn receive(&mut self, op: &str, text: &str, resources: &Resources) -> Option<()> {
        if op == "Gn" {
            if !self.active || self.settlement.is_some() { return Some(()); }
            self.finished = true;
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
                    rewards.push(format!("获得  {name}"));
                    if let Some((_,count)) = drops.iter_mut().find(|(n,_)| n == &name) {
                        *count += 1;
                    } else { drops.push((name,1)); }
                }
            }
            if !drops.is_empty() {
                let items = drops.into_iter().map(|(name,n)| if n == 1 { name } else { format!("{name} ×{n}") })
                    .collect::<Vec<_>>().join("、");
                summary.push(format!("获得{items}"));
            }
            self.rewards = rewards;
            self.settlement = Some(summary);
            return Some(());
        }
        let f: Vec<_> = text.split_terminator('|').collect();
        match *f.first()? {
            "P" => {
                let pos = hex(f.get(1)?)? as usize;
                if pos >= 20 { return Some(()); }
                let flags = hex(f.get(2)?)?;
                let masks = [hex(f.get(3)?)?,f.get(4).and_then(|v| hex(v)).unwrap_or(0)];
                self.active = true;
                self.me = pos;
                self.flags = flags;
                self.masks = masks;
                self.ready = 0;
                self.sent = 0;
                self.waiting = false;
                self.accepting = true;
                self.choice = 0;
                self.notice.clear();
            }
            "C" if self.active => {
                if text == "C|20" { self.accepting = false; }
                else {
                    self.scene(f.get(2..)?,resources)?;
                    self.turn += 1;
                }
            }
            "A" if self.active => {
                self.ready = hex(f.get(1)?)?;
                self.waiting = false;
            }
            "M" if self.active => {
                self.accepting = false;
                self.waiting = false;
                self.escaped |= f.windows(3).any(|part| part[0] == "ESC"
                    && part[1].strip_prefix('e').and_then(hex) == Some(self.me as u32)
                    && part[2].strip_prefix('f').and_then(hex).is_some_and(|code| code != 0));
                let mut attacker = None;
                for field in f.iter().skip(1) {
                    if *field == "FF" { attacker = None; }
                    if let Some(a) = field.strip_prefix('a').and_then(hex).filter(|v| *v<20) {
                        attacker = Some(a as usize);
                    }
                    if let Some(d) = field.strip_prefix('d').and_then(hex).filter(|v| *v<20) {
                        if let Some(a) = attacker {
                            self.motions.push_back((a,Some(d as usize)));
                        }
                    }
                    if let Some(e) = field.strip_prefix('e').and_then(hex).filter(|v| *v<20) {
                        if f.contains(&"ESC") { self.motions.push_back((e as usize,None)); }
                    }
                }
            }
            "BU" if self.active => self.finished = true,
            _ => {}
        }
        Some(())
    }

    pub fn returned(&mut self) {
        if self.active { self.finished = true; }
    }

    fn pet_turn(&self) -> bool {
        self.flags & 0x10000 == 0 && self.flags & 8 == 0 &&
            (self.flags & 4 != 0 || self.ready & (1 << self.me) != 0 || self.sent > 0)
    }

    fn can_act(&self) -> bool {
        if !self.accepting || self.waiting || self.finished || !self.motions.is_empty() { return false; }
        if self.pet_turn() {
            let companion = self.me/10*10+(self.me+5)%10;
            self.ready & (1 << companion) == 0 && self.sent < if self.flags & 4 != 0 { 1 } else { 2 }
        } else {
            let mounted = self.flags & 0x10000 != 0;
            (mounted || self.flags & 4 == 0) && self.ready & (1 << self.me) == 0 &&
                self.sent < if mounted || self.flags & 0x10 == 0 { 2 } else { 1 }
        }
    }

    fn choices(&self, skills: &Skills, pets: &Pets) -> Vec<(String,String,u32)> {
        if !self.pet_turn() { return skills.battle_choices(self.masks[0]); }
        pets.battle_skills().iter().filter_map(|skill| {
            (self.masks[1] & (1 << skill.slot) != 0).then(||
                (format!("{}  MP {}",skill.name,skill.cost),format!("W|{:X}",skill.slot),skill.flags))
        }).collect()
    }

    fn animate(&mut self, resources: &mut Resources, dt: f32, effects: &mut Effects) {
        self.elapsed += dt.min(0.1);
        if self.motions.is_empty() { self.elapsed = 0.0; }
        else if self.elapsed >= 0.42 {
            self.motions.pop_front();
            self.elapsed = 0.0;
        }
        if self.motions.is_empty() { self.show_scene(); }
        self.textures.indexed = true;
        self.textures.begin();
        for (i,unit) in self.units.iter_mut().enumerate() {
            let Some(unit) = unit else { continue };
            let Some(actor) = &mut unit.actor else { continue };
            let action = match self.motions.front() {
                Some((a,_)) if *a == i => 5,
                Some((_,Some(d))) if *d == i && self.elapsed > 0.15 => 4,
                _ => 0,
            };
            let direction = if i/10 == self.me/10 { 0 } else { 4 };
            let clips = &actor.animation.clips;
            let clip = clips.iter().position(|c| c.direction==direction && c.action==action)
                .or_else(|| clips.iter().position(|c| c.direction==direction && c.action==0)).unwrap_or(0);
            if clip != actor.clip { actor.clip = clip; actor.player = Playback::default(); }
            actor.player.advance(&clips[clip],dt.min(0.1),true,|frame| effects.trigger(frame.sound()));
            self.textures.prepare_actor(actor.pack,&clips[clip],actor.player.index,resources);
        }
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection, skills: &Skills,
                  pets: &Pets, resources: &mut Resources, dt: f32, effects: &mut Effects,
                  ops: &mut super::super::messages::operations::Operations) -> Result<(),String> {
        self.animate(resources,dt,effects);
        if !self.motions.is_empty() { return Ok(()); }
        if self.finished {
            if clicked(input,button(2)) || input.keys_pressed.contains(&KeyCode::Enter) {
                connection.send("eL".into())?;
                let mut text = if self.escaped { "逃跑成功".to_owned() } else { "战斗结束".to_owned() };
                for part in self.settlement.iter().flatten() {
                    text.push_str("，");
                    text.push_str(part);
                }
                ops.action(format!("{text}。"),GOLD);
                *self = Self::default();
            }
            return Ok(());
        }
        if !self.can_act() { return Ok(()); }
        if input.left.pressed && input.position.1 < screen_height()-100.0 {
            let mouse = Vec2::from(input.position);
            self.target = self.units.iter().enumerate().filter(|(_,u)| u.is_some())
                .map(|(i,_)| (i,(point(i,self.me/10)-vec2(0.0,22.0)).distance(mouse)))
                .filter(|(_,d)| *d<62.0).min_by(|a,b| a.1.total_cmp(&b.1)).map(|(i,_)| i);
        }
        let choices = self.choices(skills,pets);
        if !choices.is_empty() {
            if clicked(input,cycle(false)) { self.choice = (self.choice+choices.len()-1)%choices.len(); }
            if clicked(input,cycle(true)) { self.choice = (self.choice+1)%choices.len(); }
        }
        let pet = self.pet_turn();
        let Some(i) = (0..5).find(|&i| clicked(input,button(i))) else { return Ok(()) };
        self.notice.clear();
        let command = match i {
            0 if !pet => {
                let Some(t) = self.target.filter(|t| *t/10 != self.me/10) else {
                    self.notice = "请选择敌方目标".into();
                    return Ok(());
                };
                format!("H|{t:X}")
            }
            1 if !pet => "G".into(),
            2 => {
                let Some((_,cmd,flags)) = choices.get(self.choice) else { return Ok(()) };
                let Some(t) = self.target else { self.notice = "请选择目标".into(); return Ok(()) };
                let target = if flags & 64 != 0 { t } else if flags & 128 != 0 { t+20 }
                    else if flags & 256 != 0 { 40+t/10 } else if flags & 512 != 0 { 42 } else { t };
                format!("{cmd}|{target:X}")
            }
            3 if !pet => "E".into(),
            4 => if pet { "W|FF|FF" } else { "N" }.into(),
            _ => return Ok(()),
        };
        connection.send(format!("Rg {command}"))?;
        self.sent += 1;
        self.waiting = true;
        self.choice = 0;
        Ok(())
    }

    pub fn draw(&self, ui: &Ui, skills: &Skills, pets: &Pets, daylight: &Daylight) {
        clear_background(Color::from_rgba(17,30,43,255));
        let side = self.me/10;
        let mut sprites = Vec::new();
        for (i,unit) in self.units.iter().enumerate() {
            let Some(unit) = unit else { continue };
            let mut pos = point(i,side);
            let color = if self.target == Some(i) { GOLD } else if i/10 == side { SKYBLUE } else { PINK };
            draw_ellipse(pos.x,pos.y,31.0,10.0,0.0,Color::new(0.0,0.0,0.0,0.4));
            draw_ellipse_lines(pos.x,pos.y,31.0,10.0,0.0,2.0,color);
            let hp = (unit.hp as f32/unit.max_hp.max(1) as f32).min(1.0);
            draw_rectangle(pos.x-32.0,pos.y+12.0,64.0,4.0,DARKGRAY);
            draw_rectangle(pos.x-32.0,pos.y+12.0,64.0*hp,4.0,color);
            let name: String = unit.name.chars().take(6).collect();
            ui.label(&name,pos.x-ui.width(&name,16)*0.5,pos.y+33.0,16,color);
            let mut hit = false;
            if let Some(&(a,d)) = self.motions.front() {
                if a == i {
                    let dest = d.map(|t| point(t,side)).unwrap_or(pos+vec2(0.0,80.0));
                    pos += (dest-pos)*0.72*(self.elapsed/0.42*std::f32::consts::PI).sin();
                }
                hit = d == Some(i) && self.elapsed > 0.15 && self.elapsed < 0.32;
            }
            let sprite = unit.actor.as_ref().and_then(|a| self.textures.actor(a.pack,
                &a.animation.clips[a.clip],a.player.index,WorldPoint { x:pos.x-viewport().x,y:pos.y-viewport().y }));
            if let Some(mut sprite) = sprite {
                if hit { sprite.tint = RED; }
                if unit.hp == 0 { sprite.tint.a = 0.4; }
                sprites.push(sprite);
            } else { draw_circle(pos.x,pos.y-22.0,14.0,if hit { RED } else { color }); }
        }
        daylight.draw(|| draw_sprites(&Camera::default(),viewport(),sprites));
        let target = self.target.and_then(|i| self.units[i].as_ref()).map(|u|
            format!("{}  Lv.{}   HP {}/{}   MP {}",u.name,u.level,u.hp,u.max_hp,u.mp)).unwrap_or_default();
        let _text = ui.text_layer();
        ui.center(&format!("第 {} 回合    {target}",self.turn),28.0,20,WHITE);
        let bottom = screen_height();
        if !self.motions.is_empty() { ui.center("回合行动",bottom-42.0,21,GOLD); }
        else if self.finished {
            ui.flush_text();
            let y = bottom*0.5-130.0;
            draw_rectangle(screen_width()*0.5-200.0,y,400.0,270.0,Color::from_rgba(12,21,35,248));
            ui.center("战斗结束",y+36.0,25,GOLD);
            for (i,line) in self.rewards.iter().take(8).enumerate() {
                ui.center(line,y+68.0+i as f32*26.0,18,WHITE);
            }
            ui.button(button(2),"返回地图",true);
        } else if self.can_act() {
            let pet = self.pet_turn();
            let prompt = if !self.notice.is_empty() { self.notice.as_str() }
                else if pet { "宠物行动" } else if self.sent>0 { "人物第二次行动" } else { "人物行动" };
            ui.label(prompt,12.0,bottom-69.0,18,GOLD);
            let choices = self.choices(skills,pets);
            if let Some((name,_,_)) = choices.get(self.choice) {
                ui.button(cycle(false),"<",false);
                ui.button(cycle(true),">",false);
                ui.center(name,bottom-68.0,18,SKYBLUE);
            }
            for (i,label) in ["攻击","防御","技能","逃跑","跳过"].iter().enumerate() {
                if pet && i != 2 && i != 4 || i == 2 && choices.is_empty() { continue; }
                ui.button(button(i),label,false);
            }
        } else { ui.center("等待服务器及其他成员",bottom-42.0,20,LIGHTGRAY); }
    }
}
