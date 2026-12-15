use std::collections::BTreeMap;
use macroquad::prelude::*;

use super::bag::Bag;
use crate::{input::FrameInput, network::{Connection, integer, number}, ui::{Ui, clicked}};

struct Tech {
    name: String,
    description: String,
    enabled: bool,
    cost: i32,
    level: u32,
    flags: u32,
}

struct Skill {
    id: i32,
    name: String,
    level: i32,
    exp: i32,
    limit: i32,
    next: i32,
    slots: i32,
    techs: Vec<Tech>,
}

impl Skill {
    fn item_target(&self) -> bool { matches!(self.id, 217..=219) }

    fn field_use(&self) -> bool {
        self.item_target() || matches!(self.id, 225..=227 | 250 | 251 | 253 | 1009 | 2000 | 2003)
    }
}

#[derive(Default)]
pub struct Skills {
    pub open: bool,
    list: BTreeMap<i32, Skill>,
    selected: Option<i32>,
    index: usize,
    target: Option<i32>,
    confirm: bool,
    pending: Option<f64>,
    notice: String,
}

const PAGE: usize = 8;

fn panel() -> Rect {
    let w = (screen_width()-20.0).clamp(600.0,720.0);
    Rect::new((screen_width()-w)*0.5,(screen_height()-440.0)*0.5,w,440.0)
}
fn row(p: Rect, i: usize) -> Rect { Rect::new(p.x+14.0,p.y+62.0+i as f32*40.0,208.0,36.0) }
fn close(p: Rect) -> Rect { Rect::new(p.x+p.w-76.0,p.y+12.0,60.0,32.0) }
fn action(p: Rect) -> Rect { Rect::new(p.x+p.w-136.0,p.y+388.0,120.0,38.0) }
fn arrow(p: Rect, y: f32, right: bool) -> Rect {
    let x = if y == 390.0 { if right { 182.0 } else { 14.0 } }
        else if right { p.w-56.0 } else { 238.0 };
    Rect::new(p.x+x,p.y+y,40.0,32.0)
}

impl Skills {
    pub fn battle_choices(&self, mask: u32) -> Vec<(String,String,u32)> {
        let mut choices = Vec::new();
        for (&slot,skill) in &self.list {
            if slot >= 32 || mask & (1 << slot) == 0 { continue; }
            for (grade,tech) in skill.techs.iter().enumerate() {
                if tech.enabled {
                    choices.push((format!("{}  MP {}",tech.name,tech.cost),
                        format!("S|{slot:X}|{grade:X}"),tech.flags));
                }
            }
        }
        choices
    }

    fn select(&mut self, slot: Option<i32>) {
        self.selected = slot;
        self.index = 0;
        self.target = None;
        self.confirm = false;
        self.notice.clear();
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.confirm = false;
        self.target = None;
    }

    pub fn receive(&mut self, op: &str, text: &str) -> Option<()> {
        match op {
            "cNE" => {
                let fields: Vec<_> = text.split_terminator('|').collect();
                let rows = fields.chunks_exact(11);
                if !rows.remainder().is_empty() { return None; }
                let mut updates = Vec::new();
                for f in rows {
                    let slot = f[0].parse::<i32>().ok()?;
                    if slot < 0 { return None; }
                    let skill = if f[1].is_empty() { None } else {
                        Some(Skill {
                            id: f[1].parse().ok()?, name: f[2].to_owned(),
                            level: f[3].parse().ok()?, exp: f[4].parse().ok()?,
                            limit: f[5].parse().ok()?, next: f[6].parse().ok()?,
                            slots: f[7].parse().ok()?, techs: Vec::new(),
                        })
                    };
                    updates.push((slot, skill));
                }
                for (slot, update) in updates {
                    let old = self.list.remove(&slot);
                    if let Some(mut skill) = update {
                        if let Some(prev) = old.filter(|s| s.id == skill.id) {
                            skill.techs = prev.techs;
                        } else if self.selected == Some(slot) {
                            self.select(Some(slot));
                        }
                        self.list.insert(slot,skill);
                    }
                }
                if !self.selected.is_some_and(|s| self.list.contains_key(&s)) {
                    self.select(self.list.keys().next().copied());
                }
            }
            "Rspn" => {
                let (slot, body) = text.split_once(' ').unwrap_or((text,""));
                let slot = integer(slot)?;
                let fields: Vec<_> = body.split_terminator('|').collect();
                let rows = fields.chunks_exact(6);
                if !rows.remainder().is_empty() { return None; }
                let mut techs = Vec::new();
                for f in rows {
                    techs.push(Tech {
                        name: f[0].trim().to_owned(), description: f[1].replace("\\n","\n"),
                        enabled: f[2] == "1", cost: f[3].parse().ok()?,
                        level: (f[5].parse::<i32>().ok()? as u32) >> 12,
                        flags: f[5].parse::<i32>().ok()? as u32 & 0xfff,
                    });
                }
                let Some(skill) = self.list.get_mut(&slot) else { return Some(()) };
                skill.techs = techs;
                if self.selected == Some(slot) {
                    self.index = self.index.min(skill.techs.len().saturating_sub(1));
                    self.confirm = false;
                }
            }
            "JgO" => {
                let success = integer(text.split_whitespace().next()?)?;
                self.pending = None;
                self.notice = if success == 1 { "工作成功" } else { "工作失败" }.into();
            }
            _ => return None,
        }
        Some(())
    }

    fn page(&self) -> usize {
        self.list.keys().position(|s| Some(*s) == self.selected).unwrap_or(0) / PAGE
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection, bag: &Bag,
                  stationary: bool, mp: Option<i32>) -> bool {
        let p = panel();
        let key = |k| input.keys_pressed.contains(&k);
        let ctrl = input.keys_down.contains(&KeyCode::LeftControl) || input.keys_down.contains(&KeyCode::RightControl);
        if (ctrl && key(KeyCode::E)) || (!self.open && clicked(input,super::menu_slot(1))) {
            if self.open { self.hide(); } else { self.open = true; }
            return true;
        }
        if !self.open { return false; }
        if clicked(input,close(p)) || key(KeyCode::Escape) {
            if key(KeyCode::Escape) && self.confirm { self.confirm = false; }
            else { self.hide(); }
            return true;
        }
        if self.pending.is_some_and(|time| get_time()-time > 15.0) {
            self.pending = None;
            self.notice = "未收到工作结果".into();
        }
        let step = |y| if clicked(input,arrow(p,y,false)) { -1isize }
            else if clicked(input,arrow(p,y,true)) { 1 } else { 0 };
        let page = self.page();
        if self.list.len() > PAGE && step(390.0) != 0 {
            let next = page.saturating_add_signed(step(390.0)).min((self.list.len()-1)/PAGE);
            self.select(self.list.keys().nth(next*PAGE).copied());
        } else if let Some(i) = (0..PAGE).find(|&i| clicked(input,row(p,i))) {
            if let Some(&s) = self.list.keys().nth(page*PAGE+i) { self.select(Some(s)); }
        }
        let Some(slot) = self.selected else { return true };
        let skill = &self.list[&slot];
        if skill.techs.is_empty() { return true; }
        if step(140.0) != 0 {
            self.index = self.index.saturating_add_signed(step(140.0)).min(skill.techs.len()-1);
            self.confirm = false;
            self.notice.clear();
        }
        if skill.item_target() {
            let items: Vec<_> = bag.targets().map(|(slot,_)| slot).collect();
            let current = items.iter().position(|&s| Some(s) == self.target);
            let i = current.unwrap_or(0).saturating_add_signed(step(330.0)).min(items.len().saturating_sub(1));
            if current != Some(i) { self.confirm = false; }
            self.target = items.get(i).copied();
        }
        let tech = &skill.techs[self.index];
        if !clicked(input,action(p)) || self.pending.is_some() || !skill.field_use() || !tech.enabled {
            return true;
        }
        self.notice.clear();
        if !stationary { self.notice = "请先停止移动".into(); }
        else if skill.item_target() && self.target.is_none() { self.notice = "背包没有物品".into(); }
        else if mp.is_some_and(|n| n < tech.cost) { self.notice = "魔力不足".into(); }
        else if !self.confirm { self.confirm = true; return true; }
        else {
            let request = format!("sM {} {} {}", number(slot), number(self.index as i32), number(self.target.unwrap_or(0)));
            match connection.send(request) {
                Ok(()) if skill.id == 1009 => self.notice = "已发送骑乘请求".into(),
                Ok(()) => self.pending = Some(get_time()),
                Err(e) => self.notice = e,
            }
        }
        self.confirm = false;
        true
    }

    pub fn inventory_changed(&mut self) {
        if self.target.is_some() { self.confirm = false; }
    }

    pub fn draw(&self, ui: &Ui, bag: &Bag, mp: Option<i32>) {
        if !self.open { return; }
        let p = panel();
        let x = p.x+238.0;
        let w = p.w-254.0;
        draw_rectangle(0.0,0.0,screen_width(),screen_height(),Color::new(0.0,0.0,0.0,0.32));
        draw_rectangle(p.x,p.y,p.w,p.h,Color::from_rgba(17,29,44,252));
        draw_rectangle_lines(p.x,p.y,p.w,p.h,2.0,SKYBLUE);
        let used: i32 = self.list.values().map(|s| s.slots).sum();
        ui.label(&format!("人物技能    占用 {used} 格"),p.x+16.0,p.y+36.0,21,GOLD);
        if let Some(n) = mp { ui.label(&format!("当前 MP  {n}"),x,p.y+36.0,19,SKYBLUE); }
        ui.button(close(p),"关闭",false);
        let page = self.page();
        let arrows = |y| {
            ui.button(arrow(p,y,false),"<",false);
            ui.button(arrow(p,y,true),">",false);
        };
        if self.list.len() > PAGE {
            arrows(390.0);
            ui.label(&format!("{} / {}",page+1,self.list.len().div_ceil(PAGE)),p.x+94.0,p.y+413.0,18,WHITE);
        }
        for (i,(&slot,skill)) in self.list.iter().skip(page*PAGE).take(PAGE).enumerate() {
            let name: String = skill.name.chars().take(6).collect();
            ui.button(row(p,i),&format!("{name}  Lv.{}",skill.level),Some(slot)==self.selected);
        }
        let Some(slot) = self.selected else {
            ui.label("暂无已学技能",x,p.y+88.0,20,LIGHTGRAY);
            return;
        };
        let skill = &self.list[&slot];
        ui.label(&format!("{}    等级 {} / {}",skill.name,skill.level,skill.limit),x,p.y+82.0,20,GOLD);
        ui.label(&format!("经验 {} / {}    占用 {} 格",skill.exp,skill.next,skill.slots),x,p.y+114.0,18,WHITE);
        let Some(tech) = skill.techs.get(self.index) else {
            ui.label("暂无招式",x,p.y+165.0,18,LIGHTGRAY);
            return;
        };
        arrows(140.0);
        let name: String = tech.name.chars().take(((w-100.0)/18.0) as usize).collect();
        ui.label(&name,x+50.0,p.y+163.0,18,WHITE);
        ui.label(&format!("招式 {}/{}    等级 {}    MP {}",self.index+1,skill.techs.len(),tech.level,tech.cost),
            x,p.y+198.0,18,SKYBLUE);
        let mut line = String::new();
        let mut y = p.y+228.0;
        for ch in tech.description.chars().chain(std::iter::once('\n')) {
            if ch == '\n' || ui.width(&line,17)+ui.width(&ch.to_string(),17) > w {
                ui.label(&line,x,y,17,LIGHTGRAY);
                line.clear();
                y += 22.0;
                if y > p.y+320.0 { break; }
            }
            if ch != '\n' { line.push(ch); }
        }
        if skill.item_target() {
            arrows(330.0);
            let target = bag.targets().find(|(s,_)| Some(*s)==self.target)
                .map(|(s,name)| format!("第 {} 格  {}",s-7,name)).unwrap_or_else(|| "背包没有物品".into());
            ui.label(&target.chars().take(((w-100.0)/17.0) as usize).collect::<String>(),x+50.0,p.y+352.0,17,WHITE);
        }
        let hint = if self.pending.is_some() { "等待工作结果" }
            else if !tech.enabled { "未满足使用条件" }
            else if !skill.field_use() { "此技能暂不支持在这里使用" }
            else if self.confirm { "Esc 取消" }
            else { &self.notice };
        ui.label(hint,x,p.y+414.0,17,GOLD);
        if self.pending.is_none() && tech.enabled && skill.field_use() {
            ui.button(action(p),if self.confirm { "确认使用" } else { "使用技能" },self.confirm);
        }
    }
}
