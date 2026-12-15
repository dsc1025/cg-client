use cg_core::{coords::Tile, resources::Resources};
use macroquad::prelude::*;

use super::assets::{Key, Textures};
use crate::{input::FrameInput, network::{Connection, integer, number}, ui::{Ui, clicked}};

const FIRST: usize = 8;
const END: usize = FIRST + 20;

struct Item {
    name: String,
    detail: String,
    level: i32,
    count: i32,
    icon: Option<Key>,
}

#[derive(Default)]
pub struct Bag {
    slots: [Option<Item>; END],
    icons: Textures,
    pub open: bool,
    selected: Option<usize>,
    drag: Option<usize>,
    targeting: Option<f64>,
    confirm: bool,
    notice: String,
}

fn unpack(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\c", ",").replace("\\z", "|").replace("\\y", "\\")
}

fn panel() -> Rect {
    let w = (screen_width()-16.0).clamp(568.0, 696.0);
    Rect::new((screen_width()-w)*0.5, (screen_height()-396.0)*0.5, w, 396.0)
}
fn cell(p: Rect, slot: usize) -> Rect {
    let i = slot-FIRST;
    Rect::new(p.x+16.0+(i%5) as f32*59.0, p.y+64.0+(i/5) as f32*59.0, 56.0, 56.0)
}
fn close(p: Rect) -> Rect { Rect::new(p.x+p.w-78.0,p.y+12.0,62.0,34.0) }
fn action(p: Rect) -> Rect { Rect::new(p.x+p.w-148.0,p.y+342.0,132.0,38.0) }

impl Bag {
    pub fn targets(&self) -> impl Iterator<Item = (i32, &str)> {
        self.slots.iter().enumerate().skip(FIRST)
            .filter_map(|(i, item)| Some((i as i32, item.as_ref()?.name.as_str())))
    }

    fn reset_selection(&mut self) {
        self.selected = None;
        self.drag = None;
        self.targeting = None;
        self.confirm = false;
        self.notice.clear();
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.reset_selection();
    }

    pub fn receive(&mut self, op: &str, text: &str, resources: &mut Resources) -> Option<()> {
        match op {
            "rU" => {
                let fields: Vec<_> = text.split('|').collect();
                let mut changes = Vec::new();
                let records = fields.chunks_exact(14);
                if !records.remainder().is_empty() { return None; }
                for f in records {
                    let slot = f[0].parse::<usize>().ok()?;
                    if slot >= END { return None; }
                    let item = if f[1..].iter().all(|s| s.is_empty()) {
                        None
                    } else {
                        let id = f[4].parse::<i32>().ok()?;
                        let icon = if id > 0 {
                            resources.picture_by_serial(id as u32).ok().flatten().map(|pic| pic.key)
                        } else { None };
                        Some(Item {
                            name: unpack(f[1]),
                            detail: format!("{}\n{}", unpack(f[3]), unpack(f[13])).trim().to_owned(),
                            level: f[8].parse().ok()?,
                            count: f[12].parse::<i32>().ok()?.max(1),
                            icon,
                        })
                    };
                    changes.push((slot, item));
                }
                for (slot, item) in changes {
                    if self.selected == Some(slot) { self.reset_selection(); }
                    self.slots[slot] = item;
                }
            }
            "vWpn" => {
                let mut args = text.split_whitespace();
                let a = integer(args.next()?)? as usize;
                let b = integer(args.next()?)? as usize;
                if a >= END || b >= END { return None; }
                self.slots.swap(a,b);
                if self.selected == Some(a) || self.selected == Some(b) { self.reset_selection(); }
            }
            "LY" => {
                if self.targeting.take().is_some() {
                    self.confirm = true;
                    self.notice = "确认对自己使用？Esc 取消".into();
                }
            }
            _ => return None,
        }
        Some(())
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection,
                  resources: &mut Resources, tile: Option<Tile>) -> bool {
        let p = panel();
        let key = |k| input.keys_pressed.contains(&k);
        let ctrl = input.keys_down.contains(&KeyCode::LeftControl) || input.keys_down.contains(&KeyCode::RightControl);
        if (ctrl && key(KeyCode::R)) || (!self.open && clicked(input,super::menu_slot(2))) {
            if self.open { self.hide(); return true; }
            self.open = true;
        } else if !self.open {
            return false;
        } else if clicked(input,close(p)) || key(KeyCode::Escape) {
            if key(KeyCode::Escape) && (self.confirm || self.targeting.is_some()) { self.reset_selection(); }
            else { self.hide(); }
            return true;
        }
        self.icons.begin();
        for item in self.slots[FIRST..].iter().flatten() {
            if let Some(key) = item.icon { self.icons.prepare(key, resources); }
        }
        if self.targeting.is_some_and(|start| get_time()-start > 8.0) {
            self.targeting = None;
            self.notice = "目标请求超时".into();
        }
        let hovered = (FIRST..END).find(|&i| cell(p,i).contains(input.position.into()));
        if let Some(slot) = hovered {
            if input.left.pressed || input.right.pressed {
                self.reset_selection();
                if self.slots[slot].is_some() {
                    self.selected = Some(slot);
                    if input.left.pressed { self.drag = Some(slot); }
                }
            }
        }
        if input.left.released {
            if let (Some(a), Some(b)) = (self.drag.take(), hovered) {
                if a != b {
                    self.reset_selection();
                    if let Err(e) = connection.send(format!("yi {} {} -1",number(a as i32),number(b as i32))) {
                        self.notice = e;
                    }
                    return true;
                }
            }
        }
        if let Some(slot) = self.selected {
            let right = input.right.pressed && hovered == Some(slot);
            if self.targeting.is_none() && (right || clicked(input,action(p))) {
                if let Some(pos) = tile {
                    if self.confirm {
                        self.reset_selection();
                        if let Err(e) = connection.send(format!("iVfo {} {} {} 0",
                            number(pos.x),number(pos.y),number(slot as i32))) { self.notice = e; }
                    } else {
                        match connection.send("as".into()) {
                            Ok(()) => {
                                self.targeting = Some(get_time());
                                self.notice = "正在获取使用目标".into();
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                } else { self.notice = "请停下后再使用".into(); }
            }
        }
        true
    }

    pub fn draw(&self, ui: &Ui) {
        if !self.open { return; }
        let p = panel();
        draw_rectangle(0.0,0.0,screen_width(),screen_height(),Color::new(0.0,0.0,0.0,0.32));
        draw_rectangle(p.x,p.y,p.w,p.h,Color::from_rgba(17,29,44,252));
        draw_rectangle_lines(p.x,p.y,p.w,p.h,2.0,SKYBLUE);
        let used = self.slots[FIRST..].iter().flatten().count();
        ui.label(&format!("背包    {used} / 20"),p.x+16.0,p.y+38.0,24,GOLD);
        ui.button(close(p),"关闭",false);
        for i in FIRST..END {
            let r = cell(p,i);
            let hover = r.contains(mouse_position().into());
            let border = if self.selected == Some(i) { GOLD } else if hover { SKYBLUE } else { DARKGRAY };
            draw_rectangle(r.x,r.y,r.w,r.h,Color::from_rgba(8,15,24,255));
            draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0,border);
            let Some(item) = &self.slots[i] else { continue };
            if let Some(icon) = item.icon.and_then(|k| self.icons.get(k)) {
                let size = icon.texture.size();
                let fit = size*(48.0/size.x.max(size.y)).min(1.0);
                draw_texture_ex(&icon.texture,r.x+28.0-fit.x*0.5,r.y+28.0-fit.y*0.5,WHITE,
                    DrawTextureParams { dest_size: Some(fit), ..Default::default() });
            } else {
                ui.label(&item.name.chars().take(2).collect::<String>(),r.x+6.0,r.y+30.0,19,WHITE);
            }
            if item.count > 1 {
                let n = item.count.to_string();
                let x = r.x+52.0-ui.width(&n,17);
                draw_rectangle(x-2.0,r.y+35.0,r.x+54.0-x,19.0,Color::new(0.0,0.0,0.0,0.8));
                ui.label(&n,x,r.y+51.0,17,WHITE);
            }
        }
        ui.label("左键查看或拖动    右键使用",p.x+16.0,p.y+325.0,17,LIGHTGRAY);
        ui.label(&self.notice,p.x+16.0,p.y+368.0,17,GOLD);
        let x = p.x+328.0;
        if let Some(item) = self.selected.and_then(|i| self.slots[i].as_ref()) {
            let text = format!("{}\n等级 {}    数量 {}\n{}",item.name,item.level,item.count,item.detail);
            let mut y = p.y+83.0;
            let mut line = String::new();
            for ch in text.chars().chain(std::iter::once('\n')) {
                if ch == '\n' || ui.width(&line,18)+ui.width(&ch.to_string(),18) > p.w-346.0 {
                    ui.label(&line,x,y,18,if y == p.y+83.0 { GOLD } else { WHITE });
                    line.clear();
                    y += 23.0;
                    if y > p.y+326.0 { break; }
                }
                if ch != '\n' { line.push(ch); }
            }
            if self.targeting.is_none() {
                ui.button(action(p),if self.confirm { "确认使用" } else { "对自己使用" },self.confirm);
            }
        } else {
            ui.label("选择物品查看详情",x,p.y+83.0,19,SKYBLUE);
        }
    }
}
