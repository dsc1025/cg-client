use cg_core::{coords::Tile, resources::Resources};
use macroquad::prelude::*;

use super::assets::{Key, Textures};
use crate::ui::{Edit, WindowFrame, CONTENT_TOP, PADDING};
use crate::{input::FrameInput, network::{Connection, integer, number}, ui::{PanelLayout, Ui, clicked}};

const FIRST: usize = 8;
const END: usize = FIRST + 20;

struct Item {
    name: String,
    detail: String,
    level: i32,
    count: i32,
    destroyed_on_drop: bool,
    icon: Option<Key>,
}

enum GoldDrop {
    Input(Edit),
    Confirm(i32),
}

#[derive(Default)]
pub struct Bag {
    pub(super) frame: WindowFrame,
    slots: [Option<Item>; END],
    icons: Textures,
    pub open: bool,
    selected: Option<usize>,
    shortcuts: [Option<usize>; 3],
    drag: Option<(usize, Vec2)>,
    targeting: Option<f64>,
    confirm: bool,
    dropping: bool,
    gold_drop: Option<GoldDrop>,
    notice: String,
}

fn unpack(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\c", ",").replace("\\z", "|").replace("\\y", "\\")
}

struct BagLayout {
    panel: PanelLayout,
    close: Rect,
    action: Rect,
    discard: Rect,
    gold: Rect,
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
        let discard = panel.rect(width - PADDING - 246.0, 396.0 - PADDING - 38.0, 104.0, 38.0);
        let cells = std::array::from_fn(|i| panel.rect(PADDING + (i % 5) as f32 * 59.0,
            CONTENT_TOP + (i / 5) as f32 * 59.0, 56.0, 56.0));
        let details = panel.rect(332.0, CONTENT_TOP, width - 332.0 - PADDING, 262.0);
        let gold = panel.rect(202.0, 304.0, 110.0, 32.0);
        Self { panel, close, action, discard, gold, cells, details }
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
        self.dropping = false;
        self.notice.clear();
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.gold_drop = None;
        self.reset_selection();
    }

    fn changed(&mut self, slot: usize) {
        if self.selected == Some(slot) {
            self.reset_selection();
        }
        for key in &mut self.shortcuts {
            if *key == Some(slot) { *key = None; }
        }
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
                            destroyed_on_drop: f[9].parse::<u32>().ok()? & 0x20 != 0,
                            icon,
                        })
                    };
                    changes.push((slot, item));
                }
                for (slot, item) in changes {
                    self.changed(slot);
                    self.slots[slot] = item;
                }
            }
            "vWpn" => {
                let mut args = text.split_whitespace();
                let a = integer(args.next()?)? as usize;
                let b = integer(args.next()?)? as usize;
                if a >= END || b >= END { return None; }
                self.slots.swap(a,b);
                self.changed(a);
                self.changed(b);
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

    pub(super) fn bounds(&self) -> Rect { BagLayout::new(&self.frame).panel.bounds }

    pub(super) fn dragging(&self) -> bool { self.drag.is_some() }

    fn quick(i: usize) -> Rect {
        Rect::new(screen_width()-160.0+50.0*i as f32,screen_height()-36.0,46.0,34.0)
    }

    fn quick_hit(pos: (f32,f32)) -> Option<usize> {
        (0..3).find(|&i| screen_width() >= 850.0 && Self::quick(i).contains(pos.into()))
    }

    pub(super) fn quick_input(&mut self, input: &FrameInput) -> bool {
        let Some(i) = Self::quick_hit(input.position) else { return false };
        if input.right.pressed { self.shortcuts[i] = None; }
        if input.left.pressed {
            if let Some(slot) = self.shortcuts[i] {
                self.reset_selection();
                self.selected = Some(slot);
                self.open = true;
                return true;
            }
        }
        false
    }

    pub(super) fn draw_quick(&self, ui: &Ui) {
        if screen_width() < 850.0 { return; }
        for (i,slot) in self.shortcuts.iter().enumerate() {
            let item = slot.and_then(|j| self.slots[j].as_ref());
            let label = item.map_or_else(|| "+".to_owned(),|v| v.name.chars().take(2).collect());
            ui.button_sized(Self::quick(i),&label,item.is_some(),17);
        }
    }

    pub(super) fn tooltip(&self, ui: &Ui) {
        if self.drag.is_some() { return; }
        if let Some(slot) = BagLayout::new(&self.frame).slot_at(mouse_position()) {
            if let Some(item) = &self.slots[slot] {
                ui.tooltip(&item.name,&format!("等级 {}   数量 {}\n{}",item.level,item.count,item.detail));
            }
        }
    }

    fn move_item(&mut self, connection: &Connection, from: usize, to: usize) {
        self.reset_selection();
        if let Err(e) = connection.send(format!("yi {} {} -1",number(from as i32),number(to as i32))) {
            self.notice = e;
        }
    }

    pub(super) fn prepare(&mut self, resources: &mut Resources) {
        self.icons.begin();
        for item in self.slots[FIRST..].iter().flatten() {
            if let Some(key) = item.icon { self.icons.prepare(key, resources); }
        }
        if self.targeting.is_some_and(|start| get_time()-start > 8.0) {
            self.targeting = None;
            self.notice = "目标请求超时".into();
        }
    }

    pub(super) fn editing_gold(&self) -> bool { self.gold_drop.is_some() }

    fn update_gold(&mut self, input: &FrameInput, layout: &BagLayout, connection: &Connection,
                   tile: Option<Tile>, gold: Option<i32>) {
        if clicked(input,layout.close) { self.hide(); return; }
        if input.keys_pressed.contains(&KeyCode::Escape) || clicked(input,layout.discard) {
            self.gold_drop = None;
            self.notice.clear();
            return;
        }
        let Some(step) = &mut self.gold_drop else { return };
        let amount = match step {
            GoldDrop::Input(edit) => {
                edit.update(input,11);
                if !input.text.is_empty() || input.keys_pressed.contains(&KeyCode::Backspace)
                    || input.keys_pressed.contains(&KeyCode::Delete) { self.notice.clear(); }
                if !clicked(input,layout.action) && !input.keys_pressed.contains(&KeyCode::Enter) { return; }
                let Some(n) = edit.value.parse::<i32>().ok().filter(|&n| n > 0 &&
                    edit.value.len() <= 10 && edit.value.bytes().all(|c| c.is_ascii_digit())) else {
                    self.notice = "请输入有效的正整数金额".into();
                    return;
                };
                n
            }
            GoldDrop::Confirm(n) => {
                if !clicked(input,layout.panel.rect(332.0,210.0,132.0,38.0)) { return; }
                *n
            }
        };
        if !gold.is_some_and(|balance| amount <= balance) {
            self.notice = "金币余额不足或尚未同步".into();
            self.gold_drop = Some(GoldDrop::Input(Edit::filled(amount.to_string())));
        } else if matches!(step, GoldDrop::Input(_)) {
            self.notice.clear();
            self.gold_drop = Some(GoldDrop::Confirm(amount));
        } else if let Some(pos) = tile {
            self.gold_drop = None;
            self.notice = connection.send(format!("woz {} {} {}",number(pos.x),number(pos.y),number(amount)))
                .err().unwrap_or_default();
        } else {
            self.notice = "请站稳后再丢弃金币".into();
        }
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection,
                  tile: Option<Tile>, gold: Option<i32>) -> bool {
        let key = |k| input.keys_pressed.contains(&k);
        let layout = BagLayout::new(&self.frame);
        if self.editing_gold() {
            self.update_gold(input,&layout,connection,tile,gold);
            return true;
        }
        if self.frame.drag(input,layout.panel.bounds,layout.panel.scale) { return true; }
        if clicked(input,layout.close) || key(KeyCode::Escape) {
            if key(KeyCode::Escape) && (self.confirm || self.dropping || self.targeting.is_some()) { self.reset_selection(); }
            else { self.hide(); }
            return true;
        }
        if clicked(input,layout.gold) {
            self.reset_selection();
            if gold.is_some_and(|n| n > 0) {
                self.gold_drop = Some(GoldDrop::Input(Edit::default()));
            } else { self.notice = "暂无可丢弃的金币".into(); }
            return true;
        }
        if !input.left.down && !input.left.released { self.drag = None; }
        let capture = self.drag.is_some() || layout.panel.bounds.contains(input.position.into());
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
            if let Some((a,start)) = self.drag.take() {
                if let Some(b) = hovered.filter(|&b| a != b) {
                    self.move_item(connection,a,b);
                    return true;
                } else if start.distance_squared(input.position.into()) >= 16.0 && !layout.panel.bounds.contains(input.position.into()) {
                    if let Some(i) = Self::quick_hit(input.position) { self.shortcuts[i] = Some(a); }
                }
            }
        }
        if let Some(slot) = self.selected {
            if self.dropping {
                if clicked(input,layout.discard) {
                    self.dropping = false;
                    self.notice.clear();
                } else if clicked(input,layout.action) {
                    self.reset_selection();
                    if let Some(pos) = tile {
                        if let Err(e) = connection.send(format!("QpfE {} {} 0 {}",
                            number(pos.x),number(pos.y),number(slot as i32))) { self.notice = e; }
                    } else { self.notice = "请站稳后再丢弃".into(); }
                }
                return capture;
            }
            if !self.confirm && self.targeting.is_none() && clicked(input,layout.discard) {
                if let Some(item) = &self.slots[slot] {
                    self.dropping = true;
                    self.notice = if item.destroyed_on_drop {
                        format!("丢弃后将销毁全部 {} 件，无法拾回！",item.count)
                    } else {
                        format!("整组丢弃 {} 件，其他人也能拾取！",item.count)
                    };
                }
                return true;
            }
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

    pub fn draw(&self, ui: &Ui, gold: Option<i32>) {
        if !self.open { return; }
        let layout = BagLayout::new(&self.frame);
        let p = layout.panel.bounds;
        let s = layout.panel.scale;
        let font = |size| layout.panel.font_size(size);
        let hovered = if ui.interactive { layout.slot_at(mouse_position()) } else { None };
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
        let balance = gold.map_or_else(|| "—".into(),|n| n.to_string());
        ui.label(&format!("金币  {balance}"),p.x+PADDING*s,p.y+326.0*s,font(18),GOLD);
        if !self.editing_gold() { ui.button_sized(layout.gold,"丢弃金币",false,font(17)); }
        ui.label(&self.notice,p.x+PADDING*s,p.y+364.0*s,font(17),GOLD);
        let x = layout.details.x;
        let first_line = layout.details.y + 19.0*s;
        let size = font(18);
        if let Some(step) = &self.gold_drop {
            match step {
                GoldDrop::Input(edit) => {
                    ui.label("输入丢弃金额",x,first_line,font(20),WHITE);
                    edit.draw(ui,layout.panel.rect(332.0,110.0,260.0,42.0),true,false);
                    ui.button_sized(layout.action,"下一步",false,font(20));
                }
                GoldDrop::Confirm(amount) => {
                    ui.label(&format!("确认丢弃 {amount} 金币？"),x,first_line,font(20),GOLD);
                    ui.label("其他玩家也可以拾取。",x,first_line+36.0*s,size,WHITE);
                    ui.button_sized(layout.panel.rect(332.0,210.0,132.0,38.0),"确认丢弃",true,font(20));
                }
            }
            ui.button_sized(layout.discard,"取消",false,font(20));
            return;
        }
        if let Some(item) = self.selected.and_then(|i| self.slots[i].as_ref()) {
            let text = format!("{}\n等级 {}    数量 {}\n{}",item.name,item.level,item.count,item.detail);
            for (i,line) in ui.wrap(&text,layout.details.w,size).iter().enumerate() {
                let y = first_line + i as f32*23.0*s;
                if y > layout.details.y + layout.details.h { break; }
                ui.label(line,x,y,size,if i == 0 { GOLD } else { WHITE });
            }
            if self.dropping {
                ui.button_sized(layout.discard,"取消",false,font(20));
                ui.button_sized(layout.action,if item.destroyed_on_drop { "确认销毁" } else { "确认丢弃" },true,font(20));
            } else if self.targeting.is_none() {
                if !self.confirm { ui.button_sized(layout.discard,"丢弃",false,font(20)); }
                ui.button_sized(layout.action,if self.confirm { "确认使用" } else { "对自己使用" },self.confirm,font(21));
            }
        } else {
            ui.label("选择物品查看详情",x,first_line,font(19),SKYBLUE);
            ui.label("左键查看或拖动    右键使用",x,first_line+32.0*s,font(17),LIGHTGRAY);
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
