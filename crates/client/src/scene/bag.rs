use cg_core::{coords::Tile, resources::Resources};
use macroquad::prelude::*;

use super::assets::{Key, Textures};
pub(super) mod gear;
use crate::ui::{Edit, WindowFrame, CONTENT_TOP, PADDING};
use crate::{input::FrameInput, network::{Connection, integer, number}, ui::{PanelLayout, Ui, clicked}};

const FIRST: usize = 8;
const END: usize = FIRST + 20;
const BAG_HINTS: [&str;4] = ["左键查看，拖动整组移动或堆叠","Shift + 拖动可指定拆分或合并数量","右键使用物品或穿戴装备","在装备窗口选择部位可换装或卸下"];

struct Item {
    id: i32,
    kind: i32,
    flags: u32,
    two_handed: bool,
    name: String,
    detail: String,
    level: i32,
    count: i32,
    stackable: bool,
    icon: Option<Key>,
}

impl Item {
    fn can_merge(&self, other: &Item) -> bool {
        self.stackable && other.stackable && self.id == other.id
            && self.flags & 8 != 0 && other.flags & 8 != 0
    }

    fn short_name(&self) -> &str {
        self.name.char_indices().nth(2).map_or(self.name.as_str(),|(end,_)| &self.name[..end])
    }

    fn destroyed_on_drop(&self) -> bool { self.flags & 0x20 != 0 }

    fn equipment_hint(&self) -> &str {
        if self.flags & 8 == 0 { "未鉴定，无法装备" }
        else if self.flags & 0x80 == 0 { "当前无法装备" }
        else if self.two_handed { "双手装备" }
        else { "可装备" }
    }

    fn equipment(&self) -> Option<usize> {
        match self.kind {
            0..=7 => Some(2),
            8 | 9 => Some(0),
            10..=12 => Some(1),
            13 | 14 => Some(4),
            15..=21 | 55 => Some(5),
            22 => Some(7),
            _ => None,
        }
    }
}

enum GoldDrop {
    Input(Edit),
    Confirm(i32),
}

struct Split {
    from: usize,
    to: usize,
    amount: Edit,
}

#[derive(Default)]
pub struct Bag {
    pub(super) frame: WindowFrame,
    slots: [Option<Item>; END],
    pet_slots: [[Option<Item>;5];5],
    pub(super) gear: gear::Gear,
    pub(super) pet_gear: gear::View,
    icons: Textures,
    icons_dirty: bool,
    icon_queue: Vec<Key>,
    icon_priority: (bool,bool,Option<usize>),
    pub open: bool,
    selected: Option<usize>,
    shortcuts: [Option<usize>; 3],
    drag: Option<(usize, Vec2, bool)>,
    split: Option<Split>,
    targeting: Option<f64>,
    confirm: bool,
    dropping: bool,
    gold_drop: Option<GoldDrop>,
    notice: String,
}

pub(super) fn append_field(out: &mut String, mut s: &str) {
    while let Some((prefix,rest)) = s.split_once('\\') {
        out.push_str(prefix);
        let decoded = match rest.as_bytes().first() {
            Some(b'n') => '\n',
            Some(b'c') => ',',
            Some(b'z') => '|',
            Some(b'y') => '\\',
            _ => { out.push('\\'); s = rest; continue; }
        };
        out.push(decoded);
        s = &rest[1..];
    }
    out.push_str(s);
}

struct BagLayout {
    panel: PanelLayout,
    close: Rect,
    action: Rect,
    discard: Rect,
    gold: Rect,
    cells: [Rect; END-FIRST],
    details: Rect,
}

impl BagLayout {
    fn adjust(&self, plus: bool) -> Rect {
        self.panel.rect(if plus { 566.0 } else { 332.0 },132.0,44.0,42.0)
    }

    fn new(frame: &WindowFrame) -> Self {
        let width = 696.0;
        let height = 362.0;
        let mut panel = PanelLayout::centered(width, height);
        panel.bounds = frame.place(panel.bounds);
        let close = WindowFrame::close(panel.bounds,panel.scale);
        let action = panel.rect(width - PADDING - 132.0, height - PADDING - 38.0, 132.0, 38.0);
        let discard = panel.rect(width - PADDING - 246.0, height - PADDING - 38.0, 104.0, 38.0);
        let cells = std::array::from_fn(|i| panel.rect(PADDING + (i % 5) as f32 * 59.0,
            CONTENT_TOP + (i / 5) as f32 * 59.0, 56.0, 56.0));
        let details = panel.rect(332.0, CONTENT_TOP, width - 332.0 - PADDING, height-PADDING-46.0-CONTENT_TOP);
        let gold = panel.rect(202.0, height-PADDING-38.0, 110.0, 38.0);
        Self { panel, close, action, discard, gold, cells, details }
    }

    fn slot_at(&self, position: (f32, f32)) -> Option<usize> {
        self.cells.iter().position(|cell| cell.contains(position.into())).map(|i| FIRST+i)
    }
}

impl Bag {
    pub(super) fn icon_bytes(&self) -> usize { self.icons.bytes() }

    pub fn targets(&self) -> impl Iterator<Item = (i32, &str)> {
        self.slots.iter().enumerate().skip(FIRST)
            .filter_map(|(i, item)| Some((i as i32, item.as_ref()?.name.as_str())))
    }

    fn reset_selection(&mut self) {
        self.split = None;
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

    pub fn receive(&mut self, op: &str, text: &str, resources: &mut Resources) -> Option<()> {
        match op {
            "rU" | "iKe" => {
                let (pet,text) = if op == "iKe" {
                    let (slot,body) = text.split_once(' ')?;
                    let i = usize::try_from(integer(slot)?).ok()?;
                    if i >= 5 { return None; }
                    (Some(i),body)
                } else { (None,text) };
                let mut fields = text.split('|');
                let mut changes = Vec::new();
                while let Some(index) = fields.next() {
                    let slot = index.parse::<usize>().ok()?;
                    if slot >= END || (pet.is_some() && slot >= 5) { return None; }
                    let mut f = ["";14];
                    for field in &mut f[1..] { *field = fields.next()?; }
                    let item = if f[1..].iter().all(|s| s.is_empty()) {
                        None
                    } else {
                        let id = f[4].parse::<i32>().ok()?;
                        let icon = if id > 0 {
                            resources.picture_by_serial(id as u32).ok().flatten().map(|pic| pic.key)
                        } else { None };
                        let mut name = String::with_capacity(f[1].len());
                        append_field(&mut name,f[1]);
                        let mut detail = String::with_capacity(f[3].len()+1+f[13].len());
                        append_field(&mut detail,f[3]);
                        detail.push('\n');
                        append_field(&mut detail,f[13]);
                        let quantity = f[12].parse::<i32>().ok()?;
                        Some(Item {
                            id: f[10].parse().ok()?,
                            kind: f[11].parse().ok()?,
                            flags: f[9].parse().ok()?,
                            two_handed: f[5].parse::<i32>().ok()? & 8 != 0,
                            name, detail,
                            level: f[8].parse().ok()?,
                            count: quantity.max(1),
                            stackable: quantity > 0,
                            icon,
                        })
                    };
                    changes.push((slot, item));
                }
                for (slot, item) in changes {
                    let previous = match pet {
                        Some(i) => &self.pet_slots[i][slot],
                        None => &self.slots[slot],
                    };
                    self.icons_dirty |= previous.as_ref().and_then(|v| v.icon) != item.as_ref().and_then(|v| v.icon);
                    if let Some(i) = pet {
                        self.gear_changed(i+1,slot);
                        self.pet_slots[i][slot] = item;
                        continue;
                    }
                    self.gear_changed(0,slot);
                    if self.split.as_ref().is_some_and(|s| slot == s.from || slot == s.to) {
                        self.reset_selection();
                        self.notice = "格位已更新，请重新选择数量".into();
                    } else if self.selected == Some(slot) { self.reset_selection(); }
                    let same = self.slots[slot].as_ref().zip(item.as_ref())
                        .is_some_and(|(a,b)| a.id == b.id && a.name == b.name);
                    if !same {
                        for key in &mut self.shortcuts {
                            if *key == Some(slot) { *key = None; }
                        }
                    }
                    self.slots[slot] = item;
                }
            }
            "vWpn" => {
                let mut args = text.split_whitespace();
                let a = integer(args.next()?)?;
                let b = integer(args.next()?)?;
                if (a,b) == (-1,-1) { return Some(()); }
                let (a,b) = (a as usize,b as usize);
                if a >= END || b >= END { return None; }
                self.slots.swap(a,b);
                self.icons_dirty |= !self.icon_queue.is_empty();
                self.gear_changed(0,a);
                self.gear_changed(0,b);
                if self.split.as_ref().is_some_and(|s| [a,b].contains(&s.from) || [a,b].contains(&s.to)) {
                    self.reset_selection();
                    self.notice = "格位已更新，请重新选择数量".into();
                } else if self.selected.is_some_and(|s| s == a || s == b) { self.reset_selection(); }
                for key in &mut self.shortcuts {
                    if *key == Some(a) { *key = (b >= FIRST).then_some(b); }
                    else if *key == Some(b) { *key = (a >= FIRST).then_some(a); }
                }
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
            ui.button_sized(Self::quick(i),item.map_or("+",Item::short_name),item.is_some(),17);
        }
    }

    pub(super) fn tooltip(&self, ui: &Ui) {
        if self.drag.is_some() { return; }
        if let Some(slot) = BagLayout::new(&self.frame).slot_at(mouse_position()) {
            if let Some(item) = &self.slots[slot] {
                ui.tooltip_parts(&item.name,&[&format!("等级 {}   数量 {}",item.level,item.count),item.detail.trim()]);
            }
        }
    }

    fn equip_target(&self, slot: usize) -> Option<usize> {
        let item = self.slots[slot].as_ref()?;
        let first = item.equipment()?;
        if matches!(first,2 | 5) {
            for i in first..=first+1 {
                if self.slots[i].as_ref().is_some_and(|other| {
                    if first == 2 { other.two_handed || (item.kind == 7) == (other.kind == 7) }
                    else { item.kind == other.kind }
                }) { return Some(i); }
            }
            if first == 2 && item.two_handed && self.slots[first+1].is_some() { return Some(first+1); }
            if self.slots[first].is_some() && self.slots[first+1].is_none() && !(first == 2 && item.two_handed) {
                return Some(first+1);
            }
        }
        Some(first)
    }

    fn move_item(&mut self, connection: &Connection, from: usize, to: usize) {
        self.reset_selection();
        if let Err(e) = connection.send(format!("yi {} {} -1",number(from as i32),number(to as i32))) {
            self.notice = e;
        }
    }

    pub(super) fn prepare(&mut self, resources: &mut Resources, pet: Option<usize>) {
        let visible = (self.open,self.gear.open,pet);
        if self.icons_dirty || (!self.icon_queue.is_empty() && self.icon_priority != visible) {
            self.icons_dirty = false;
            self.icon_priority = visible;
            self.icon_queue.clear();
            self.icons.begin();
            let backpack = &self.slots[FIRST..];
            let equipped = &self.slots[..FIRST];
            let visible_pet = pet.and_then(|i| self.pet_slots.get(i));
            let priority = visible_pet.into_iter().flatten()
                .chain(backpack.iter().filter(|_| self.open))
                .chain(equipped.iter().filter(|_| self.gear.open));
            for key in priority.chain(backpack).chain(equipped).chain(self.pet_slots.iter().flatten())
                .flatten().filter_map(|item| item.icon) {
                if !self.icons.icon_cached(key) && !self.icon_queue.contains(&key) {
                    self.icon_queue.push(key);
                }
            }
            self.icon_queue.reverse();
        }
        if let Some(key) = self.icon_queue.pop() { self.icons.prepare_icon(key,resources); }
        if self.targeting.is_some_and(|start| get_time()-start > 8.0) {
            self.targeting = None;
            self.notice = "目标请求超时".into();
        }
    }

    pub(super) fn editing_quantity(&self) -> bool { self.gold_drop.is_some() || self.split.is_some() }

    fn update_split(&mut self, input: &FrameInput, layout: &BagLayout, connection: &Connection) {
        if clicked(input,layout.close) { self.hide(); return; }
        if input.keys_pressed.contains(&KeyCode::Escape) || clicked(input,layout.discard) {
            self.reset_selection();
            return;
        }
        let Some(split) = &mut self.split else { return };
        let (from,to) = (split.from,split.to);
        let Some(item) = &self.slots[from] else { self.reset_selection(); return };
        let max = match &self.slots[to] {
            Some(target) if item.can_merge(target) => item.count,
            None if item.count > 1 => item.count-1,
            _ => { self.reset_selection(); return; }
        };
        split.amount.update(input,10);
        if !input.text.is_empty() || input.keys_pressed.contains(&KeyCode::Backspace)
            || input.keys_pressed.contains(&KeyCode::Delete) { self.notice.clear(); }
        let value = split.amount.value.parse::<i32>().ok();
        let plus = clicked(input,layout.adjust(true));
        if plus || clicked(input,layout.adjust(false)) {
            let delta = if plus { 1 } else { -1 };
            let n = value.unwrap_or(0).saturating_add(delta).clamp(1,max);
            split.amount = Edit::filled(n.to_string());
            self.notice.clear();
        } else if clicked(input,layout.action) || input.keys_pressed.contains(&KeyCode::Enter) {
            let Some(n) = value.filter(|n| (1..=max).contains(n) &&
                split.amount.value.bytes().all(|c| c.is_ascii_digit())) else {
                self.notice = format!("请输入 1 至 {max} 的整数");
                return;
            };
            match connection.send(format!("yi {} {} {}",number(from as i32),number(to as i32),number(n))) {
                Ok(()) => self.reset_selection(),
                Err(e) => self.notice = e,
            }
        }
    }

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
        if self.split.is_some() {
            self.update_split(input,&layout,connection);
            return true;
        }
        if self.gold_drop.is_some() {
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
        let shift = input.keys_down.contains(&KeyCode::LeftShift) || input.keys_down.contains(&KeyCode::RightShift);
        if let Some(slot) = hovered {
            if input.left.pressed || input.right.pressed {
                self.reset_selection();
                if self.slots[slot].is_some() {
                    self.selected = Some(slot);
                    if input.left.pressed { self.drag = Some((slot, input.position.into(),shift)); }
                }
            }
        }
        if input.left.released {
            if let Some((a,start,split)) = self.drag.take() {
                if let Some(b) = hovered.filter(|&b| a != b) {
                    if split || shift {
                        let Some(item) = &self.slots[a] else { return true };
                        match &self.slots[b] {
                            Some(target) if !item.can_merge(target) =>
                                self.notice = "只能合并同种已鉴定的可堆叠物品".into(),
                            None if item.count < 2 => self.notice = "物品数量不足，无法拆分".into(),
                            _ => self.split = Some(Split { from: a, to: b, amount: Edit::default() }),
                        }
                    } else { self.move_item(connection,a,b); }
                    return true;
                } else if start.distance_squared(input.position.into()) >= 16.0 && !layout.panel.bounds.contains(input.position.into()) {
                    if let Some(i) = Self::quick_hit(input.position) { self.shortcuts[i] = Some(a); }
                }
            }
        }
        if let Some(slot) = self.selected {
            let right = input.right.pressed && hovered == Some(slot);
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
                    self.notice = if item.destroyed_on_drop() {
                        format!("丢弃后将销毁全部 {} 件，无法拾回！",item.count)
                    } else {
                        format!("整组丢弃 {} 件，其他人也能拾取！",item.count)
                    };
                }
                return true;
            }
            if self.targeting.is_none() && (right || clicked(input,layout.action)) {
                if let Some(to) = self.equip_target(slot) {
                    self.move_item(connection,slot,to);
                    return true;
                }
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
        let target = self.selected.filter(|&i| i >= FIRST).and_then(|i| self.equip_target(i));
        for (index,&r) in layout.cells.iter().enumerate() {
            let i = FIRST+index;
            let hover = hovered == Some(i);
            let border = if self.split.as_ref().is_some_and(|split| split.to == i) { SKYBLUE }
                else if self.selected == Some(i) { GOLD }
                else if hover { SKYBLUE } else { DARKGRAY };
            draw_rectangle(r.x,r.y,r.w,r.h,Color::from_rgba(8,15,24,255));
            draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*s,border);
            let Some(item) = &self.slots[i] else { continue };
            self.draw_item(ui,item,r,&layout.panel);
        }
        let balance = gold.map_or_else(|| "—".into(),|n| n.to_string());
        ui.label(&format!("金币  {balance}"),p.x+PADDING*s,layout.gold.y+25.0*s,font(18),GOLD);
        if !self.editing_quantity() { ui.button_sized(layout.gold,"丢弃金币",false,font(17)); }
        let x = layout.details.x;
        let mut bottom = layout.details.y+layout.details.h;
        if !self.notice.is_empty() {
            for line in ui.wrap(&self.notice,layout.details.w,font(16)).iter().rev() {
                ui.label(line,x,bottom,font(16),GOLD);
                bottom -= 21.0*s;
            }
        }
        let first_line = layout.details.y + 19.0*s;
        let size = font(18);
        if let Some(split) = &self.split {
            let Some(item) = &self.slots[split.from] else { return };
            let action = if let Some(target) = &self.slots[split.to] {
                ui.label_fmt(format_args!("合并  {:.13}",item.name),x,first_line,font(20),WHITE);
                ui.label_fmt(format_args!("目标已有 {} 个，输入 1 至 {}",target.count,item.count),
                    x,first_line+32.0*s,size,LIGHTGRAY);
                ui.label("目标空间不足时只合并可容纳的数量。",x,p.y+204.0*s,font(16),LIGHTGRAY);
                ui.label("任一组已满时，可能交换整组。",x,p.y+231.0*s,font(16),ORANGE);
                "确认合并"
            } else {
                ui.label_fmt(format_args!("拆分  {:.13}",item.name),x,first_line,font(20),WHITE);
                ui.label_fmt(format_args!("共有 {} 个，输入 1 至 {}",item.count,item.count-1),
                    x,first_line+32.0*s,size,LIGHTGRAY);
                "确认拆分"
            };
            split.amount.draw(ui,layout.panel.rect(384.0,132.0,174.0,42.0),true,false);
            ui.button_sized(layout.adjust(false),"-",false,font(22));
            ui.button_sized(layout.adjust(true),"+",false,font(22));
            ui.button_sized(layout.action,action,true,font(20));
            ui.button_sized(layout.discard,"取消",false,font(20));
            return;
        }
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
            let summary = if target.is_some() { format!("等级 {}    {}",item.level,item.equipment_hint()) }
                else { format!("等级 {}    数量 {}",item.level,item.count) };
            let lines = [item.name.as_str(),summary.as_str(),item.detail.trim()].into_iter()
                .flat_map(|text| ui.wrapped_lines(text,layout.details.w,size));
            for (i,line) in lines.enumerate() {
                let y = first_line + i as f32*21.0*s;
                if y > bottom { break; }
                ui.label(line,x,y,size,if i == 0 { GOLD } else { WHITE });
            }
            if self.dropping {
                ui.button_sized(layout.discard,"取消",false,font(20));
                ui.button_sized(layout.action,if item.destroyed_on_drop() { "确认销毁" } else { "确认丢弃" },true,font(20));
            } else if self.targeting.is_none() {
                if !self.confirm { ui.button_sized(layout.discard,"丢弃",false,font(20)); }
                let action = if let Some(to) = target {
                    if self.slots[to].is_some() { "替换装备" } else { "装备" }
                } else if self.confirm { "确认使用" } else { "对自己使用" };
                ui.button_sized(layout.action,action,self.confirm,font(21));
            }
        } else {
            ui.label("选择物品查看详情",x,first_line,font(19),SKYBLUE);
            for (i,text) in BAG_HINTS.into_iter().enumerate() {
                ui.label(text,x,first_line+(32.0+i as f32*28.0)*s,font(17),LIGHTGRAY);
            }
        }
        if let Some((slot, start, _)) = self.drag {
            let mouse = Vec2::from(mouse_position());
            if mouse.distance_squared(start) < 16.0 { return; }
            let Some(item) = &self.slots[slot] else { return };
            ui.flush_text();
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

    fn draw_item(&self, ui: &Ui, item: &Item, r: Rect, panel: &PanelLayout) {
        let s = panel.scale;
        let font = |size| panel.font_size(size);
        if let Some(icon) = item.icon.and_then(|k| self.icons.get(k)) {
            let size = icon.texture.size();
            let fit = size*(48.0/size.x.max(size.y)).min(1.0)*s;
            draw_texture_ex(&icon.texture,r.x+r.w*0.5-fit.x*0.5,r.y+r.h*0.5-fit.y*0.5,WHITE,
                DrawTextureParams { dest_size: Some(fit), ..Default::default() });
        } else {
            ui.label(item.short_name(),r.x+6.0*s,r.y+30.0*s,font(19),WHITE);
        }
        if item.count > 1 {
            let n = item.count.to_string();
            let x = r.x+52.0*s-ui.width(&n,font(17));
            draw_rectangle(x-2.0*s,r.y+35.0*s,r.x+54.0*s-x,19.0*s,Color::new(0.0,0.0,0.0,0.8));
            ui.label(&n,x,r.y+51.0*s,font(17),WHITE);
        }
    }
}
