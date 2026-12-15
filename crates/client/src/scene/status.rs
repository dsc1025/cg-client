use macroquad::prelude::*;

use crate::ui::{WindowFrame, CONTENT_TOP, PADDING};
use crate::input::FrameInput;
use crate::network::{Connection, integer};
use crate::ui::{Ui, clicked};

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
    frame: WindowFrame,
    player: Player,
    pub open: bool,
    confirm: Option<usize>,
    pending: Option<f64>,
    notice: String,
    shortcut: bool,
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

impl Status {
    pub fn mp(&self) -> Option<i32> { self.player.basic[2] }

    pub fn receive(&mut self, op: &str, text: &str) {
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
        self.player = next;
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.confirm = None;
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection) -> bool {
        let p = self.frame.place(panel());
        let key = |k| input.keys_pressed.contains(&k);
        let ctrl = input.keys_down.contains(&KeyCode::LeftControl) || input.keys_down.contains(&KeyCode::RightControl);
        if !input.keys_down.contains(&KeyCode::W) { self.shortcut = false; }
        if ctrl && key(KeyCode::W) { self.shortcut = true; }
        if (ctrl && key(KeyCode::W)) || (!self.open && clicked(input, super::menu_slot(0))) {
            if self.open { self.hide(); } else { self.open = true; }
            return true;
        }
        if !self.open { return self.shortcut; }
        if self.frame.drag(input,p,1.0) { return true; }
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
        } else if self.player.points > 0 && self.pending.is_none() {
            self.confirm = (0..5).find(|&i| clicked(input, plus(p, i)));
        }
        !self.open || self.shortcut || key(KeyCode::Escape) || p.contains(input.position.into())
    }

    fn meter(&self, ui: &Ui, p: Rect, index: usize, name: &str, tint: Color) {
        let current = self.player.basic[index];
        let max = self.player.basic[index+1];
        let fraction = match (current, max) {
            (Some(n), Some(m)) if m > 0 => (n as f32 / m as f32).clamp(0.0, 1.0),
            _ => 0.0,
        };
        draw_rectangle(p.x,p.y,p.w,p.h,Color::from_rgba(8,15,24,255));
        draw_rectangle(p.x,p.y,p.w*fraction,p.h,tint);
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
        let title = if data.title.is_empty() { "无" } else { &data.title };
        ui.label(&format!("自定义称号  {title}"),p.x+PADDING,p.y+CONTENT_TOP+14.0,17,LIGHTGRAY);
        let half = (p.w-2.0*PADDING-12.0)*0.5;
        self.meter(ui,Rect::new(p.x+PADDING,p.y+CONTENT_TOP+26.0,half,28.0),0,"生命 HP",Color::from_rgba(157,55,69,255));
        self.meter(ui,Rect::new(p.x+PADDING+12.0+half,p.y+CONTENT_TOP+26.0,half,28.0),2,"魔力 MP",Color::from_rgba(36,94,158,255));
        ui.label(&format!("经验  {} / {}",value(b[12]),value(b[13])),p.x+PADDING,p.y+CONTENT_TOP+77.0,18,WHITE);
        ui.label(&format!("金币  {}",value(b[26])),p.x+PADDING+12.0+half,p.y+CONTENT_TOP+77.0,18,GOLD);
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
            ui.label(&format!("消耗 1 点增加{}？",BASE[i]),p.x+PADDING,p.y+CONTENT_TOP+385.0,19,GOLD);
            ui.button(accept(p),"确认",true);
            ui.button(cancel(p),"取消",false);
        } else {
            let notice = match self.pending {
                Some(time) if get_time()-time > 10.0 => "未收到加点结果，请重新登录核对",
                Some(_) => "等待服务器确认",
                None => &self.notice,
            };
            ui.label(&format!("剩余点数  {}    {notice}",data.points),p.x+PADDING,p.y+CONTENT_TOP+385.0,18,GOLD);
        }
    }
}
