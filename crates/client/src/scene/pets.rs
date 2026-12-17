use cg_core::{coords::Tile, resources::Resources};
use super::bag::Bag;
use crate::ui::PanelLayout;
use macroquad::prelude::*;
use crate::ui::{WindowFrame, CONTENT_TOP, PADDING};
use crate::{input::FrameInput, network::{Connection, integer, number}, ui::{Ui, clicked}};

#[derive(Clone, Default)]
struct Pet {
    name: String,
    title: String,
    values: [i32; 26],
    details: [Option<i32>; 19],
    skills: Vec<(usize, String, i32, u32)>,
}

impl Pet {
    fn label(&self) -> &str {
        if self.title.is_empty() { &self.name } else { &self.title }
    }

    fn apply(&mut self, mask: u32, fields: &mut std::str::SplitTerminator<'_, char>) -> Option<()> {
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
                22 => self.name = field.to_owned(),
                23 => self.title = field.to_owned(),
                _ => self.values[bit] = field.parse().ok()?,
            }
        }
        fields.next().is_none().then_some(())
    }
}

#[derive(Default)]
pub struct Pets {
    pub(super) frame: WindowFrame,
    slots: [Option<Pet>; 5],
    selected: usize,
    pub open: bool,
    notice: String,
    pending: Option<(i32,f64)>,
    abandoning: bool,
    detailed: bool,
    show_skills: bool,
    show_gear: bool,
}

const STATES: [&str;4] = ["休息","待命","出战","放出"];

fn panel() -> Rect {
    let w = (screen_width()-20.0).clamp(580.0,600.0);
    Rect::new((screen_width()-w)*0.5,(screen_height()-438.0)*0.5,w,438.0)
}
fn row(p: Rect, i: usize) -> Rect { Rect::new(p.x+PADDING,p.y+CONTENT_TOP+i as f32*58.0,190.0,50.0) }
fn state(p: Rect, i: usize) -> Rect { Rect::new(p.x+PADDING+i as f32*92.0,p.y+p.h-PADDING-38.0,84.0,38.0) }
fn abandon(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-102.0,state(p,0).y,102.0,38.0) }
fn details(p: Rect) -> Rect { Rect::new(p.x+p.w-150.0,p.y+5.0,96.0,34.0) }
fn equipment(p: Rect) -> Rect { Rect::new(details(p).x-84.0,p.y+5.0,76.0,34.0) }
fn skills(p: Rect) -> Rect { Rect::new(equipment(p).x-84.0,p.y+5.0,76.0,34.0) }

impl Pets {
    pub(super) fn equipping(&self) -> bool {
        self.open && self.show_gear && self.slots[self.selected].is_some()
    }

    pub(super) fn equipment_slot(&self) -> Option<usize> {
        self.equipping().then_some(self.selected)
    }

    pub(super) fn prepare_gear(&self, bag: &mut Bag, resources: &mut Resources) {
        if self.equipping() {
            if let Some((_,image)) = self.equipment_info(self.selected) {
                bag.pet_gear.prepare(resources,self.selected+1,image);
            }
        }
    }

    fn gear_layout(&self) -> PanelLayout {
        let p = self.bounds();
        let x = p.x+PADDING+210.0;
        PanelLayout { bounds: Rect::new(x+(p.w-210.0-2.0*PADDING-282.0)*0.5,p.y,282.0,350.0),scale:1.0 }
    }

    pub(super) fn equipment_info(&self, index: usize) -> Option<(&str,u32)> {
        let pet = self.slots.get(index)?.as_ref()?;
        Some((pet.label(),pet.values[1] as u32))
    }

    pub fn battle_skills(&self) -> &[(usize,String,i32,u32)] {
        self.slots.iter().flatten().find(|p| p.values[24] & 15 == 2)
            .map_or(&[], |p| p.skills.as_slice())
    }

    pub fn receive(&mut self, op: &str, text: &str) -> Option<()> {
        let (id,body) = text.split_once(' ')?;
        let id = integer(id)?;
        if id == -1 && op == "IsSy" && body == "0" {
            self.slots = Default::default();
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
            let fields: Vec<_> = body.split_terminator('|').collect();
            let rows = fields.chunks_exact(8);
            if !rows.remainder().is_empty() { return None; }
            let mut skills = Vec::new();
            for f in rows {
                let index = f[0].parse::<usize>().ok()?;
                if index >= 10 { return None; }
                skills.push((index,f[2].to_owned(),f[4].parse().ok()?,f[6].parse::<i32>().ok()? as u32));
            }
            slot.as_mut()?.skills = skills;
        } else {
            let mut fields = body.split_terminator('|');
            let mask = integer(fields.next()?)? as u32;
            if i == self.selected { self.abandoning = false; }
            if mask == 0 { *slot = None; }
            else {
                if slot.is_none() && mask != 1 { return Some(()); }
                let mut pet = slot.clone().unwrap_or_default();
                pet.apply(if mask == 1 { u32::MAX } else { mask }, &mut fields)?;
                if i == self.selected && self.pending.is_some_and(|(n,_)| n == pet.values[24] & 15) {
                    self.pending = None;
                    self.notice.clear();
                }
                *slot = Some(pet);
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
        self.open = false;
        self.show_gear = false;
        self.abandoning = false;
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection, tile: Option<Tile>, bag: &mut Bag, resources: &mut Resources) -> bool {
        let p = self.frame.place(panel());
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
                } else { self.notice = "请先站稳".into(); }
            }
            return true;
        }
        if clicked(input,equipment(p)) && self.slots[self.selected].is_some() {
            self.show_gear = !self.show_gear;
            self.show_skills = false;
            self.detailed = false;
            bag.pet_gear.reset();
            self.prepare_gear(bag,resources);
            return true;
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
        if let Some((_,start)) = self.pending {
            if get_time()-start < 6.0 { return p.contains(input.position.into()); }
            self.pending = None;
            self.notice = "状态未确认".into();
        }
        if let Some(i) = crate::ui::list_selection(input,5,|i| row(p,i)) {
            if self.slots[i].is_some() {
                self.selected = i;
                self.prepare_gear(bag,resources);
                self.notice.clear();
            }
        }
        if self.equipping() {
            bag.update_slots(input,connection,&self.gear_layout(),true);
            return p.contains(input.position.into());
        }
        let Some(pet) = &self.slots[self.selected] else { return p.contains(input.position.into()) };
        if clicked(input,abandon(p)) {
            self.notice.clear();
            self.abandoning = true;
            return true;
        }
        if let Some(i) = (0..4).find(|&i| clicked(input,state(p,i))) {
            if pet.values[24] & 15 == i as i32 { return true; }
            let mut states = self.slots.each_ref().map(|s| s.as_ref().map_or(0,|p| p.values[24]));
            if i == 2 {
                for s in &mut states { if *s & 15 == 2 { *s &= 16; } }
            }
            states[self.selected] = i as i32 | (pet.values[24] & 16);
            if states.iter().filter(|&&s| matches!(s & 15,1|2)).count() > 3 {
                self.notice = "待命与出战最多三只".into();
            } else {
                match connection.send(format!("LKQy {}",states.map(number).join(" "))) {
                    Ok(()) => {
                        self.pending = Some((i as i32,get_time()));
                        self.notice = "等待确认".into();
                    }
                    Err(e) => self.notice = e,
                }
            }
        }
        p.contains(input.position.into())
    }

    pub(super) fn tooltip(&self, ui: &Ui, bag: &Bag) {
        if self.equipping() { bag.gear_tooltip(ui,&self.gear_layout(),true); return; }
        let Some(pet) = &self.slots[self.selected] else { return };
        if self.detailed && !self.show_skills { return; }
        let p = self.bounds();
        let x = p.x+PADDING+210.0;
        let w = p.w-210.0-2.0*PADDING;
        for (i,(_,name,cost,_)) in pet.skills.iter().enumerate() {
            let area = if self.show_skills {
                Rect::new(x,p.y+85.0+i as f32*27.0,w,27.0)
            } else {
                Rect::new(x+(i/5) as f32*w*0.5,p.y+238.0+(i%5) as f32*24.0,w*0.5,24.0)
            };
            if area.contains(mouse_position().into()) {
                ui.tooltip(name,&format!("{}    消耗 MP {}",pet.label(),cost));
            }
        }
    }

    pub fn draw(&self, ui: &Ui, bag: &Bag) {
        if !self.open { return; }
        let p = self.frame.place(panel());
        self.frame.draw(ui,p,1.0,"宠物状态",284.0);
        ui.button(skills(p),"技能",self.show_skills);
        for (i,slot) in self.slots.iter().enumerate() {
            let label = slot.as_ref().map_or_else(|| "空位".into(),|pet| {
                let name: String = pet.label().chars().take(5).collect();
                format!("{name}  {}",STATES[(pet.values[24] & 3) as usize])
            });
            ui.button(row(p,i),&label,i==self.selected && slot.is_some());
        }
        let Some(pet) = &self.slots[self.selected] else {
            ui.label("暂无宠物",p.x+PADDING+210.0,p.y+82.0,18,LIGHTGRAY);
            return;
        };
        let v = &pet.values;
        if !self.abandoning { ui.button(equipment(p),"装备",self.show_gear); }
        let x = p.x+PADDING+210.0;
        ui.button(details(p),if self.detailed { "概况" } else { "详细" },false);
        if self.show_gear {
            bag.draw_slots(ui,&self.gear_layout(),true);
            return;
        }
        if self.abandoning {
            ui.button_sized(state(p,0),"确认放弃",true,17);
            let name: String = pet.label().chars().take(8).collect();
            ui.label(&format!("放弃 {name}？其他人可能拾取！"),p.x+116.0,p.y+406.0,16,GOLD);
            ui.button(abandon(p),"取消",false);
        } else {
            for (i,label) in STATES.iter().enumerate() { ui.button(state(p,i),label,v[24]&15==i as i32); }
            ui.label(&self.notice,p.x+PADDING,p.y+368.0,17,GOLD);
            if self.pending.is_none() { ui.button(abandon(p),"放弃",false); }
        }
        if self.show_skills {
            ui.label("宠物技能",x,p.y+CONTENT_TOP+15.0,18,SKYBLUE);
            ui.label("消耗 MP",p.x+p.w-100.0,p.y+CONTENT_TOP+15.0,18,SKYBLUE);
            if pet.skills.is_empty() { ui.label("暂无技能",x,p.y+104.0,18,LIGHTGRAY); }
            for (i,(slot,name,cost,_)) in pet.skills.iter().enumerate() {
                let y = p.y+104.0+i as f32*27.0;
                ui.label(&format!("{:02}   {}",slot+1,name),x,y,18,WHITE);
                ui.label(&cost.to_string(),p.x+p.w-88.0,y,18,WHITE);
            }
            return;
        }
        if self.detailed {
            let labels = ["体力","力量","强度","速度","魔法","必杀","反击","命中","闪躲",
                "抗毒","抗昏睡","抗石化","抗酒醉","抗混乱","抗遗忘"];
            for (i,label) in labels.iter().enumerate() {
                let n = pet.details[i].map_or_else(|| "—".to_owned(),|n| n.to_string());
                let left = x+(i/8) as f32*(p.w-210.0-2.0*PADDING)*0.5;
                let y = p.y+84.0+(i%8) as f32*36.0;
                ui.label(label,left,y,18,LIGHTGRAY);
                ui.label(&n,left+82.0,y,18,WHITE);
            }
            return;
        }
        let lines = [
            format!("HP  {} / {}     MP  {} / {}",v[3],v[4],v[5],v[6]),
            format!("等级 {}    经验 {} / {}",v[9],v[7],v[8]),
            format!("攻击 {}    防御 {}    敏捷 {}",v[10],v[11],v[12]),
            format!("精神 {}    回复 {}    忠诚 {}",v[13],v[14],v[15]),
            format!("地 {}    水 {}    火 {}    风 {}",v[16],v[17],v[18],v[19]),
        ];
        for (i,line) in lines.iter().enumerate() { ui.label(line,x,p.y+81.0+i as f32*28.0,18,WHITE); }
        ui.label("宠物技能 / MP",x,p.y+230.0,18,SKYBLUE);
        if pet.skills.is_empty() { ui.label("暂无技能",x,p.y+256.0,16,LIGHTGRAY); }
        for (i,(_,name,cost,_)) in pet.skills.iter().enumerate() {
            ui.label(&format!("{}  {cost}",name.chars().take(7).collect::<String>()),
                x+(i/5) as f32*(p.w-210.0-2.0*PADDING)*0.5,p.y+256.0+(i%5) as f32*24.0,16,WHITE);
        }
    }
}
