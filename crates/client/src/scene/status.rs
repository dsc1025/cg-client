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

#[derive(Clone, Default)]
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
    fn apply(&mut self, op: &str, text: &str) -> Option<()> {
        match op {
            "kg" => self.points = integer(text.trim())?,
            "jv" => self.job = text.split_once(' ')?.1.to_owned(),
            "aPc" | "UU" => {
                let mut fields = text.split_terminator('|');
                let mask = match integer(fields.next()?)? {
                    1 => u32::MAX,
                    n => n as u32,
                };
                if op == "aPc" {
                    for (i, slot) in self.basic.iter_mut().enumerate() {
                        if mask & (2u32 << i) != 0 { *slot = Some(fields.next()?.parse().ok()?); }
                    }
                    if mask & (1 << 29) != 0 { self.name = fields.next()?.to_owned(); }
                    if mask & (1 << 30) != 0 { self.title = fields.next()?.to_owned(); }
                    if mask & (1 << 27) != 0 {
                        if let Some(value) = fields.next() { self.crystal = Some(value.parse().ok()?); }
                    }
                } else {
                    for (slot, bits) in self.detail.iter_mut().zip(DETAIL_BITS) {
                        if mask & bits == bits { *slot = Some(fields.next()?.parse().ok()?); }
                    }
                    if mask & 0x60000 == 0x60000 {
                        for slot in &mut self.extra { *slot = Some(fields.next()?.parse().ok()?); }
                    }
                }
                if fields.next().is_some() { return None; }
            }
            _ => return None,
        }
        Some(())
    }
}

#[derive(Default)]
pub struct Status {
    pub(super) frame: WindowFrame,
    player: Player,
    pub open: bool,
    confirm: Option<usize>,
    pending: Option<f64>,
    front: Option<bool>,
    row_pending: Option<f64>,
    titles: titles::Titles,
    notice: String,
}

fn value(n: Option<i32>) -> String {
    n.map_or_else(|| "—".into(), |v| v.to_string())
}


fn panel() -> Rect {
    let w = (screen_width()-24.0).clamp(540.0, 664.0);
    let h = CONTENT_TOP + 396.0 + PADDING;
    Rect::new((screen_width()-w)*0.5, (screen_height()-h)*0.5, w, h)
}

fn plus(p: Rect, i: usize) -> Rect {
    Rect::new(p.x+p.w/3.0-48.0, p.y+CONTENT_TOP+116.0+i as f32*27.0, 30.0, 25.0)
}

fn accept(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-162.0, p.y+p.h-PADDING-36.0, 76.0, 36.0) }
fn cancel(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-76.0, p.y+p.h-PADDING-36.0, 76.0, 36.0) }
fn title_button(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-80.0,p.y+CONTENT_TOP-5.0,80.0,26.0) }
fn position(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-214.0,p.y+CONTENT_TOP-5.0,128.0,26.0) }

impl Status {
    pub(super) fn editing(&self) -> bool { self.confirm.is_some() || self.titles.editing() }
    pub fn mp(&self) -> Option<i32> { self.player.basic[2] }
    pub(super) fn map_titles(&self) -> (&str,&str) {
        (self.titles.active(&self.player).unwrap_or(""), &self.player.title)
    }
    pub(super) fn gold(&self) -> Option<i32> { self.player.basic[26] }

    pub fn receive(&mut self, op: &str, text: &str) {
        if op == "Ov" {
            if let Some(row @ (0 | 1)) = integer(text.trim()) {
                self.front = Some(row == 1);
                if self.row_pending.take().is_some() { self.notice.clear(); }
            }
            return;
        }
        if op == "Sc" {
            if self.titles.receive(text).is_none() { log::warn!("Invalid title list"); }
            return;
        }
        let mut next = self.player.clone();
        if next.apply(op, text).is_none() {
            log::warn!("Invalid player status packet {op}");
            return;
        }
        if op == "kg" {
            self.confirm = None;
            if self.pending.take().is_some() {
                self.notice = if next.points < self.player.points { "加点成功" } else { "点数未减少" }.into();
            }
        }
        if op == "aPc" {
            if next.basic[4..9] != self.player.basic[4..9] { self.confirm = None; }
            if let (Some(old),Some(level)) = (self.player.basic[14],next.basic[14]) {
                if level > old { self.notice = format!("角色升至 Lv.{level}"); }
            }
            let mask = text.split('|').next().and_then(integer).unwrap_or(0);
            self.titles.acknowledge(if mask == 1 { -1 } else { mask }, &next);
        }
        self.player = next;
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.confirm = None;
        self.titles.close();
    }

    pub(super) fn bounds(&self) -> Rect { self.frame.place(panel()) }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection) -> bool {
        let p = self.frame.place(panel());
        let key = |k| input.keys_pressed.contains(&k);
        if self.frame.drag(input,p,1.0) { return true; }
        if self.pending.is_some_and(|t| get_time()-t > 10.0) {
            self.pending = None;
            self.notice = "加点回包超时，请核对点数".into();
        }
        if self.row_pending.is_some_and(|t| get_time()-t > 10.0) {
            self.row_pending = None;
            self.notice = "站位回包超时，请核对站位".into();
        }
        if self.titles.open && !clicked(input, WindowFrame::close(p,1.0)) {
            self.titles.update(p,input,connection,&self.player);
            return key(KeyCode::Escape) || p.contains(input.position.into());
        }
        if clicked(input, WindowFrame::close(p,1.0)) || key(KeyCode::Escape) {
            if self.confirm.is_some() && key(KeyCode::Escape) { self.confirm = None; }
            else { self.hide(); }
        } else if let Some(index) = self.confirm {
            if clicked(input, cancel(p)) { self.confirm = None; }
            else if clicked(input, accept(p)) {
                self.confirm = None;
                match connection.send(format!("IHw {index}")) {
                    Ok(()) => self.pending = Some(get_time()),
                    Err(e) => self.notice = e,
                }
            }
        } else if clicked(input,title_button(p)) {
            self.titles.show(self.player.basic[27]);
        } else if clicked(input,position(p)) && self.row_pending.is_none() && self.front.is_some() {
            match connection.send("ih".into()) {
                Ok(()) => self.row_pending = Some(get_time()),
                Err(e) => self.notice = e,
            }
        } else if self.player.points > 0 && self.pending.is_none() {
            self.confirm = (0..5).find(|&i| clicked(input, plus(p, i)));
        }
        !self.open || key(KeyCode::Escape) || p.contains(input.position.into())
    }

    pub(super) fn hud(&self, ui: &Ui) {
        if screen_width() < 680.0 { return; }
        for (i,(label,color)) in [("HP",MAROON),("MP",BLUE)].into_iter().enumerate() {
            self.meter(ui,Rect::new(screen_width()-190.0,8.0+i as f32*29.0,182.0,26.0),i*2,label,color);
        }
    }

    fn meter(&self, ui: &Ui, p: Rect, index: usize, name: &str, tint: Color) {
        let current = self.player.basic[index];
        let max = self.player.basic[index+1];
        let fraction = match (current, max) {
            (Some(n), Some(m)) if m > 0 => (n as f32 / m as f32).clamp(0.0, 1.0),
            _ => 0.0,
        };
        ui.progress(p,fraction,tint);
        ui.label(&format!("{name}   {} / {}",value(current),value(max)),p.x+9.0,p.y+20.0,18,WHITE);
    }

    pub fn draw(&self, ui: &Ui) {
        if !self.open { return; }
        let p = self.frame.place(panel());
        let data = &self.player;
        let b = &data.basic;
        let d = &data.detail;
        let col = p.w/3.0;
        self.frame.draw(ui,p,1.0,&format!("状态    {}    Lv.{}    {}",data.name,value(b[14]),data.job),0.0);
        if self.titles.open { self.titles.draw(ui,p,data); return; }
        let title = if !data.title.is_empty() && data.basic[27].is_none_or(|s| s < 0) {
            format!("自定称号  {}",data.title)
        } else { self.titles.current(data) };
        let limit = ((position(p).x-p.x-PADDING-6.0)/17.0) as usize;
        ui.label(&title.chars().take(limit).collect::<String>(),p.x+PADDING,p.y+CONTENT_TOP+14.0,17,LIGHTGRAY);
        let row_label = match (self.row_pending,self.front) {
            (Some(_),_) => "切换中…",
            (_,Some(true)) => "前排 → 后排",
            (_,Some(false)) => "后排 → 前排",
            _ => "站位未同步",
        };
        ui.button_sized(position(p),row_label,false,16);
        ui.button_sized(title_button(p),"称号",false,17);
        let half = (p.w-2.0*PADDING-12.0)*0.5;
        self.meter(ui,Rect::new(p.x+PADDING,p.y+CONTENT_TOP+26.0,half,28.0),0,"生命 HP",Color::from_rgba(157,55,69,255));
        self.meter(ui,Rect::new(p.x+PADDING+12.0+half,p.y+CONTENT_TOP+26.0,half,28.0),2,"魔力 MP",Color::from_rgba(36,94,158,255));
        ui.label(&format!("经验  {} / {}",value(b[12]),value(b[13])),p.x+PADDING,p.y+CONTENT_TOP+77.0,18,WHITE);
        ui.label(&format!("金币  {}",value(self.gold())),p.x+PADDING+12.0+half,p.y+CONTENT_TOP+77.0,18,GOLD);
        let row = |column: usize, i: usize, label: &str, v: Option<i32>| {
            let x = p.x+PADDING+column as f32*col;
            let spacing = if column == 2 { 23.0 } else { 27.0 };
            let y = p.y+CONTENT_TOP+135.0+i as f32*spacing;
            ui.label(label,x,y,18,LIGHTGRAY);
            ui.label(&value(v),x+74.0,y,18,WHITE);
        };
        for (i, name) in ["基础能力","战斗能力","修正与抗性"].iter().enumerate() {
            ui.label(name,p.x+PADDING+i as f32*col,p.y+CONTENT_TOP+106.0,19,SKYBLUE);
        }
        for i in 0..5 {
            row(0,i,BASE[i],b[4+i]);
            row(1,i,COMBAT[i],b[15+i]);
            if data.points > 0 && self.pending.is_none() && self.confirm.is_none() {
                ui.button(plus(p,i),"+",false);
            }
        }
        for (i,label) in ["耐力","灵巧","智力"].iter().enumerate() { row(0,5+i,label,b[9+i]); }
        row(1,5,"魅力",b[20]);
        row(1,6,"声望",b[21]);
        row(1,7,"受伤",d[11]);
        for (i,label) in RESIST.iter().enumerate() { row(2,i,label,d[i]); }
        let elements = format!("地 {}    水 {}    火 {}    风 {}",value(b[22]),value(b[23]),value(b[24]),value(b[25]));
        ui.label(&elements,p.x+PADDING,p.y+CONTENT_TOP+351.0,18,SKYBLUE);
        if let Some(i) = self.confirm {
            ui.label(&format!("{} +1？  剩余点数 {} → {}",BASE[i],data.points,data.points-1),
                p.x+PADDING,p.y+CONTENT_TOP+385.0,18,GOLD);
            ui.button(accept(p),"确认",true);
            ui.button(cancel(p),"取消",false);
        } else {
            let notice = match self.pending {
                Some(_) => "等待服务器确认",
                None => &self.notice,
            };
            ui.label(&format!("剩余点数  {}    {notice}",data.points),p.x+PADDING,p.y+CONTENT_TOP+385.0,18,GOLD);
        }
    }
}
