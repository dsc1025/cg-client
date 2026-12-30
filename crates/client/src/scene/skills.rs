#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
use std::collections::BTreeMap;
use macroquad::prelude::*;

use super::bag::Bag;
use crate::ui::{WindowFrame, CONTENT_TOP, PADDING};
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
    sequence: i32,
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
    pub(super) frame: WindowFrame,
    pub open: bool,
    list: BTreeMap<i32, Skill>,
    order: Vec<i32>,
    drag: Option<super::RowDrag<i32>>,
    synced: bool,
    selected: Option<i32>,
    index: usize,
    target: Option<i32>,
    confirm: bool,
    pending: Option<(f64,String)>,
    last_production: Option<(String,f64)>,
    notice: String,
}

const PAGE: usize = 8;

fn panel() -> Rect {
    let w = (screen_width()-20.0).clamp(600.0,720.0);
    Rect::new((screen_width()-w)*0.5,(screen_height()-440.0)*0.5,w,440.0)
}
fn row(p: Rect, i: usize) -> Rect { Rect::new(p.x+PADDING,p.y+CONTENT_TOP+i as f32*40.0,208.0,36.0) }
fn scroll_track(p: Rect) -> Rect {
    Rect::new(p.x+PADDING+212.0,p.y+CONTENT_TOP,8.0,316.0)
}
fn action(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-120.0,p.y+p.h-PADDING-38.0,120.0,38.0) }
fn arrow(p: Rect, y: f32, right: bool) -> Rect {
    let x = if y == 388.0 { if right { PADDING+168.0 } else { PADDING } }
        else if right { p.w-PADDING-40.0 } else { PADDING+224.0 };
    Rect::new(p.x+x,p.y+y,40.0,32.0)
}

impl Skills {
    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn automation_value(&self, slot:i32, field:&str) -> Result<Option<i32>,&'static str> {
        if !self.synced { return Err("skills not synchronized"); }
        let Some(skill) = self.list.get(&slot) else { return Ok(None) };
        Ok(match field { "id"=>Some(skill.id), "level"=>Some(skill.level), "exp"=>Some(skill.exp), _=>None })
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn skill_slot(&self, id: i32) -> Option<i32> {
        self.order.iter().copied().find(|s| self.list.get(s).is_some_and(|v|v.id == id))
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn snapshot(&self) -> cg_pipe::Value {
        let skills = self.list.iter().map(|(slot,s)| {
            let techs = s.techs.iter().map(|t| cg_pipe::json!({
                "name":t.name,"level":t.level,"cost":t.cost,"flags":t.flags,"enabled":t.enabled
            })).collect::<Vec<_>>();
            cg_pipe::json!({"slot":slot,"id":s.id,"name":s.name,"level":s.level,
                "limit":s.limit,"exp":s.exp,"techs":techs})
        }).collect::<Vec<_>>();
        let p = self.frame.place(panel());
        let rows = self.open.then(||self.order.iter().skip(self.page()*PAGE).take(PAGE)
            .enumerate().map(|(i,slot)|cg_pipe::json!({"slot":slot,
                "center":crate::automation::center(row(p,i))})).collect::<Vec<_>>());
        cg_pipe::json!({"open":self.open,"synced":self.synced,"order":self.order,"skills":skills,"rows":rows})
    }

    pub(super) fn has_battle_skill(&self, mask: u32) -> bool {
        self.order.iter().any(|&slot| slot < 32 && mask & (1 << slot) != 0
            && self.list[&slot].techs.iter().any(|tech| tech.enabled))
    }

    pub(super) fn battle_skills(&self) -> impl Iterator<Item=(i32,&str,i32,bool)> {
        self.order.iter().map(|&slot| {
            let skill = &self.list[&slot];
            (slot,skill.name.as_str(),skill.level,skill.techs.iter().any(|t| t.enabled))
        })
    }

    pub(super) fn battle_grades(&self, slot: i32) -> impl Iterator<Item=(&str,&str,u32,i32,bool,u32)> {
        self.list.get(&slot).into_iter().flat_map(|skill| skill.techs.iter())
            .map(|t| (t.name.as_str(),t.description.as_str(),t.level,t.cost,t.enabled,t.flags))
    }

    fn select(&mut self, slot: Option<i32>) {
        self.selected = slot;
        self.index = 0;
        self.target = None;
        self.confirm = false;
        self.notice.clear();
    }

    pub(super) fn working(&self) -> bool {
        self.pending.as_ref().is_some_and(|(time,_)| get_time()-*time <= 15.0)
    }

    pub(super) fn dragging(&self) -> bool { self.drag.is_some() }

    pub fn hide(&mut self) {
        self.drag = None;
        self.open = false;
        self.confirm = false;
        self.target = None;
    }

    pub fn receive(&mut self, op: &str, text: &str, messages: &mut super::messages::Messages) -> Option<()> {
        match op {
            "cNE" => {
                self.drag = None;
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
                            slots: f[7].parse().ok()?, sequence: f[8].parse().ok()?, techs: Vec::new(),
                        })
                    };
                    updates.push((slot, skill));
                }
                let reordered = updates.len() > 1 && updates.iter().all(|(_,next)| {
                    next.as_ref().is_none_or(|s| updates.iter().any(|(slot,_)|
                        self.list.get(slot).is_some_and(|old| old.id == s.id && old.level == s.level)))
                }) && updates.iter().filter(|(_,s)| s.is_some()).count() ==
                    updates.iter().filter(|(i,_)| self.list.contains_key(i)).count();
                for (slot, update) in updates {
                    let old = self.list.remove(&slot);
                    if self.synced && !reordered {
                        match (&old,&update) {
                            (None,Some(s)) => messages.ops.action(format!("学会了「{}」。",s.name),SKYBLUE),
                            (Some(s),None) => messages.ops.action(format!("已遗忘「{}」。",s.name),SKYBLUE),
                            (Some(a),Some(b)) if a.id != b.id =>
                                messages.ops.action(format!("「{}」已替换为「{}」。",a.name,b.name),SKYBLUE),
                            (Some(a),Some(b)) if a.level < b.level =>
                                messages.ops.action(format!("「{}」升至 Lv.{}。",b.name,b.level),GOLD),
                            _ => {}
                        }
                    }
                    if let Some(mut skill) = update {
                        if let Some(prev) = old.filter(|s| s.id == skill.id) {
                            if self.selected == Some(slot) && prev.level != skill.level { self.confirm = false; }
                            skill.techs = prev.techs;
                        } else if self.selected == Some(slot) {
                            self.select(Some(slot));
                        }
                        self.list.insert(slot,skill);
                    }
                }
                self.synced = true;
                self.order = self.list.keys().copied().collect();
                self.order.sort_by_key(|s| self.list[s].sequence);
                if !self.selected.is_some_and(|s| self.list.contains_key(&s)) {
                    self.select(self.order.first().copied());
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
                let mut parts = text.splitn(3,' ');
                let success = integer(parts.next()?)? == 1;
                let kind = parts.next().and_then(integer);
                self.notice = if success { "工作成功" } else { "工作失败" }.into();
                let mut fields = parts.next().unwrap_or("").split('|');
                let mut name = String::new();
                let mut product = None;
                match kind {
                    Some(4) => super::bag::append_field(&mut name,fields.nth(7).unwrap_or("")),
                    Some(1) => product = fields.nth(2).and_then(|s| s.parse().ok()),
                    _ => {}
                }
                if kind == Some(1) {
                    let now = get_time();
                    if self.pending.is_none() && self.last_production.as_ref().is_some_and(|(last,at)| {
                        last == text && now-*at < 1.0
                    }) && !product.is_some_and(|id| messages.ops.has_new_product(id)) {
                        return Some(());
                    }
                    self.last_production = Some((text.to_owned(),now));
                }
                let work = match self.pending.take() {
                    Some((_,name)) => name,
                    None if kind == Some(1) => "制作".to_owned(),
                    None => return Some(()),
                };
                messages.ops.work_result(&work,success,product,&name);
            }
            _ => return None,
        }
        Some(())
    }

    fn page(&self) -> usize {
        self.order.iter().position(|s| Some(*s) == self.selected).unwrap_or(0) / PAGE
    }

    pub(super) fn bounds(&self) -> Rect { self.frame.place(panel()) }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection, bag: &Bag,
                  stationary: bool, mp: Option<i32>) -> bool {
        let p = self.frame.place(panel());
        let key = |k| input.keys_pressed.contains(&k);
        if self.frame.drag(input,p,1.0) { return true; }
        if clicked(input,WindowFrame::close(p,1.0)) || key(KeyCode::Escape) {
            if self.drag.take().is_some() { return true; }
            if key(KeyCode::Escape) && self.confirm { self.confirm = false; }
            else { self.hide(); }
            return true;
        }
        if self.pending.as_ref().is_some_and(|(time,_)| get_time()-*time > 15.0) {
            self.pending = None;
            self.notice = "未收到工作结果".into();
        }
        if !p.contains(input.position.into()) {
            let _ = super::RowDrag::update(&mut self.drag,input,None);
            return false;
        }
        let step = |y| if clicked(input,arrow(p,y,false)) { -1isize }
            else if clicked(input,arrow(p,y,true)) { 1 } else { 0 };
        let page = self.page();
        let turn = crate::ui::page_step(input,step(388.0));
        let last = self.list.len().saturating_sub(1)/PAGE;
        let jump = crate::ui::scroll_to(input,scroll_track(p),last);
        if last > 0 && (turn != 0 || jump.is_some()) {
            let next = jump.unwrap_or_else(|| page.saturating_add_signed(turn).min(last));
            if next != page {
                if let Some(drag) = &mut self.drag { drag.moved = true; }
            }
            self.select(self.order.get(next*PAGE).copied());
        }
        let hit = self.order.iter().skip(self.page()*PAGE).take(PAGE).enumerate()
            .find(|(i,_)| row(p,*i).contains(input.position.into())).map(|(_,s)| *s);
        if let Some((from,to,moved)) = super::RowDrag::update(&mut self.drag,input,hit) {
            self.select(Some(from));
            if moved && from != to {
                if let Err(e) = connection.send(format!("Noeb {} {}",number(from),number(to))) {
                    self.notice = e;
                }
            }
            return true;
        }
        if self.drag.is_some() { return true; }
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
                Ok(()) => self.pending = Some((get_time(),skill.name.clone())),
                Err(e) => self.notice = e,
            }
        }
        self.confirm = false;
        true
    }

    pub fn inventory_changed(&mut self) {
        if self.target.is_some() { self.confirm = false; }
    }

    pub(super) fn tooltip(&self, ui: &Ui) {
        let p = self.bounds();
        for (i,slot) in self.order.iter().skip(self.page()*PAGE).take(PAGE).enumerate() {
            let skill = &self.list[slot];
            if row(p,i).contains(mouse_position().into()) {
                let mut body = format!("等级 {} / {}    经验 {} / {}",skill.level,skill.limit,skill.exp,skill.next);
                if let Some(tech) = skill.techs.first() {
                    body.push_str(&format!("\n{}   MP {}\n{}",tech.name,tech.cost,tech.description));
                }
                ui.tooltip(&skill.name,&body);
            }
        }
    }

    pub fn draw(&self, ui: &Ui, bag: &Bag, mp: Option<i32>) {
        if !self.open { return; }
        let p = self.frame.place(panel());
        let x = p.x+PADDING+224.0;
        let w = p.w-2.0*PADDING-224.0;
        let used: i32 = self.list.values().map(|s| s.slots).sum();
        self.frame.draw(ui,p,1.0,&format!("人物技能    占用 {used} 格"),0.0);
        if let Some(n) = mp { ui.label(&format!("当前 MP  {n}"),x,p.y+29.0,19,SKYBLUE); }
        let page = self.page();
        let arrows = |y| {
            ui.button(arrow(p,y,false),"<",false);
            ui.button(arrow(p,y,true),">",false);
        };
        if self.list.len() > PAGE {
            arrows(388.0);
            ui.scrollbar(scroll_track(p),page,1,self.list.len().div_ceil(PAGE));
            ui.label_fmt(format_args!("{} / {}",page+1,self.list.len().div_ceil(PAGE)),p.x+PADDING+80.0,p.y+411.0,18,WHITE);
        }
        for (i,&slot) in self.order.iter().skip(page*PAGE).take(PAGE).enumerate() {
            let skill = &self.list[&slot];
            ui.formatted(format_args!("{:.6}  Lv.{}",skill.name,skill.level),
                |label| ui.button(row(p,i),label,Some(slot)==self.selected));
            if let Some(drag) = &self.drag { drag.highlight(row(p,i),drag.source == slot); }
        }
        let Some(slot) = self.selected else {
            ui.label("暂无技能，可向技能师学习",x,p.y+88.0,18,LIGHTGRAY);
            return;
        };
        let skill = &self.list[&slot];
        ui.label_fmt(format_args!("{}    等级 {} / {}",skill.name,skill.level,skill.limit),x,p.y+82.0,20,GOLD);
        ui.label_fmt(format_args!("经验 {} / {}    占用 {} 格",skill.exp,skill.next,skill.slots),x,p.y+114.0,18,WHITE);
        let Some(tech) = skill.techs.get(self.index) else {
            ui.label("暂无招式",x,p.y+165.0,18,LIGHTGRAY);
            return;
        };
        arrows(140.0);
        ui.label_fmt(format_args!("{:.*}",((w-100.0)/18.0) as usize,tech.name),x+50.0,p.y+163.0,18,WHITE);
        ui.spans(x,p.y+198.0,18,&[
            (&format!("招式 {}/{}    等级 {}    ",self.index+1,skill.techs.len(),tech.level),SKYBLUE),
            (&format!("MP {}",tech.cost),if mp.is_some_and(|n| n < tech.cost) { ORANGE } else { WHITE }),
        ]);
        for (i,line) in ui.wrap(&tech.description,w,17).iter().take(5).enumerate() {
            ui.label(line,x,p.y+228.0+i as f32*22.0,17,LIGHTGRAY);
        }
        if skill.item_target() {
            arrows(330.0);
            let target = bag.targets().find(|(s,_)| Some(*s)==self.target)
                .map(|(s,name)| format!("第 {} 格  {}",s-7,name)).unwrap_or_else(|| "背包没有物品".into());
            ui.label_fmt(format_args!("{:.*}",((w-100.0)/17.0) as usize,target),x+50.0,p.y+352.0,17,WHITE);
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
