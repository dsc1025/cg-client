use cg_core::{coords::Tile, resources::Resources};
use macroquad::prelude::*;

use super::assets::{Key, Textures};
use crate::ui::{WindowFrame, CONTENT_TOP, PADDING};
use crate::{input::FrameInput, network::{Connection, integer, number}, ui::{PanelLayout, Ui, clicked}};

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
    frame: WindowFrame,
    slots: [Option<Item>; END],
    icons: Textures,
    pub open: bool,
    selected: Option<usize>,
    drag: Option<(usize, Vec2)>,
    targeting: Option<f64>,
    confirm: bool,
    notice: String,
}

fn unpack(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\c", ",").replace("\\z", "|").replace("\\y", "\\")
}

struct BagLayout {
    panel: PanelLayout,
    close: Rect,
    action: Rect,
    cells: [Rect; END - FIRST],
    details: Rect,
}

impl BagLayout {
    fn new(frame: &WindowFrame) -> Self {
        let width = 696.0;
        let mut panel = PanelLayout::centered(width, 396.0);
        panel.bounds = frame.place(panel.bounds);
        let close = WindowFrame::close(panel.bounds,panel.scale);
        let action = panel.rect(width - PADDING - 132.0, 396.0 - PADDING - 38.0, 132.0, 38.0);
        let cells = std::array::from_fn(|i| panel.rect(PADDING + (i % 5) as f32 * 59.0,
            CONTENT_TOP + (i / 5) as f32 * 59.0, 56.0, 56.0));
        let details = panel.rect(332.0, CONTENT_TOP, width - 332.0 - PADDING, 262.0);
        Self { panel, close, action, cells, details }
    }

    fn slot_at(&self, position: (f32, f32)) -> Option<usize> {
        self.cells.iter().position(|cell| cell.contains(position.into())).map(|i| FIRST + i)
    }
}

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
        let key = |k| input.keys_pressed.contains(&k);
        let was_open = self.open;
        let ctrl = input.keys_down.contains(&KeyCode::LeftControl) || input.keys_down.contains(&KeyCode::RightControl);
        if (ctrl && key(KeyCode::R)) || (!self.open && clicked(input,super::menu_slot(2))) {
            if self.open { self.hide(); return true; }
            self.reset_selection();
            self.open = true;
        } else if !self.open {
            return false;
        }
        let layout = BagLayout::new(&self.frame);
        if self.frame.drag(input,layout.panel.bounds,layout.panel.scale) { return true; }
        if clicked(input,layout.close) || key(KeyCode::Escape) {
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
        if !input.left.down && !input.left.released { self.drag = None; }
        let capture = !was_open || self.drag.is_some() || layout.panel.bounds.contains(input.position.into());
        let hovered = layout.slot_at(input.position);
        if let Some(slot) = hovered {
            if input.left.pressed || input.right.pressed {
                self.reset_selection();
                if self.slots[slot].is_some() {
                    self.selected = Some(slot);
                    if input.left.pressed { self.drag = Some((slot, input.position.into())); }
                }
            }
        }
        if input.left.released {
            if let (Some((a, _)), Some(b)) = (self.drag.take(), hovered) {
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
            if self.targeting.is_none() && (right || clicked(input,layout.action)) {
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
        capture
    }

    pub fn draw(&self, ui: &Ui) {
        if !self.open { return; }
        let layout = BagLayout::new(&self.frame);
        let p = layout.panel.bounds;
        let s = layout.panel.scale;
        let font = |size| layout.panel.font_size(size);
        let hovered = layout.slot_at(mouse_position());
        let used = self.slots[FIRST..].iter().flatten().count();
        self.frame.draw(ui,p,s,&format!("背包    {used} / 20"),0.0);
        for i in FIRST..END {
            let r = layout.cells[i-FIRST];
            let hover = hovered == Some(i);
            let border = if self.selected == Some(i) { GOLD } else if hover { SKYBLUE } else { DARKGRAY };
            draw_rectangle(r.x,r.y,r.w,r.h,Color::from_rgba(8,15,24,255));
            draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*s,border);
            let Some(item) = &self.slots[i] else { continue };
            if let Some(icon) = item.icon.and_then(|k| self.icons.get(k)) {
                let size = icon.texture.size();
                let fit = size*(48.0/size.x.max(size.y)).min(1.0)*s;
                draw_texture_ex(&icon.texture,r.x+r.w*0.5-fit.x*0.5,r.y+r.h*0.5-fit.y*0.5,WHITE,
                    DrawTextureParams { dest_size: Some(fit), ..Default::default() });
            } else {
                ui.label(&item.name.chars().take(2).collect::<String>(),r.x+6.0*s,r.y+30.0*s,font(19),WHITE);
            }
            if item.count > 1 {
                let n = item.count.to_string();
                let x = r.x+52.0*s-ui.width(&n,font(17));
                draw_rectangle(x-2.0*s,r.y+35.0*s,r.x+54.0*s-x,19.0*s,Color::new(0.0,0.0,0.0,0.8));
                ui.label(&n,x,r.y+51.0*s,font(17),WHITE);
            }
        }
        ui.label("左键查看或拖动    右键使用",p.x+PADDING*s,p.y+325.0*s,font(17),LIGHTGRAY);
        ui.label(&self.notice,p.x+PADDING*s,p.y+364.0*s,font(17),GOLD);
        let x = layout.details.x;
        let first_line = layout.details.y + 19.0*s;
        let size = font(18);
        if let Some(item) = self.selected.and_then(|i| self.slots[i].as_ref()) {
            let text = format!("{}\n等级 {}    数量 {}\n{}",item.name,item.level,item.count,item.detail);
            let mut y = first_line;
            let mut line = String::new();
            for ch in text.chars().chain(std::iter::once('\n')) {
                if ch == '\n' || ui.width(&line,size)+ui.width(&ch.to_string(),size) > layout.details.w {
                    ui.label(&line,x,y,size,if y == first_line { GOLD } else { WHITE });
                    line.clear();
                    y += 23.0*s;
                    if y > layout.details.y + layout.details.h { break; }
                }
                if ch != '\n' { line.push(ch); }
            }
            if self.targeting.is_none() {
                ui.button_sized(layout.action,if self.confirm { "确认使用" } else { "对自己使用" },self.confirm,font(21));
            }
        } else {
            ui.label("选择物品查看详情",x,first_line,font(19),SKYBLUE);
        }
        if let Some((slot, start)) = self.drag {
            let mouse = Vec2::from(mouse_position());
            if mouse.distance_squared(start) < 16.0 { return; }
            let Some(item) = &self.slots[slot] else { return };
            let center = mouse + vec2(12.0, 12.0)*s;
            if let Some(icon) = item.icon.and_then(|k| self.icons.get(k)) {
                let size = icon.texture.size();
                let fit = size*(48.0/size.x.max(size.y)).min(1.0)*s;
                let pos = center - fit*0.5;
                draw_texture_ex(&icon.texture,pos.x,pos.y,WHITE,
                    DrawTextureParams { dest_size: Some(fit), ..Default::default() });
            } else {
                ui.label(&item.name,center.x,center.y,font(18),GOLD);
            }
        }
    }
}
