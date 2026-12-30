#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
use cg_core::{coords::Tile, resources::Resources};
use super::bag::Bag;
use crate::ui::{Edit, PanelLayout};
use macroquad::miniquad::window;
use macroquad::prelude::*;
use crate::ui::{WindowFrame, CONTENT_TOP, PADDING};
use crate::{input::FrameInput, network::{Connection, integer, number}, ui::{Ui, clicked}};

pub(super) struct PetSkill {
    pub id: i32,
    pub slot: usize,
    pub name: String,
    pub description: String,
    pub cost: i32,
    pub flags: u32,
}

#[derive(Default)]
struct Pet {
    name: String,
    title: String,
    values: [i32; 26],
    details: [Option<i32>; 19],
    skills: Vec<PetSkill>,
    skills_synced: bool,
    can_walk: bool,
}

impl Pet {
    fn label(&self) -> &str {
        if self.title.is_empty() { &self.name } else { &self.title }
    }

    fn apply(slot: &mut Option<Self>, mask: u32, fields: &mut std::str::SplitTerminator<'_, char>) -> Option<()> {
        let mut values = slot.as_ref().map_or([0; 26], |pet| pet.values);
        let (mut name, mut title) = (None, None);
        for bit in 1..=25 {
            if mask & (1 << bit) == 0 { continue; }
            let required = match bit {
                8 => 0xc0,
                9 if mask & 0xc0 != 0 => 0x1c0,
                20 => 0xe0000,
                21 => 0x1e0000,
                _ => 0,
            };
            if required != 0 && mask & required != 0 && mask & required != required { continue; }
            let field = fields.next()?;
            match bit {
                22 => name = Some(field),
                23 => title = Some(field),
                _ => values[bit] = field.parse().ok()?,
            }
        }
        if fields.next().is_some() { return None; }
        let pet = slot.get_or_insert_default();
        pet.values = values;
        if let Some(name) = name { name.clone_into(&mut pet.name); }
        if let Some(title) = title { title.clone_into(&mut pet.title); }
        Some(())
    }
}

#[derive(Clone,Copy,PartialEq)]
enum PetRow { Pet(usize), Skill(usize) }

struct Swap {
    remaining: u8,
    select: usize,
    started: f64,
}

#[derive(Default)]
pub struct Pets {
    drag: Option<super::RowDrag<PetRow>>,
    swap: Option<Swap>,
    skill_move: Option<(usize,f64)>,
    pub(super) frame: WindowFrame,
    slots: [Option<Pet>; 5],
    selected: usize,
    pub open: bool,
    notice: String,
    pending: Option<(i32,f64)>,
    rename: Option<Edit>,
    name_sent: Option<(String,f64)>,
    abandoning: bool,
    abandon_sent: Option<(usize,f64)>,
    detailed: bool,
    show_skills: bool,
    show_gear: bool,
}

const STATES: [&str;4] = ["休息","待机","出战","放出"];

fn panel() -> Rect {
    let w = (screen_width()-20.0).clamp(580.0,600.0);
    Rect::new((screen_width()-w)*0.5,(screen_height()-438.0)*0.5,w,438.0)
}
fn row(p: Rect, i: usize) -> Rect { Rect::new(p.x+PADDING,p.y+CONTENT_TOP+i as f32*58.0,190.0,50.0) }
fn skill_row(p: Rect, i: usize) -> Rect {
    Rect::new(p.x+PADDING+210.0,p.y+85.0+i as f32*27.0,p.w-210.0-2.0*PADDING,27.0)
}
fn state(p: Rect, i: usize) -> Rect { Rect::new(p.x+PADDING+i as f32*92.0,p.y+p.h-PADDING-38.0,84.0,38.0) }
fn abandon(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-102.0,state(p,0).y,102.0,38.0) }
fn details(p: Rect) -> Rect { Rect::new(p.x+p.w-150.0,p.y+5.0,96.0,34.0) }
fn skills(p: Rect) -> Rect { Rect::new(details(p).x-84.0,p.y+5.0,76.0,34.0) }
fn rename_action(p: Rect, i: usize) -> Rect { Rect::new(p.x+PADDING+210.0+i as f32*92.0,p.y+241.0,84.0,38.0) }
fn rename(p: Rect) -> Rect { Rect::new(skills(p).x-84.0,p.y+5.0,76.0,34.0) }

impl Pets {
    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn snapshot(&self) -> cg_pipe::Value {
        let p = self.frame.place(panel());
        let pets = self.slots.iter().enumerate().filter_map(|(i,slot)| {
            let pet = slot.as_ref()?;
            let v = &pet.values;
            let skills = pet.skills.iter().map(|s| cg_pipe::json!({
                "slot":s.slot,"id":s.id,"name":s.name,"cost":s.cost
            })).collect::<Vec<_>>();
            Some(cg_pipe::json!({"slot":i,"name":pet.label(),"level":v[9],"hp":v[3],"max_hp":v[4],
                "mp":v[5],"max_mp":v[6],"state":STATES[(v[24]&3) as usize],"flags":v[24],
                "skills_synced":pet.skills_synced,"skills":skills,
                "row":self.open.then(||crate::automation::center(row(p,i)))}))
        }).collect::<Vec<_>>();
        cg_pipe::json!({"open":self.open,"selected":self.selected,"pets":pets})
    }

    pub(super) fn dragging(&self) -> bool { self.drag.is_some() }

    pub(super) fn has_pet(&self) -> bool { self.slots.iter().any(Option::is_some) }

    pub(super) fn editing(&self) -> bool { self.rename.is_some() }

    fn cancel_rename(&mut self) {
        if self.rename.take().is_some() { window::set_ime_enabled(false); }
    }

    pub(super) fn follower(&self) -> Option<(u32,&str)> {
        let pet = self.slots.iter().flatten().find(|pet| pet.values[24] & 16 != 0)?;
        Some((pet.values[1] as u32,pet.label()))
    }

    pub(super) fn equipping(&self) -> bool {
        self.open && self.show_gear && self.slots[self.selected].is_some()
    }

    pub(super) fn equipment_slot(&self) -> Option<usize> {
        self.equipping().then_some(self.selected)
    }

    pub(super) fn equipment_level(&self) -> Option<i32> {
        self.slots[self.equipment_slot()?].as_ref().map(|pet| pet.values[9])
    }

    pub(super) fn prepare_gear(&self, bag: &mut Bag, resources: &mut Resources) {
        if self.equipping() {
            if let Some((_,image)) = self.equipment_info(self.selected) {
                bag.pet_gear.prepare(resources,self.selected+1,image);
            }
        }
    }

    pub(super) fn gear_layout(&self) -> PanelLayout {
        let p = self.bounds();
        let x = p.x+PADDING+210.0;
        PanelLayout { bounds: Rect::new(x+(p.w-210.0-2.0*PADDING-282.0)*0.5,p.y,282.0,350.0),scale:1.0 }
    }

    pub(super) fn equipment_info(&self, index: usize) -> Option<(&str,u32)> {
        let pet = self.slots.get(index)?.as_ref()?;
        Some((pet.label(),pet.values[1] as u32))
    }

    pub(super) fn battle_pet(&self, index: usize) -> Option<(&str,&[i32;26],&'static str)> {
        let pet = self.slots.get(index)?.as_ref()?;
        Some((pet.label(),&pet.values,STATES[(pet.values[24] & 3) as usize]))
    }

    pub(super) fn battle_pet_changed(&mut self, active: Option<usize>) {
        if let Some(index) = active && !self.slots.get(index).and_then(Option::as_ref)
            .is_some_and(|pet| matches!(pet.values[24] & 3,1|2)) { return; }
        for (i,slot) in self.slots.iter_mut().enumerate() {
            let Some(pet) = slot else { continue };
            let state = &mut pet.values[24];
            if active == Some(i) { *state = (*state & 16) | 2; }
            else if *state & 3 == 2 { *state = (*state & 16) | 1; }
        }
    }

    pub(super) fn sync_battle_vitals(&mut self, slot: usize, hp: u32, max_hp: u32, mp: u32, max_mp: u32) {
        if let Some(Some(pet)) = self.slots.get_mut(slot) && pet.values[24] & 15 == 2 {
            pet.values[3..=6].copy_from_slice(&[hp,max_hp,mp,max_mp].map(|v| v.min(i32::MAX as u32) as i32));
        }
    }

    pub(super) fn battle_skills(&self) -> &[PetSkill] {
        self.slots.iter().flatten().find(|p| p.values[24] & 15 == 2)
            .map_or(&[], |p| p.skills.as_slice())
    }

    pub(super) fn receive(&mut self, op: &str, text: &str,
                          mut ops: Option<&mut super::messages::operations::Operations>, battle: bool) -> Option<()> {
        let (id,body) = text.split_once(' ')?;
        let id = integer(id)?;
        if id == -1 && op == "IsSy" && body == "0" {
            if battle { return Some(()); }
            self.drag = None;
            self.swap = None;
            self.skill_move = None;
            self.cancel_rename();
            self.name_sent = None;
            self.notice.clear();
            self.slots = Default::default();
            self.abandon_sent = None;
            self.pending = None;
            self.abandoning = false;
            return Some(());
        }
        let i = usize::try_from(id).ok()?;
        let slot = self.slots.get_mut(i)?;
        if op == "AU" {
            let Some(pet) = slot else { return Some(()) };
            let mut fields = body.split_terminator('|');
            let mask = integer(fields.next()?)? as u32;
            let mut details = pet.details;
            for (index,value) in details.iter_mut().enumerate() {
                if mask == 0 { *value = None; }
                else if mask == 1 || mask & (2 << index) != 0 {
                    *value = Some(fields.next()?.parse().ok()?);
                }
            }
            if fields.next().is_some() { return None; }
            pet.details = details;
        } else if op == "OBee" {
            let mut fields = body.split_terminator('|');
            let mut skills = Vec::new();
            let mut can_walk = false;
            while let Some(field) = fields.next() {
                let index = field.parse::<usize>().ok()?;
                if index >= 10 { return None; }
                let id = fields.next()?.parse().ok()?;
                can_walk |= id == 25600;
                let mut name = String::new();
                super::bag::append_field(&mut name,fields.next()?);
                let mut description = String::new();
                super::bag::append_field(&mut description,fields.next()?);
                let cost = fields.next()?.parse().ok()?;
                let flags = fields.nth(1)?.parse::<i32>().ok()? as u32;
                fields.next()?;
                skills.push(PetSkill { id, slot: index, name, description, cost, flags });
            }
            let pet = slot.as_mut()?;
            if pet.skills_synced && self.skill_move.is_none() && let Some(ops) = ops {
                for skill in &skills {
                    if !pet.skills.iter().any(|s| s.name == skill.name) {
                        ops.action(format!("{}学会了「{}」。",pet.label(),skill.name),SKYBLUE);
                    }
                }
                for old in &pet.skills {
                    if !skills.iter().any(|s| s.name == old.name || s.slot == old.slot) {
                        ops.action(format!("{}遗忘了「{}」。",pet.label(),old.name),SKYBLUE);
                    }
                }
            }
            pet.skills_synced = true;
            pet.skills = skills;
            pet.can_walk = can_walk;
            if self.skill_move.is_some_and(|(index,_)| index == i) {
                self.skill_move = None;
                self.notice.clear();
            }
            if i == self.selected && matches!(self.drag.as_ref().map(|d| d.source),Some(PetRow::Skill(_))) {
                self.drag = None;
            }
        } else {
            let mut fields = body.split_terminator('|');
            let mask = integer(fields.next()?)? as u32;
            if i == self.selected { self.abandoning = false; }
            let previous = slot.as_ref().map(|pet| pet.values);
            let swapping = self.swap.as_ref().is_some_and(|s| s.remaining & (1 << i) != 0);
            if mask == 0 {
                if self.abandon_sent.is_some_and(|(index,_)| index == i) {
                    if let (Some((_,at)),Some(pet),Some(ops)) = (self.abandon_sent.take(),slot.as_ref(),ops.as_deref_mut()) {
                        if !swapping && get_time()-at < 5.0 {
                            ops.action(format!("已放弃宠物「{}」。",pet.label()),ORANGE);
                        }
                    }
                }
                *slot = None;
            }
            else {
                if slot.is_none() && mask != 1 { return Some(()); }
                Pet::apply(slot, if mask == 1 { u32::MAX } else { mask }, &mut fields)?;
                if swapping && let Some(pet) = slot.as_mut() { pet.skills_synced = false; }
                let pet = slot.as_ref()?;
                if !swapping && let Some(ops) = ops.as_deref_mut() {
                    if let Some(old) = previous {
                        if old[9] > 0 && pet.values[9] > old[9] {
                            ops.action(format!("{}升至 Lv.{}。",pet.label(),pet.values[9]),GOLD);
                        }
                        if !battle && mask != 1 && old[9] == pet.values[9] {
                            let hp = pet.values[3].saturating_sub(old[3]);
                            let mp = pet.values[5].saturating_sub(old[5]);
                            let gain = match (hp > 0, mp > 0) {
                                (true,true) => Some(format!("HP {hp}，MP {mp}")),
                                (true,false) => Some(format!("HP {hp}")),
                                (false,true) => Some(format!("MP {mp}")),
                                _ => None,
                            };
                            if let Some(gain) = gain { ops.action(format!("{}回复 {gain}。",pet.label()),GREEN); }
                        }
                        let state = pet.values[24];
                        if i == self.selected && state != old[24] && self.pending.is_some_and(|(n,_)| n == state) {
                            let action = if (state ^ old[24]) & 16 != 0 {
                                if state & 16 != 0 { "开始散步" } else { "结束散步" }
                            } else if old[24] & 3 == 3 && state & 3 == 0 { "已收回" }
                            else { ["已休息","已待机","已出战","已放出"][(state & 3) as usize] };
                            ops.action(format!("{}{action}。",pet.label()),SKYBLUE);
                        }
                    } else {
                        ops.action(format!("获得宠物「{}」。",pet.label()),GREEN);
                    }
                }
                if i == self.selected && (mask == 1 || mask & (1 << 24) != 0)
                    && self.pending.is_some_and(|(n,_)| n == pet.values[24]) {
                    self.pending = None;
                    self.notice.clear();
                }
            }
            if i == self.selected && (mask <= 1 || mask & (1 << 23) != 0) {
                self.cancel_rename();
                if let Some((expected,_)) = self.name_sent.take() {
                    self.notice = match &self.slots[i] {
                        Some(pet) if pet.title == expected => {
                            if let Some(ops) = ops {
                                ops.action(format!("宠物已改名为「{}」。",pet.label()),SKYBLUE);
                            }
                            "宠物名称已更新".into()
                        }
                        Some(_) => "名称未按请求变更，请核对".into(),
                        None => String::new(),
                    };
                }
            }
            if mask <= 1 {
                self.drag = None;
                if let Some(swap) = &mut self.swap {
                    swap.remaining &= !(1 << i);
                    if swap.remaining == 0 {
                        self.selected = swap.select;
                        self.swap = None;
                        self.notice.clear();
                    }
                }
            }
            if self.slots[self.selected].is_none() {
                self.selected = self.slots.iter().position(Option::is_some).unwrap_or(0);
                self.pending = None;
            }
        }
        Some(())
    }

    pub(super) fn bounds(&self) -> Rect { self.frame.place(panel()) }

    pub(super) fn hide(&mut self) {
        self.drag = None;
        self.cancel_rename();
        self.open = false;
        self.show_gear = false;
        self.abandoning = false;
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection, tile: Option<Tile>, bag: &mut Bag, resources: &mut Resources) -> bool {
        let p = self.frame.place(panel());
        if self.drag.is_some() && input.keys_pressed.contains(&KeyCode::Escape) {
            self.drag = None;
            return true;
        }
        let waiting = self.swap.as_ref().map(|swap| swap.started).or(self.skill_move.map(|(_,start)| start));
        if let Some(start) = waiting {
            if get_time()-start >= 6.0 {
                self.swap = None;
                self.skill_move = None;
                self.notice = "换位未确认，请核对位置".into();
            } else {
                if clicked(input,WindowFrame::close(p,1.0)) || input.keys_pressed.contains(&KeyCode::Escape) {
                    self.hide();
                }
                return p.contains(input.position.into());
            }
        }
        if self.editing() && (clicked(input,skills(p)) || clicked(input,details(p))
            || clicked(input,state(p,0)) || clicked(input,state(p,1)) || clicked(input,abandon(p))) {
            self.cancel_rename();
            self.notice.clear();
        }
        if let Some(edit) = &mut self.rename {
            if clicked(input,WindowFrame::close(p,1.0)) {
                self.hide();
            } else if clicked(input,rename(p)) || input.keys_pressed.contains(&KeyCode::Escape) {
                self.cancel_rename();
                self.notice.clear();
            } else {
                edit.update(input,31);
                if clicked(input,rename_action(p,1)) { *edit = Edit::filled(String::new()); self.notice.clear(); }
                if clicked(input,rename_action(p,0)) || (input.keys_pressed.contains(&KeyCode::Enter) && input.text.is_empty()) {
                    let name = edit.value.trim();
                    if name.len() > 31 || name.contains('|') || name.chars().any(char::is_control) {
                        self.notice = "最多 31 个 UTF-8 字节，不能含竖线或控制符".into();
                    } else {
                        let field = name.replace('\\',"\\\\").replace(' ',"\\S");
                        match connection.send(format!("ycX {} {field}",number(self.selected as i32))) {
                            Ok(()) => {
                                let expected = if self.slots[self.selected].as_ref().is_some_and(|pet| pet.name == name) {
                                    String::new()
                                } else { name.to_owned() };
                                self.cancel_rename();
                                self.name_sent = Some((expected,get_time()));
                                self.notice = "等待改名确认".into();
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                }
            }
            return true;
        }
        if self.abandoning {
            if clicked(input,WindowFrame::close(p,1.0)) {
                self.hide();
            } else if clicked(input,abandon(p)) || input.keys_pressed.contains(&KeyCode::Escape) {
                self.abandoning = false;
            } else if clicked(input,state(p,0)) {
                self.abandoning = false;
                if let Some(pos) = tile {
                    if let Err(e) = connection.send(format!("FvWm {} {} {}",
                        number(pos.x),number(pos.y),number(self.selected as i32))) { self.notice = e; }
                    else { self.abandon_sent = Some((self.selected,get_time())); }
                } else { self.notice = "请先站稳".into(); }
            }
            return true;
        }
        if clicked(input,rename(p)) && !self.show_gear {
            if let Some(pet) = &self.slots[self.selected] {
                if self.pending.is_some() || self.name_sent.is_some() { return true; }
                if pet.values[21] == 0 { self.notice = "该宠物的名称已锁定".into(); }
                else {
                    self.show_skills = false;
                    self.detailed = false;
                    self.rename = Some(Edit::filled(pet.title.clone()));
                    self.notice.clear();
                    window::set_ime_enabled(true);
                }
                return true;
            }
        }
        if self.show_gear && input.keys_pressed.contains(&KeyCode::Escape) && bag.pet_gear.cancel() { return true; }
        if !(input.left.pressed && (skills(p).contains(input.position.into()) || details(p).contains(input.position.into())))
            && self.frame.drag(input,p,1.0) { return true; }
        if clicked(input,skills(p)) {
            self.show_gear = false;
            self.show_skills = !self.show_skills;
            self.detailed = false;
        } else if clicked(input,details(p)) {
            self.show_gear = false;
            self.detailed = !self.detailed;
            self.show_skills = false;
        }
        if clicked(input,WindowFrame::close(p,1.0)) || input.keys_pressed.contains(&KeyCode::Escape) {
            self.hide();
            return true;
        }
        if let Some((_,start)) = &self.name_sent {
            if get_time()-*start < 6.0 { return p.contains(input.position.into()); }
            self.name_sent = None;
            self.notice = "改名未确认，请核对宠物名称".into();
        }
        if let Some((_,start)) = self.pending {
            if get_time()-start < 6.0 { return p.contains(input.position.into()); }
            self.pending = None;
            self.notice = "状态未确认".into();
        }
        let mouse = input.position.into();
        let mut hit = (0..5).find(|&i| row(p,i).contains(mouse)).map(PetRow::Pet);
        if let Some(pet) = &self.slots[self.selected] {
            if self.show_skills {
                if let Some(i) = (0..pet.values[20].clamp(0,10) as usize).find(|&i| skill_row(p,i).contains(mouse)) {
                    if !input.left.pressed || pet.skills.iter().any(|s| s.slot == i) {
                        hit = Some(PetRow::Skill(i));
                    }
                }
            }
        }
        if input.left.pressed && matches!(hit,Some(PetRow::Pet(i)) if self.slots[i].is_none()) { return true; }
        let clicked_pet = match super::RowDrag::update(&mut self.drag,input,hit) {
            Some((PetRow::Pet(a),PetRow::Pet(b),false)) if a == b => Some(a),
            Some((PetRow::Pet(a),PetRow::Pet(b),true)) if a != b => {
                bag.pet_gear.reset();
                match connection.send(format!("Ukuy {} {}",number(a as i32),number(b as i32))) {
                    Ok(()) => {
                        let select = if self.selected == a { b } else if self.selected == b { a } else { self.selected };
                        self.swap = Some(Swap { remaining: (1 << a) | (1 << b), select, started: get_time() });
                        self.notice = "等待换位确认".into();
                    }
                    Err(e) => self.notice = e,
                }
                return true;
            }
            Some((PetRow::Skill(a),PetRow::Skill(b),true)) if a != b => {
                match connection.send(format!("HJQp {} {} {}",number(self.selected as i32),
                    number(a as i32),number(b as i32))) {
                    Ok(()) => {
                        self.skill_move = Some((self.selected,get_time()));
                        self.notice = "等待技能换位确认".into();
                    }
                    Err(e) => self.notice = e,
                }
                return true;
            }
            Some(_) => return true,
            None if self.drag.is_some() => return true,
            None => None,
        };
        if let Some(i) = clicked_pet {
            if self.slots[i].is_none() { return true; }
            if i != self.selected {
                self.selected = i;
                self.prepare_gear(bag,resources);
                self.notice.clear();
                return true;
            }
            if self.equipping() { bag.pet_gear.cancel(); }
        } else if self.equipping() {
            bag.update_slots(input,connection,&self.gear_layout(),true);
            return p.contains(input.position.into());
        }
        let Some(pet) = &self.slots[self.selected] else { return p.contains(input.position.into()) };
        if clicked(input,abandon(p)) {
            self.notice.clear();
            self.abandoning = true;
            return true;
        }
        let current = pet.values[24] & 3;
        let action = if clicked_pet.is_some() {
            if current == 3 {
                self.notice = "请先收回放出的宠物".into();
                return true;
            }
            Some((current+1)%3)
        } else if clicked(input,state(p,0)) {
            Some(if current == 3 { 0 } else { 3 })
        } else if clicked(input,state(p,1)) {
            Some(4)
        } else { None };
        if let Some(i) = action {
            let mut states = self.slots.each_ref().map(|s| s.as_ref().map_or(0,|p| p.values[24]));
            if i == 4 {
                let start = pet.values[24] & 16 == 0;
                if start && !pet.can_walk { self.notice = "宠物尚未学会带宠物散步".into(); return true; }
                if start && pet.values[15] < 60 { self.notice = "宠物忠诚度达到 60 才能散步".into(); return true; }
                for s in &mut states { *s &= !16; }
                if start {
                    if states[self.selected] == 3 { states[self.selected] = 0; }
                    states[self.selected] |= 16;
                }
            } else {
                if i == 2 {
                    for s in &mut states { if *s & 15 == 2 { *s &= 16; } }
                }
                states[self.selected] = if i == 3 { 3 } else { i | (pet.values[24] & 16) };
            }
            if states.iter().filter(|&&s| matches!(s & 15,1|2)).count() > 3 {
                self.notice = "待机与出战最多三只".into();
            } else {
                match connection.send(format!("LKQy {}",states.map(number).join(" "))) {
                    Ok(()) => {
                        self.pending = Some((states[self.selected],get_time()));
                        self.notice = "等待确认".into();
                    }
                    Err(e) => self.notice = e,
                }
            }
        }
        p.contains(input.position.into())
    }

    pub(super) fn tooltip(&self, ui: &Ui, bag: &Bag) {
        if self.editing() || self.abandoning { return; }
        if self.equipping() { bag.gear_tooltip(ui,&self.gear_layout(),true); return; }
        let Some(pet) = &self.slots[self.selected] else { return };
        if self.detailed && !self.show_skills { return; }
        let p = self.bounds();
        let x = p.x+PADDING+210.0;
        let w = p.w-210.0-2.0*PADDING;
        for (i,skill) in pet.skills.iter().enumerate() {
            let area = if self.show_skills {
                skill_row(p,skill.slot)
            } else {
                Rect::new(x+(i/5) as f32*w*0.5,p.y+238.0+(i%5) as f32*24.0,w*0.5,24.0)
            };
            if area.contains(mouse_position().into()) {
                let mp = pet.values[5];
                let warning = if skill.cost > mp { "（不足）" } else { "" };
                let summary = format!("第 {} 栏　消耗 MP {}\n当前 MP {mp}{warning}",skill.slot+1,skill.cost);
                let detail = skill.description.trim();
                ui.tooltip_parts(&skill.name,&[&summary,if detail.is_empty() { "暂无技能说明" } else { detail }]);
                break;
            }
        }
    }

    pub fn draw(&self, ui: &Ui, bag: &Bag) {
        if !self.open { return; }
        let p = self.frame.place(panel());
        self.frame.draw(ui,p,1.0,"宠物状态",368.0);
        ui.button(skills(p),"技能",self.show_skills);
        for (i,slot) in self.slots.iter().enumerate() {
            if let Some(pet) = slot {
                ui.formatted(format_args!("{:.5}  {}{}",pet.label(),STATES[(pet.values[24] & 3) as usize],
                    if pet.values[24] & 16 != 0 { "·散步" } else { "" }),
                    |label| ui.button_sized(row(p,i),label,i==self.selected,17));
            } else { ui.button(row(p,i),"空位",false); }
            if let Some(drag) = &self.drag {
                if let PetRow::Pet(source) = drag.source { drag.highlight(row(p,i),source == i); }
            }
        }
        let Some(pet) = &self.slots[self.selected] else {
            ui.label("暂无宠物",p.x+PADDING+210.0,p.y+82.0,18,LIGHTGRAY);
            return;
        };
        let v = &pet.values;
        let x = p.x+PADDING+210.0;
        if !self.show_gear && !self.abandoning { ui.button(rename(p),"改名",self.editing()); }
        ui.button(details(p),if self.detailed { "概况" } else { "详细" },false);
        if self.show_gear {
            ui.label(&self.notice,p.x+PADDING,p.y+368.0,17,GOLD);
            bag.draw_slots(ui,&self.gear_layout(),true);
            return;
        }
        if self.abandoning {
            ui.button_sized(state(p,0),"确认放弃",true,17);
            ui.label_fmt(format_args!("放弃 {:.8}？其他人可能拾取！",pet.label()),p.x+116.0,p.y+406.0,16,GOLD);
            ui.button(abandon(p),"取消",false);
        } else {
            let outside = v[24]&15 == 3;
            ui.button(state(p,0),if outside { "收回" } else { "放出" },outside);
            ui.button(state(p,1),"散步",v[24]&16!=0);
            ui.label(&self.notice,p.x+PADDING,p.y+368.0,17,GOLD);
            if self.pending.is_none() && self.name_sent.is_none() { ui.button(abandon(p),"放弃",false); }
        }
        if let Some(edit) = &self.rename {
            ui.label("变更宠物名字",x,p.y+94.0,20,SKYBLUE);
            ui.label_fmt(format_args!("原名  {:.14}",pet.name),x,p.y+128.0,18,WHITE);
            edit.draw(ui,Rect::new(x,p.y+148.0,p.x+p.w-PADDING-x,42.0),true,false);
            ui.label_fmt(format_args!("{}/31 字节    留空恢复原名",edit.value.len()),x,p.y+221.0,16,LIGHTGRAY);
            ui.button(rename_action(p,0),"确认",true);
            ui.button(rename_action(p,1),"清除",false);
            return;
        }
        if self.show_skills {
            ui.label("宠物技能",x,p.y+CONTENT_TOP+15.0,18,SKYBLUE);
            ui.label("消耗 MP",p.x+p.w-100.0,p.y+CONTENT_TOP+15.0,18,SKYBLUE);
            for i in 0..pet.values[20].clamp(0,10) as usize {
                let area = skill_row(p,i);
                let y = area.y+19.0;
                if let Some(skill) = pet.skills.iter().find(|s| s.slot == i) {
                    ui.label_fmt(format_args!("{:02}   {}",i+1,skill.name),x,y,18,WHITE);
                    let color = if skill.cost > v[5] { ORANGE } else { WHITE };
                    ui.label_fmt(format_args!("{}",skill.cost),p.x+p.w-88.0,y,18,color);
                } else {
                    ui.label_fmt(format_args!("{:02}   空栏位",i+1),x,y,18,GRAY);
                }
                if let Some(drag) = &self.drag {
                    if let PetRow::Skill(source) = drag.source { drag.highlight(area,source == i); }
                }
            }
            return;
        }
        if self.detailed {
            let labels = ["体力","力量","强度","速度","魔法","必杀","反击","命中","闪躲",
                "抗毒","抗昏睡","抗石化","抗酒醉","抗混乱","抗遗忘"];
            for (i,label) in labels.iter().enumerate() {
                let left = x+(i/8) as f32*(p.w-210.0-2.0*PADDING)*0.5;
                let y = p.y+84.0+(i%8) as f32*36.0;
                ui.label(label,left,y,18,LIGHTGRAY);
                if let Some(n) = pet.details[i] {
                    ui.label_fmt(format_args!("{n}"),left+82.0,y,18,WHITE);
                } else { ui.label("—",left+82.0,y,18,WHITE); }
            }
            return;
        }
        let line = |i: usize, text: std::fmt::Arguments<'_>| ui.label_fmt(text,x,p.y+81.0+i as f32*28.0,18,WHITE);
        line(0,format_args!("HP  {} / {}     MP  {} / {}",v[3],v[4],v[5],v[6]));
        line(1,format_args!("等级 {}    经验 {} / {}",v[9],v[7],v[8]));
        line(2,format_args!("攻击 {}    防御 {}    敏捷 {}",v[10],v[11],v[12]));
        line(3,format_args!("精神 {}    回复 {}    忠诚 {}",v[13],v[14],v[15]));
        line(4,format_args!("地 {}    水 {}    火 {}    风 {}",v[16],v[17],v[18],v[19]));
        ui.label("宠物技能 / MP",x,p.y+230.0,18,SKYBLUE);
        if pet.skills.is_empty() { ui.label("暂无技能",x,p.y+256.0,16,LIGHTGRAY); }
        for (i,skill) in pet.skills.iter().enumerate() {
            ui.label_fmt(format_args!("{:.7}  {}",skill.name,skill.cost),
                x+(i/5) as f32*(p.w-210.0-2.0*PADDING)*0.5,p.y+256.0+(i%5) as f32*24.0,16,WHITE);
        }
    }
}
