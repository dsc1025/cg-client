use macroquad::prelude::*;

use crate::ui::{WindowFrame, CONTENT_TOP, PADDING};
use crate::input::FrameInput;
use crate::network::{Connection, integer};
use crate::ui::{Ui, clicked};
mod titles;

const BASE: [&str; 5] = ["体力", "力量", "强度", "速度", "魔法"];
const COMBAT: [&str; 5] = ["攻击", "防御", "敏捷", "精神", "回复"];
const RESIST: [&str; 10] = ["必杀", "反击", "命中", "闪躲", "抗毒", "抗昏睡", "抗石化", "抗酒醉", "抗混乱", "抗遗忘"];
const DETAIL_BITS: [u32; 18] = [
    2, 6, 14, 16, 48, 112, 240, 496, 1008, 2032, 0x800, 0x1000, 0x3000,
    0x4000, 0xc000, 0x10000, 0x20000, 0x40000,
];

#[derive(Default)]
struct Player {
    name: String,
    title: String,
    job: String,
    points: i32,
    basic: [Option<i32>; 28],
    detail: [Option<i32>; 18],
    extra: [Option<i32>; 6],
    crystal: Option<i32>,
}

impl Player {
    fn apply(&mut self, op: &str, text: &str) -> Option<u32> {
        let mut mask = 0;
        match op {
            "kg" => self.points = integer(text.trim())?,
            "jv" => text.split_once(' ')?.1.clone_into(&mut self.job),
            "aPc" | "UU" => {
                let mut fields = text.split_terminator('|');
                mask = match integer(fields.next()?)? {
                    1 => u32::MAX,
                    n => n as u32,
                };
                if op == "aPc" {
                    let mut basic = self.basic;
                    for (i, slot) in basic.iter_mut().enumerate() {
                        if mask & (2u32 << i) != 0 { *slot = Some(fields.next()?.parse().ok()?); }
                    }
                    let name = if mask & (1 << 29) != 0 { Some(fields.next()?) } else { None };
                    let title = if mask & (1 << 30) != 0 { Some(fields.next()?) } else { None };
                    let crystal = if mask & (1 << 27) != 0 {
                        fields.next().map(str::parse::<i32>).transpose().ok()?
                    } else { None };
                    if fields.next().is_some() { return None; }
                    self.basic = basic;
                    if let Some(name) = name { name.clone_into(&mut self.name); }
                    if let Some(title) = title { title.clone_into(&mut self.title); }
                    if let Some(value) = crystal { self.crystal = Some(value); }
                } else {
                    let mut detail = self.detail;
                    let mut extra = self.extra;
                    for (slot, bits) in detail.iter_mut().zip(DETAIL_BITS) {
                        if mask & bits == bits { *slot = Some(fields.next()?.parse().ok()?); }
                    }
                    if mask & 0x60000 == 0x60000 {
                        for slot in &mut extra { *slot = Some(fields.next()?.parse().ok()?); }
                    }
                    if fields.next().is_some() { return None; }
                    self.detail = detail;
                    self.extra = extra;
                }
            }
            _ => return None,
        }
        Some(mask)
    }
}

#[derive(Default)]
pub struct Status {
    pub(super) frame: WindowFrame,
    player: Player,
    pub open: bool,
    allocation: std::collections::VecDeque<usize>,
    held_point: Option<(usize,bool,f64)>,
    pending: Option<f64>,
    allocated: [usize;5],
    front: Option<bool>,
    row_pending: Option<f64>,
    titles: titles::Titles,
    notice: String,
}

struct Value(Option<i32>);

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(n) => write!(f, "{n}"),
            None => f.write_str("—"),
        }
    }
}


fn panel() -> Rect {
    let w = (screen_width()-24.0).clamp(540.0, 664.0);
    let h = CONTENT_TOP + 396.0 + PADDING;
    Rect::new((screen_width()-w)*0.5, (screen_height()-h)*0.5, w, h)
}

fn plus(p: Rect, i: usize) -> Rect {
    Rect::new(p.x+p.w/3.0-16.0, p.y+CONTENT_TOP+116.0+i as f32*27.0, 26.0, 25.0)
}

fn minus(p: Rect, i: usize) -> Rect {
    let mut r = plus(p,i);
    r.x -= 30.0;
    r
}

fn accept(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-162.0, p.y+p.h-PADDING-36.0, 76.0, 36.0) }
fn cancel(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-76.0, p.y+p.h-PADDING-36.0, 76.0, 36.0) }
fn title_button(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-80.0,p.y+CONTENT_TOP,80.0,26.0) }
fn position(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-214.0,p.y+CONTENT_TOP,128.0,26.0) }

impl Status {
    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn automation_name(&self) -> &str { &self.player.name }

    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn automation_value(&self, field:&str) -> Option<i32> {
        match field {
            "hp" => self.player.basic[0], "mp" => self.mp(), "gold" => self.gold(),
            "level" => self.level(), "points" => Some(self.player.points), _ => None,
        }
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn snapshot(&self) -> cg_pipe::Value {
        let p = &self.player;
        cg_pipe::json!({"name":p.name,"job":p.job,"level":self.level(),"hp":p.basic[0],
            "max_hp":p.basic[1],"mp":self.mp(),"max_mp":p.basic[3],"gold":self.gold(),
            "points":p.points,"open":self.open})
    }

    pub(super) fn editing(&self) -> bool { !self.allocation.is_empty() || self.titles.editing() }
    pub(super) fn injury_and_souls(&self) -> (Option<i32>,Option<i32>) {
        (self.player.detail[11],self.player.detail[13])
    }
    pub(super) fn level(&self) -> Option<i32> { self.player.basic[14] }
    pub(super) fn balances(&self) -> [Option<i32>;3] { [self.player.basic[0],self.mp(),self.gold()] }
    pub fn mp(&self) -> Option<i32> { self.player.basic[2] }
    pub(super) fn map_titles(&self) -> (&str,&str) {
        (self.titles.active(&self.player).unwrap_or(""), &self.player.title)
    }
    pub(super) fn gold(&self) -> Option<i32> { self.player.basic[26] }

    fn stop_allocation(&mut self, notice: &str) {
        self.held_point = None;
        self.pending = None;
        self.allocation.clear();
        self.allocated = [0;5];
        self.notice = notice.into();
    }

    fn submit_next(&mut self, connection: &Connection) {
        let Some(index) = self.allocation.front() else {
            self.stop_allocation("加点成功");
            return;
        };
        match connection.send(format!("IHw {index}")) {
            Ok(()) => self.pending = Some(get_time()),
            Err(e) => self.stop_allocation(&e),
        }
    }

    pub fn receive(&mut self, op: &str, text: &str, connection: &Connection, ops: &mut super::messages::operations::Operations) {
        if op == "Ov" {
            if let Some(row @ (0 | 1)) = integer(text.trim()) {
                let previous = self.front.replace(row == 1);
                if let Some(sent) = self.row_pending.take() {
                    self.notice.clear();
                    if get_time()-sent <= 10.0 && previous != self.front {
                        let label = if row == 1 { "前排" } else { "后排" };
                        ops.action(format!("已切换至{label}。"),SKYBLUE);
                    }
                }
            }
            return;
        }
        if op == "Sc" {
            if self.titles.receive(text).is_none() { log::warn!("Invalid title list"); }
            return;
        }
        let points = self.player.points;
        let level = self.player.basic[14];
        let base = [4, 5, 6, 7, 8].map(|i| self.player.basic[i]);
        let Some(mask) = self.player.apply(op, text) else {
            log::warn!("Invalid player status packet {op}");
            return;
        };
        if op == "kg" {
            if let Some(time) = self.pending {
                if get_time()-time > 10.0 {
                    self.stop_allocation("加点超时，已停止后续分配，请核对点数");
                } else if points.checked_sub(1) == Some(self.player.points) {
                    if let Some(i) = self.allocation.pop_front() { self.allocated[i] += 1; }
                    if self.allocation.is_empty() {
                        let changes = BASE.iter().zip(self.allocated).filter(|(_,n)| *n > 0)
                            .map(|(name,n)| format!("{name} +{n}")).collect::<Vec<_>>();
                        ops.action(format!("加点成功，{}。",changes.join("、")),GREEN);
                    }
                    self.submit_next(connection);
                } else {
                    self.stop_allocation("加点中断，已生效的点数保留，请核对属性");
                }
            } else if !self.allocation.is_empty() && points != self.player.points {
                self.stop_allocation("剩余点数已变化，请重新分配");
            }
        }
        if op == "aPc" {
            if self.pending.is_none() && !self.allocation.is_empty() && base != self.player.basic[4..9] {
                self.stop_allocation("属性已变化，请重新分配");
            }
            if let (Some(old),Some(level)) = (level,self.player.basic[14]) {
                if level > old { self.notice = format!("角色升至 Lv.{level}"); }
            }
            if let Some(text) = self.titles.acknowledge(mask as i32, &self.player) {
                ops.action(text,SKYBLUE);
            }
        }
    }

    pub fn hide(&mut self) {
        self.held_point = None;
        self.open = false;
        if self.pending.is_none() { self.allocation.clear(); }
        self.titles.close();
    }

    pub(super) fn bounds(&self) -> Rect { self.frame.place(panel()) }

    fn point_input(&mut self, input: &FrameInput, p: Rect) -> Option<(usize,bool)> {
        let now = get_time();
        let (i,add,delay) = if input.left.pressed {
            let i = (0..5).find(|&i| clicked(input,plus(p,i)) || clicked(input,minus(p,i)))?;
            (i,clicked(input,plus(p,i)),0.4)
        } else {
            let (i,add,next) = self.held_point?;
            let button = if add { plus(p,i) } else { minus(p,i) };
            if !button.contains(input.position.into()) {
                self.held_point = None;
                return None;
            }
            if now < next { return None; }
            (i,add,0.08)
        };
        self.held_point = Some((i,add,now+delay));
        Some((i,add))
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection) -> bool {
        let p = self.frame.place(panel());
        let key = |k| input.keys_pressed.contains(&k);
        if !input.left.down || input.left.pressed || key(KeyCode::Escape) { self.held_point = None; }
        if self.frame.drag(input,p,1.0) { return true; }
        if self.pending.is_some_and(|t| get_time()-t > 10.0) {
            self.stop_allocation("加点超时，已停止后续分配，请核对点数");
        }
        if self.row_pending.is_some_and(|t| get_time()-t > 10.0) {
            self.row_pending = None;
            self.notice = "站位回包超时，请核对站位".into();
        }
        if self.titles.open && !clicked(input, WindowFrame::close(p,1.0)) {
            self.titles.update(p,input,connection,&self.player);
            return key(KeyCode::Escape) || p.contains(input.position.into());
        }
        if self.pending.is_some() { return true; }
        if clicked(input, WindowFrame::close(p,1.0)) || key(KeyCode::Escape) {
            if !self.allocation.is_empty() && key(KeyCode::Escape) { self.allocation.clear(); }
            else { self.hide(); }
        } else if let Some((i,add)) = self.point_input(input,p) {
            if add && self.player.points > self.allocation.len() as i32 {
                self.allocation.push_back(i);
                self.notice.clear();
                if self.player.points == self.allocation.len() as i32 { self.held_point = None; }
            } else if !add {
                if let Some(pos) = self.allocation.iter().rposition(|&v| v == i) {
                    self.allocation.remove(pos);
                }
                if !self.allocation.contains(&i) { self.held_point = None; }
            } else {
                self.held_point = None;
            }
        } else if !self.allocation.is_empty() {
            if clicked(input,cancel(p)) { self.allocation.clear(); }
            else if clicked(input,accept(p)) { self.submit_next(connection); }
        } else if clicked(input,title_button(p)) {
            self.titles.show(self.player.basic[27]);
        } else if clicked(input,position(p)) && self.row_pending.is_none() && self.front.is_some() {
            match connection.send("ih".into()) {
                Ok(()) => self.row_pending = Some(get_time()),
                Err(e) => self.notice = e,
            }
        }
        !self.open || key(KeyCode::Escape) || p.contains(input.position.into())
    }

    pub(super) fn hud_rect() -> Option<Rect> {
        (screen_width() >= 420.0).then(|| Rect::new(screen_width()-150.0-8.0,37.0,150.0,55.0))
    }

    pub(super) fn hud(&self, ui: &Ui) {
        let Some(p) = Self::hud_rect() else { return };
        for (i,(label,color)) in [("HP",MAROON),("MP",BLUE)].into_iter().enumerate() {
            self.meter(ui,Rect::new(p.x,p.y+i as f32*29.0,p.w,26.0),i*2,label,color,128);
        }
    }

    fn meter(&self, ui: &Ui, p: Rect, index: usize, name: &str, tint: Color, background_alpha: u8) {
        let current = self.player.basic[index];
        let max = self.player.basic[index+1];
        let fraction = match (current, max) {
            (Some(n), Some(m)) if m > 0 => (n as f32 / m as f32).clamp(0.0, 1.0),
            _ => 0.0,
        };
        ui.progress_with_alpha(p,fraction,tint,background_alpha);
        ui.label_fmt(format_args!("{name}   {} / {}",Value(current),Value(max)),p.x+9.0,p.y+20.0,18,WHITE);
    }

    pub fn draw(&self, ui: &Ui) {
        if !self.open { return; }
        let p = self.frame.place(panel());
        let data = &self.player;
        let b = &data.basic;
        let d = &data.detail;
        let col = p.w/3.0;
        ui.formatted(format_args!("状态    {}    Lv.{}    {}",data.name,Value(b[14]),data.job),
            |text| self.frame.draw(ui,p,1.0,text,0.0));
        if self.titles.open { self.titles.draw(ui,p,data); return; }
        let title = if !data.title.is_empty() && data.basic[27].is_none_or(|s| s < 0) {
            format!("自定称号  {}",data.title)
        } else { self.titles.current(data) };
        let limit = ((position(p).x-p.x-PADDING-6.0)/17.0) as usize;
        let end = title.char_indices().nth(limit).map_or(title.len(), |(i,_)| i);
        ui.label(&title[..end],p.x+PADDING,p.y+CONTENT_TOP+19.0,17,LIGHTGRAY);
        let row_label = match (self.row_pending,self.front) {
            (Some(_),_) => "切换中…",
            (_,Some(true)) => "前排 → 后排",
            (_,Some(false)) => "后排 → 前排",
            _ => "站位未同步",
        };
        ui.button_sized(position(p),row_label,false,16);
        ui.button_sized(title_button(p),"称号",false,17);
        let half = (p.w-2.0*PADDING-12.0)*0.5;
        self.meter(ui,Rect::new(p.x+PADDING,p.y+CONTENT_TOP+31.0,half,28.0),0,"生命 HP",Color::from_rgba(157,55,69,255),255);
        self.meter(ui,Rect::new(p.x+PADDING+12.0+half,p.y+CONTENT_TOP+31.0,half,28.0),2,"魔力 MP",Color::from_rgba(36,94,158,255),255);
        ui.label_fmt(format_args!("经验  {} / {}",Value(b[12]),Value(b[13])),p.x+PADDING,p.y+CONTENT_TOP+77.0,18,WHITE);
        ui.label_fmt(format_args!("金币  {}",Value(self.gold())),p.x+PADDING+12.0+half,p.y+CONTENT_TOP+77.0,18,GOLD);
        let row = |column: usize, i: usize, label: &str, v: Option<i32>| {
            let x = p.x+PADDING+column as f32*col;
            let spacing = if column == 2 { 23.0 } else { 27.0 };
            let y = p.y+CONTENT_TOP+135.0+i as f32*spacing;
            ui.label(label,x,y,18,LIGHTGRAY);
            ui.label_fmt(format_args!("{}",Value(v)),x+74.0,y,18,WHITE);
        };
        for (i, name) in ["基础能力","战斗能力","修正与抗性"].iter().enumerate() {
            ui.label(name,p.x+PADDING+i as f32*col,p.y+CONTENT_TOP+106.0,19,SKYBLUE);
        }
        let remaining = data.points - self.allocation.len() as i32;
        for i in 0..5 {
            let added = self.allocation.iter().filter(|&&v| v == i).count() as i32;
            let preview = added > 0 && self.pending.is_none();
            let y = p.y+CONTENT_TOP+135.0+i as f32*27.0;
            ui.label(BASE[i],p.x+PADDING,y,18,LIGHTGRAY);
            let amount = if preview { b[4+i].map(|v| v.saturating_add(added)) } else { b[4+i] };
            ui.label_fmt(format_args!("{}",Value(amount)),p.x+PADDING+54.0,y,18,if preview { GOLD } else { WHITE });
            row(1,i,COMBAT[i],b[15+i]);
            if preview { ui.button_sized(minus(p,i),"-",false,18); }
            if remaining > 0 && self.pending.is_none() { ui.button_sized(plus(p,i),"+",false,18); }
        }
        for (i,label) in ["耐力","灵巧","智力"].iter().enumerate() { row(0,5+i,label,b[9+i]); }
        row(1,5,"魅力",b[20]);
        row(1,6,"声望",b[21]);
        row(1,7,"受伤",d[11]);
        for (i,label) in RESIST.iter().enumerate() { row(2,i,label,d[i]); }
        ui.label_fmt(format_args!("地 {}    水 {}    火 {}    风 {}",Value(b[22]),Value(b[23]),Value(b[24]),Value(b[25])),
            p.x+PADDING,p.y+CONTENT_TOP+351.0,18,SKYBLUE);
        if self.pending.is_some() {
            ui.label_fmt(format_args!("正在加点，尚有 {} 点待确认",self.allocation.len()),
                p.x+PADDING,p.y+CONTENT_TOP+385.0,18,GOLD);
        } else if !self.allocation.is_empty() {
            ui.label_fmt(format_args!("已分配 {} 点    剩余 {} 点",self.allocation.len(),remaining),
                p.x+PADDING,p.y+CONTENT_TOP+385.0,18,GOLD);
            ui.button(accept(p),"确认",true);
            ui.button(cancel(p),"取消",false);
        } else {
            ui.label_fmt(format_args!("剩余点数  {}    {}",data.points,self.notice),p.x+PADDING,p.y+CONTENT_TOP+385.0,18,GOLD);
        }
    }
}
