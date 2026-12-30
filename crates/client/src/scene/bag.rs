#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
use cg_core::{coords::Tile, resources::Resources};
use macroquad::prelude::*;

use super::assets::{Key, Textures};
use super::pets::Pets;
use super::messages::operations::Operations;
pub(super) mod gear;
use crate::ui::{Edit, WindowFrame, CONTENT_TOP, PADDING};
use crate::{input::FrameInput, network::{Connection, integer, number}, ui::{PanelLayout, Ui, clicked}};

const FIRST: usize = 8;
const END: usize = FIRST + 20;
const BAG_HEIGHT: f32 = CONTENT_TOP+3.0*72.0+66.0+PADDING;
const BAG_WIDTH: f32 = 2.0*PADDING+4.0*59.0+56.0;
const GEAR_WIDTH: f32 = 2.0*PADDING+2.0*88.0+66.0;
const PANEL_GAP: f32 = 12.0;
const MENU_WIDTH: f32 = 8.0*16.0 + 16.0 + 10.0;
const SHORTCUT_TIMEOUT_SECS: f64 = 10.0;
const SHORTCUT_RETRY_DELAY_SECS: f64 = 2.0;
const SHORTCUT_MAX_RETRIES: u8 = 3;
const DRAG_DISTANCE: f32 = 4.0;

struct Item {
    id: i32,
    kind: i32,
    flags: u32,
    field_usable: bool,
    battle_flags: Option<u32>,
    two_handed: bool,
    name: String,
    detail: String,
    level: i32,
    count: i32,
    stackable: bool,
    icon: Option<Key>,
}

impl Item {
    fn durability(&self) -> Option<(i64,i64)> {
        let value = self.detail.split_once("$4耐久")?.1.split_whitespace().next()?;
        let (left,max) = value.split_once('/')?;
        let left = i64::from(left.parse::<i32>().ok()?);
        let max = i64::from(max.parse::<i32>().ok()?);
        (max > 0).then_some((left,max))
    }

    fn is_identified(&self) -> bool { self.flags & 8 != 0 }

    fn tooltip(&self, ui: &Ui) {
        let mut summary = format!("等级 {}   数量 {}",self.level,self.count);
        if self.equipment().is_some() { summary.push_str(&format!("   {}",self.equipment_hint())); }
        ui.item_tooltip(&self.name,&summary,&self.detail);
    }

    fn can_merge(&self, other: &Item) -> bool {
        self.stackable && other.stackable && self.id == other.id
            && self.is_identified() && other.is_identified()
    }

    fn short_name(&self) -> &str {
        self.name.char_indices().nth(2).map_or(self.name.as_str(),|(end,_)| &self.name[..end])
    }

    fn equipment_hint(&self) -> &str {
        if !self.is_identified() { "未鉴定，无法装备" }
        else if self.flags & 0x80 == 0 { "当前无法装备" }
        else if self.two_handed { "双手装备" }
        else { "可装备" }
    }

    fn matches_pet_slot(&self, slot: usize) -> bool {
        matches!((slot,self.kind),(0,56) | (1,58 | 59) | (2,60) | (3 | 4,57 | 61))
    }

    fn can_equip_pet(&self, pets: &Pets, slot: usize) -> bool {
        let required = if self.level <= 1 { self.level } else { (self.level-1).saturating_mul(10) };
        self.matches_pet_slot(slot) && self.is_identified() &&
            pets.equipment_level().is_some_and(|level| level >= required)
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

#[derive(Clone, Copy)]
enum ItemAction { Use, Equip(usize), Drop }

enum GoldDrop {
    Input(Edit),
    Confirm(i32),
}

struct Split {
    from: usize,
    to: usize,
    amount: Edit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DropZone { Bag, Gear, Pet, Quick, Ground, Blocked }

#[derive(Clone, Copy)]
struct Shortcut {
    id: i32,
    icon: Option<Key>,
}

#[derive(Clone, Copy, Default)]
enum ShortcutSync {
    #[default]
    Initial,
    Ready,
    Due(f64,u8),
    Waiting(f64,u8),
    Manual,
}

impl ShortcutSync {
    fn retry(at: f64, retries: u8) -> Self {
        if retries < SHORTCUT_MAX_RETRIES {
            Self::Due(at+SHORTCUT_RETRY_DELAY_SECS,retries+1)
        } else { Self::Manual }
    }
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
    menu_open: bool,
    shortcuts: [Option<Shortcut>; 3],
    quick_drag: Option<(usize,Vec2)>,
    quick_swap: Option<(usize,usize)>,
    shortcut_pending: [Option<f64>; 3],
    shortcut_sync: ShortcutSync,
    shortcut_hint: Option<(String,f64)>,
    drag: Option<(usize, Vec2, bool, usize)>,
    drop_zone: Option<DropZone>,
    split: Option<Split>,
    targeting: Option<f64>,
    gold_drop: Option<GoldDrop>,
    sent_gold_drop: Option<(i32,f64)>,
    sent_drops: [Option<(i32,f64)>; END],
    sent_gear: [Option<(usize,Option<i32>,f64)>; FIRST],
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
    cancel: Rect,
    gold: Rect,
    cells: [Rect; END-FIRST],
    details: Rect,
}

impl BagLayout {
    fn adjust(&self, plus: bool) -> Rect {
        self.panel.rect(if plus { 268.0 } else { PADDING },132.0,44.0,42.0)
    }

    fn new(bag: &Bag) -> Self {
        let width = BAG_WIDTH;
        let height = BAG_HEIGHT;
        let panel = bag.panel_layout(false);
        let close = WindowFrame::close(panel.bounds,panel.scale);
        let action = panel.rect(width - PADDING - 132.0, height - PADDING - 38.0, 132.0, 38.0);
        let cancel = panel.rect(width - PADDING - 246.0, height - PADDING - 38.0, 104.0, 38.0);
        let cells = std::array::from_fn(|i| panel.rect(PADDING + (i % 5) as f32 * 59.0,
            CONTENT_TOP + (i / 5) as f32 * 59.0, 56.0, 56.0));
        let details = panel.rect(PADDING, CONTENT_TOP, width - 2.0*PADDING, height-PADDING-46.0-CONTENT_TOP);
        let gold = panel.rect(width-PADDING-110.0, height-PADDING-38.0, 110.0, 38.0);
        Self { panel, close, action, cancel, gold, cells, details }
    }

    fn slot_at(&self, position: (f32, f32)) -> Option<usize> {
        self.cells.iter().position(|cell| cell.contains(position.into())).map(|i| FIRST+i)
    }
}

impl Bag {
    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn snapshot(&self) -> cg_pipe::Value {
        let layout = self.open.then(||BagLayout::new(self));
        let items = self.slots.iter().enumerate().filter_map(|(i,slot)| {
            let item = slot.as_ref()?;
            Some(cg_pipe::json!({"slot":i,"equipped":i<FIRST,"id":item.id,"name":item.name,
                "level":item.level,"count":item.count,"field_usable":item.field_usable,
                "battle_flags":item.battle_flags}))
        }).collect::<Vec<_>>();
        let cells = layout.map(|l| l.cells.map(crate::automation::center));
        cg_pipe::json!({"open":self.open,"selected":self.selected,"items":items,
            "first_bag_slot":FIRST,"cells":cells,"notice":self.notice})
    }

    pub(super) fn has_battle_item(&self) -> bool {
        self.slots.iter().skip(FIRST).flatten().any(|item|
            item.is_identified() && item.equipment().is_none() && item.battle_flags.is_some())
    }

    pub(super) fn battle_item(&self, index: usize) -> Option<(&str,i32,Option<Key>,Option<u32>)> {
        let item = self.slots[FIRST..END].get(index)?.as_ref()?;
        let flags = if item.is_identified() && item.equipment().is_none() { item.battle_flags } else { None };
        Some((&item.name,item.count,item.icon,flags))
    }

    pub(super) fn battle_tooltip(&self, ui: &Ui, index: usize) {
        if let Some(item) = self.slots[FIRST..END].get(index).and_then(Option::as_ref) { item.tooltip(ui); }
    }

    pub(super) fn panel_layout(&self, gear: bool) -> PanelLayout {
        let width = if gear { GEAR_WIDTH } else { BAG_WIDTH };
        if self.open && self.gear.open {
            let pair = PanelLayout::centered(GEAR_WIDTH+PANEL_GAP+BAG_WIDTH,BAG_HEIGHT);
            let x = if gear { 0.0 } else { GEAR_WIDTH+PANEL_GAP };
            return PanelLayout { bounds: pair.rect(x,0.0,width,BAG_HEIGHT), scale: pair.scale };
        }
        let frame = if gear { &self.gear.frame } else { &self.frame };
        let mut panel = PanelLayout::centered(width,BAG_HEIGHT);
        panel.bounds = frame.place(panel.bounds);
        panel
    }

    pub(super) fn icon_bytes(&self) -> usize { self.icons.bytes() }

    pub fn targets(&self) -> impl Iterator<Item = (i32, &str)> {
        self.slots.iter().enumerate().skip(FIRST)
            .filter_map(|(i, item)| Some((i as i32, item.as_ref()?.name.as_str())))
    }

    fn reset_selection(&mut self) {
        self.split = None;
        self.selected = None;
        self.menu_open = false;
        self.drag = None;
        self.drop_zone = None;
        self.targeting = None;
        self.notice.clear();
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.gold_drop = None;
        self.reset_selection();
    }

    pub(super) fn use_on_self(&mut self, connection: &Connection, tile: Option<Tile>, ops: &mut Operations) {
        let Some(start) = self.targeting.take() else { return };
        let Some(slot) = self.selected else { return };
        self.reset_selection();
        if get_time()-start > 8.0 {
            self.notice = "目标请求超时".into();
        } else if let Some(pos) = tile {
            if let Err(e) = connection.send(format!("iVfo {} {} {} 0",
                number(pos.x),number(pos.y),number(slot as i32))) { self.notice = e; }
            else if let Some(item) = &self.slots[slot] { ops.using(slot,item.id); }
        } else { self.notice = "请停下后再使用".into(); }
    }

    pub(super) fn clear_pending_notices(&mut self) {
        self.sent_drops.fill(None);
        self.sent_gear.fill(None);
        self.sent_gold_drop = None;
    }

    pub(super) fn confirm_gold_drop(&mut self, old: Option<i32>, new: Option<i32>) -> Option<i32> {
        let delta = old?.checked_sub(new?)?;
        if delta <= 0 { return None; }
        let (amount,at) = self.sent_gold_drop.take()?;
        (amount == delta && get_time()-at < 5.0).then_some(amount)
    }

    fn track_gear(&mut self, owner: usize, from: usize, to: usize) {
        if (from < FIRST) == (to < FIRST) { return; }
        let expected = self.slots[from.max(to)].as_ref().map(|item| item.id);
        self.sent_gear[from.min(to)] = Some((owner,expected,get_time()));
    }

    fn confirm_gear(&mut self, owner: usize, slot: usize, new: Option<(i32,String)>, ops: &mut Operations) {
        let Some((who,expected,at)) = self.sent_gear[slot] else { return };
        if who != owner { return; }
        if new.as_ref().map(|item| item.0) != expected { return; }
        self.sent_gear[slot] = None;
        if get_time()-at >= 5.0 { return; }
        let old = self.equipped(owner,slot);
        let subject = if owner == 0 { "" } else { "宠物" };
        let text = match (old,new) {
            (Some(a),Some(b)) => format!("{subject}将「{}」换成了「{}」。",a.name,b.1),
            (None,Some(b)) => format!("{subject}装备了「{}」。",b.1),
            (Some(a),None) => format!("{subject}卸下了「{}」。",a.name),
            _ => return,
        };
        ops.action(text,SKYBLUE);
    }

    pub(super) fn receive(&mut self, op: &str, text: &str, resources: &mut Resources, mut ops: Option<&mut Operations>, battle: bool) -> Option<()> {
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
                            field_usable: f[6].parse::<i32>().ok()? & 1 != 0,
                            battle_flags: f[5].parse::<i32>().ok().filter(|v| *v != 0)
                                .and_then(|_| f[7].parse::<i32>().ok()).map(|v| v as u32),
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
                let track_items = !battle && changes.len() < END-FIRST;
                for (slot, item) in changes {
                    if pet.is_none() && slot < FIRST { self.menu_open = false; }
                    if track_items && slot < FIRST && self.sent_gear[slot].is_some() && let Some(ops) = ops.as_deref_mut() {
                        self.confirm_gear(pet.map_or(0,|i| i+1),slot,item.as_ref().map(|v| (v.id,v.name.clone())),ops);
                    }
                    let previous = match pet {
                        Some(i) => &self.pet_slots[i][slot],
                        None => &self.slots[slot],
                    };
                    if slot < FIRST && let Some(ops) = ops.as_deref_mut()
                        && let (Some(old),Some(new)) = (previous,item.as_ref()) && old.id == new.id
                        && let (Some((before,limit)),Some((left,max))) = (old.durability(),new.durability())
                    {
                        let owner = if pet.is_some() { "宠物装备" } else { "装备" };
                        if before > 0 && left <= 0 {
                            ops.action(format!("{owner}「{}」耐久已耗尽。",new.name),RED);
                        } else if before*10 >= limit && left > 0 && left*10 < max {
                            ops.action(format!("{owner}「{}」耐久不足 10%（{left}/{max}）。",new.name),ORANGE);
                        }
                    }
                    if track_items && let Some(ops) = ops.as_deref_mut() {
                        let wire = (pet.is_none() && slot >= FIRST).then_some(slot);
                        if let (Some(i),Some(old),None) = (wire,previous.as_ref(),item.as_ref()) {
                            if self.sent_drops[i].take().is_some_and(|(id,at)| id == old.id && get_time()-at < 5.0) {
                                ops.action(format!("丢弃了{} ×{}。",old.name,old.count),ORANGE);
                            }
                        }
                        let same = previous.as_ref().zip(item.as_ref()).filter(|(a,b)| a.id == b.id);
                        if let Some((a,b)) = same {
                            ops.item(wire,b.id,&b.name,b.icon,b.count-a.count);
                        } else {
                            if let Some(a) = previous { ops.item(wire,a.id,&a.name,a.icon,-a.count); }
                            if let Some(b) = &item { ops.item(wire,b.id,&b.name,b.icon,b.count); }
                        }
                    }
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
                if !battle && (a < FIRST) != (b < FIRST) && let Some(ops) = ops {
                    let bag = a.max(b);
                    let next = self.slots[bag].as_ref().map(|v| (v.id,v.name.clone()));
                    self.confirm_gear(0,a.min(b),next,ops);
                }
                self.sent_drops[a] = None;
                self.sent_drops[b] = None;
                self.slots.swap(a,b);
                if a < FIRST || b < FIRST { self.menu_open = false; }
                self.icons_dirty |= !self.icon_queue.is_empty();
                self.gear_changed(0,a);
                self.gear_changed(0,b);
                if self.split.as_ref().is_some_and(|s| [a,b].contains(&s.from) || [a,b].contains(&s.to)) {
                    self.reset_selection();
                    self.notice = "格位已更新，请重新选择数量".into();
                } else if self.selected.is_some_and(|s| s == a || s == b) { self.reset_selection(); }
            }
            _ => return None,
        }
        Some(())
    }

    pub(super) fn bounds(&self) -> Rect { self.panel_layout(false).bounds }

    pub(super) fn dragging(&self) -> bool { self.drag.is_some() }

    fn quick(i: usize) -> Rect {
        Rect::new(screen_width()-160.0+50.0*i as f32,screen_height()-36.0,46.0,34.0)
    }

    pub(super) fn quick_hit(pos: (f32,f32)) -> Option<usize> {
        (0..3).find(|&i| screen_width() >= 850.0 && Self::quick(i).contains(pos.into()))
    }

    pub(super) fn poll_shortcuts(&mut self, connection: &Connection) {
        let now = get_time();
        match self.shortcut_sync {
            ShortcutSync::Initial => {
                self.shortcut_sync = ShortcutSync::Due(now+SHORTCUT_TIMEOUT_SECS,0);
            }
            ShortcutSync::Ready if self.shortcut_pending.iter().flatten().any(|&deadline| now >= deadline) => {
                self.shortcut_sync = ShortcutSync::Due(now,0);
            }
            ShortcutSync::Waiting(deadline,retries) if now >= deadline => {
                self.shortcut_sync = ShortcutSync::retry(now,retries);
            }
            _ => {}
        }
        if let ShortcutSync::Due(at,retries) = self.shortcut_sync {
            if now >= at {
                self.shortcut_sync = match connection.send("HKGet".into()) {
                    Ok(()) => ShortcutSync::Waiting(now+SHORTCUT_TIMEOUT_SECS,retries),
                    Err(_) => ShortcutSync::retry(now,retries),
                };
            }
        }
    }

    fn allow_shortcut_or_retry_sync(&mut self, i: usize) -> bool {
        match self.shortcut_sync {
            ShortcutSync::Ready => self.shortcut_pending[i].is_none(),
            ShortcutSync::Manual => {
                self.shortcut_sync = ShortcutSync::Due(get_time(),0);
                false
            }
            _ => false,
        }
    }

    pub(super) fn sync_shortcuts(&mut self, text: &str, resources: &mut Resources) -> Option<()> {
        let mut fields = text.split_whitespace();
        let mut values = [0;8];
        for value in &mut values { *value = integer(fields.next()?)?; }
        let [slot,status,..] = values;
        if fields.next().is_some() || !(-1..=2).contains(&slot) || !(0..=4).contains(&status)
            || values[2..].iter().any(|&v| v < -1) { return None; }
        if slot == -1 && status == 0 {
            self.shortcut_sync = ShortcutSync::Ready;
            self.shortcut_pending.fill(None);
            self.quick_swap = None;
            self.shortcut_hint = None;
        } else if slot == -1 || status == 4 {
            match self.shortcut_sync {
                ShortcutSync::Initial | ShortcutSync::Ready => self.shortcut_sync = ShortcutSync::Due(get_time(),0),
                ShortcutSync::Waiting(_,retries) if slot == -1 => {
                    self.shortcut_sync = ShortcutSync::retry(get_time(),retries);
                }
                _ => {}
            }
            return Some(());
        } else {
            self.shortcut_pending[slot as usize] = None;
            if let Some((from,to)) = self.quick_swap && from == slot as usize {
                self.shortcut_pending[to] = None;
                self.quick_swap = None;
            }
            if !matches!(self.shortcut_sync,ShortcutSync::Ready) { return Some(()); }
        }
        for (binding,pair) in self.shortcuts.iter_mut().zip(values[2..].chunks_exact(2)) {
            *binding = if pair[0] < 0 { None } else {
                let icon = u32::try_from(pair[1]).ok()
                    .and_then(|id| resources.picture_by_serial(id).ok().flatten()).map(|pic| pic.key);
                Some(Shortcut { id: pair[0], icon })
            };
        }
        self.icons_dirty = true;
        let message = match status {
            1 => "快捷栏设置无效，请检查背包物品",
            2 => "快捷栏保存繁忙，请稍后重试",
            3 => "快捷栏保存失败，请重试",
            _ => return Some(()),
        };
        self.shortcut_hint = Some((message.into(),get_time()));
        Some(())
    }

    fn set_shortcut(&mut self, i: usize, from: Option<usize>, connection: &Connection) {
        if !self.allow_shortcut_or_retry_sync(i) { return; }
        let (slot,id) = match from {
            Some(slot) => {
                let Some(item) = &self.slots[slot] else { return };
                if !item.is_identified() {
                    self.shortcut_hint = Some(("未鉴定物品无法绑定快捷栏".into(),get_time()));
                    return;
                }
                if !matches!(self.primary_action(slot),Some(ItemAction::Equip(_) | ItemAction::Use)) {
                    self.shortcut_hint = Some(("只有可装备或可使用的道具才能绑定快捷栏".into(),get_time()));
                    return;
                }
                (slot as i32,item.id)
            }
            None => (-1,-1),
        };
        match connection.send(format!("HKSet {} {} {}",number(i as i32),number(slot),number(id))) {
            Ok(()) => self.shortcut_pending[i] = Some(get_time()+SHORTCUT_TIMEOUT_SECS),
            Err(e) => self.shortcut_hint = Some((e,get_time())),
        }
    }

    fn quick_item(&self, i: usize) -> Option<(usize,&Item)> {
        let id = self.shortcuts[i]?.id;
        self.slots.iter().enumerate().skip(FIRST)
            .filter_map(|(slot,item)| Some((slot,item.as_ref()?)))
            .filter(|(_,item)| item.id == id && item.is_identified())
            .min_by_key(|(slot,item)| (self.primary_action(*slot).is_none(),item.count))
    }

    fn drag_moved(start: Vec2, position: Vec2) -> bool {
        start.distance_squared(position) >= DRAG_DISTANCE*DRAG_DISTANCE
    }

    fn active_quick_drag(&self) -> Option<usize> {
        let (i,start) = self.quick_drag?;
        Self::drag_moved(start,mouse_position().into()).then_some(i)
    }

    pub(super) fn press_shortcut(&mut self, i: usize, input: &FrameInput, connection: &Connection) {
        if input.right.pressed { self.set_shortcut(i,None,connection); return; }
        if self.allow_shortcut_or_retry_sync(i) && self.shortcuts[i].is_some() {
            self.quick_drag = Some((i,input.position.into()));
        }
    }

    pub(super) fn update_quick_drag(&mut self, input: &FrameInput, uncovered: bool, connection: &Connection) -> bool {
        let Some((from,start)) = self.quick_drag.take() else { return false };
        if input.left.pressed { return false; }
        if input.right.pressed || input.keys_pressed.contains(&KeyCode::Escape) { return true; }
        if input.left.released {
            if uncovered && Self::drag_moved(start,input.position.into())
                && let Some(to) = Self::quick_hit(input.position) && from != to {
                if self.allow_shortcut_or_retry_sync(from) && self.allow_shortcut_or_retry_sync(to)
                    && let Some(binding) = self.shortcuts[from] {
                    match connection.send(format!("HKSwap {} {} {}",number(from as i32),number(to as i32),number(binding.id))) {
                        Ok(()) => {
                            let deadline = Some(get_time()+SHORTCUT_TIMEOUT_SECS);
                            self.shortcut_pending[from] = deadline;
                            self.shortcut_pending[to] = deadline;
                            self.quick_swap = Some((from,to));
                        }
                        Err(e) => self.shortcut_hint = Some((e,get_time())),
                    }
                }
            }
        } else if input.left.down {
            self.quick_drag = Some((from,start));
        }
        true
    }

    pub(super) fn use_shortcut(&mut self, i: usize, connection: &Connection, tile: Option<Tile>) {
        if !self.allow_shortcut_or_retry_sync(i) { return; }
        if self.targeting.is_some() { return; }
        let Some((slot,item)) = self.quick_item(i) else { return };
        if item.equipment().is_some() && self.slots.iter().enumerate().any(|(i,other)| {
            i != slot && other.as_ref().is_some_and(|v| v.id == item.id && v.is_identified())
        }) {
            self.shortcut_hint = Some(("有多件同款装备，请从背包选择".into(),get_time()));
            return;
        }
        self.reset_selection();
        if let Some(action) = self.primary_action(slot) {
            self.selected = Some(slot);
            self.run_action(action,slot,connection,tile);
        } else { self.shortcut_hint = Some(("当前道具无法使用或装备".into(),get_time())); }
    }

    pub(super) fn draw_quick(&self, ui: &Ui) {
        let hint = match self.shortcut_sync {
            ShortcutSync::Manual => Some("快捷栏同步失败，按 F1～F3 任一键重试"),
            ShortcutSync::Ready => self.shortcut_hint.as_ref()
                .filter(|(_,time)| get_time()-*time < 3.0).map(|(message,_)| message.as_str()),
            _ => Some("正在同步快捷栏…"),
        };
        if let Some(message) = hint {
            ui.label(message,screen_width()-ui.width(message,16)-12.0,screen_height()-44.0,16,GOLD);
        }
        if screen_width() < 850.0 { return; }
        let dragging = self.active_quick_drag();
        for i in 0..self.shortcuts.len() {
            let binding = self.shortcuts[i];
            let item = self.quick_item(i).map(|(_,item)| item);
            let r = Self::quick(i);
            ui.button_sized(r,"",item.is_some(),17);
            if let Some(from) = dragging {
                if from == i || r.contains(mouse_position().into()) {
                    draw_rectangle_lines(r.x,r.y,r.w,r.h,2.0,GOLD);
                }
            }
            let key = ["F1","F2","F3"][i];
            ui.label(key,r.x+2.0,r.y+12.0,12,GOLD);
            let tint = if !matches!(self.shortcut_sync,ShortcutSync::Ready) || self.shortcut_pending[i].is_some()
                || (binding.is_some() && item.is_none()) { GRAY } else { WHITE };
            let icon = item.and_then(|v| v.icon).or_else(|| binding.and_then(|v| v.icon));
            if let Some(icon) = icon.and_then(|k| self.icons.get(k)) {
                let size = icon.texture.size();
                let fit = size*(28.0/size.x.max(size.y)).min(1.0);
                draw_texture_ex(&icon.texture,r.x+30.0-fit.x*0.5,r.y+17.0-fit.y*0.5,tint,
                    DrawTextureParams { dest_size: Some(fit), ..Default::default() });
                if let Some(stack) = item.filter(|v| v.stackable) {
                    let count = stack.count.to_string();
                    ui.label(&count,r.x+2.0,r.y+31.0,12,tint);
                }
            } else {
                let label = item.map_or(if binding.is_some() { "?" } else { "+" },Item::short_name);
                ui.label(label,r.x+(r.w-ui.width(label,16))*0.5,r.y+29.0,16,tint);
            }
        }
    }

    pub(super) fn tooltip(&self, ui: &Ui) {
        if self.drag.is_some() || self.menu_open || self.editing_quantity() { return; }
        if let Some(slot) = BagLayout::new(self).slot_at(mouse_position()) {
            if let Some(item) = &self.slots[slot] {
                item.tooltip(ui);
            }
        }
    }

    fn primary_action(&self, slot: usize) -> Option<ItemAction> {
        let item = self.slots[slot].as_ref()?;
        if !item.is_identified() {
            None
        } else if let Some(first) = item.equipment() {
            let to = match first {
                2 | 5 => {
                    let pair = &self.slots[first..=first+1];
                    let conflict = pair.iter().position(|entry| entry.as_ref().is_some_and(|other| {
                        if first == 2 {
                            item.two_handed || other.two_handed || (item.kind == 7) == (other.kind == 7)
                        } else { item.kind == other.kind }
                    }));
                    first + conflict.or_else(|| pair.iter().position(Option::is_none)).unwrap_or(0)
                }
                _ => first,
            };
            (item.flags & 0x80 != 0).then_some(ItemAction::Equip(to))
        } else { item.field_usable.then_some(ItemAction::Use) }
    }

    fn run_action(&mut self, action: ItemAction, slot: usize, connection: &Connection, tile: Option<Tile>) {
        match action {
            ItemAction::Equip(to) => self.move_item(connection,slot,to),
            ItemAction::Drop => self.drop_item(connection,tile,slot),
            ItemAction::Use => {
                let Some(pos) = tile else { self.notice = "请停下后再使用".into(); return };
                if self.slots[slot].as_ref().is_some_and(|item| item.kind == 28) {
                    self.reset_selection();
                    if let Err(e) = connection.send(format!("Ak {} {} {} 0",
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
            }
        }
    }

    fn item_menu(&self, layout: &BagLayout) -> Option<(gear::Dropdown, usize, [Option<ItemAction>; 2])> {
        if !self.menu_open { return None; }
        let slot = self.selected?;
        let primary = self.primary_action(slot);
        let cell = layout.cells[slot-FIRST];
        let mut menu = gear::Dropdown::new(&layout.panel,cell,if primary.is_some() { 2 } else { 1 },MENU_WIDTH);
        if menu.bounds.y+menu.bounds.h > layout.gold.y {
            menu.bounds.y = cell.y-menu.bounds.h-3.0*layout.panel.scale;
        }
        Some((menu,slot,[primary,Some(ItemAction::Drop)]))
    }

    fn move_item(&mut self, connection: &Connection, from: usize, to: usize) {
        self.reset_selection();
        if let Err(e) = connection.send(format!("yi {} {} -1",number(from as i32),number(to as i32))) {
            self.notice = e;
        } else { self.track_gear(0,from,to); }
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
            let items = priority.chain(backpack).chain(equipped).chain(self.pet_slots.iter().flatten())
                .flatten().filter_map(|item| item.icon);
            for key in self.shortcuts.iter().flatten().filter_map(|s| s.icon).chain(items) {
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
        if input.keys_pressed.contains(&KeyCode::Escape) || clicked(input,layout.cancel) {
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
        if input.keys_pressed.contains(&KeyCode::Escape) || clicked(input,layout.cancel) {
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
                if !clicked(input,layout.panel.rect(PADDING,210.0,132.0,38.0)) { return; }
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
            if self.notice.is_empty() { self.sent_gold_drop = Some((amount,get_time())); }
        } else {
            self.notice = "请站稳后再丢弃金币".into();
        }
    }

    fn drop_item(&mut self, connection: &Connection, tile: Option<Tile>, slot: usize) {
        self.reset_selection();
        if let Some(pos) = tile {
            if let Err(e) = connection.send(format!("QpfE {} {} 0 {}",
                number(pos.x),number(pos.y),number(slot as i32))) { self.notice = e; }
            else if let Some(item) = &self.slots[slot] { self.sent_drops[slot] = Some((item.id,get_time())); }
        } else { self.notice = "请站稳后再丢弃".into(); }
    }

    pub fn update(&mut self, input: &FrameInput, connection: &Connection,
                  tile: Option<Tile>, gold: Option<i32>) -> bool {
        let key = |k| input.keys_pressed.contains(&k);
        let layout = BagLayout::new(self);
        if self.split.is_some() {
            self.update_split(input,&layout,connection);
            return true;
        }
        if self.gold_drop.is_some() {
            self.update_gold(input,&layout,connection,tile,gold);
            return true;
        }
        if !self.gear.open && self.frame.drag(input,layout.panel.bounds,layout.panel.scale) { return true; }
        if clicked(input,layout.close) || key(KeyCode::Escape) {
            if key(KeyCode::Escape) && (self.menu_open || self.targeting.is_some()) { self.reset_selection(); }
            else { self.hide(); }
            return true;
        }
        if let Some((menu,slot,actions)) = self.item_menu(&layout) {
            if input.right.pressed {
                self.reset_selection();
                return true;
            }
            if input.left.pressed {
                self.menu_open = false;
                for (i,action) in actions.into_iter().flatten().enumerate() {
                    if !clicked(input,menu.row(i)) { continue; }
                    self.run_action(action,slot,connection,tile);
                    return true;
                }
                self.reset_selection();
            }
        }
        if clicked(input,layout.gold) {
            self.reset_selection();
            if gold.is_some_and(|n| n > 0) {
                self.gold_drop = Some(GoldDrop::Input(Edit::default()));
            } else { self.notice = "暂无可丢弃的金币".into(); }
            return true;
        }
        let capture = layout.panel.bounds.contains(input.position.into());
        let hovered = layout.slot_at(input.position);
        let shift = input.keys_down.contains(&KeyCode::LeftShift) || input.keys_down.contains(&KeyCode::RightShift);
        if let Some(slot) = hovered {
            if input.left.pressed {
                self.reset_selection();
                if self.slots[slot].is_some() {
                    self.selected = Some(slot);
                    self.gear.view.reset();
                    if input.left.released { self.menu_open = true; }
                    else { self.drag = Some((slot,input.position.into(),shift,0)); }
                    self.pet_gear.reset();
                }
            }
        }
        capture
    }

    fn paired_slot(slot: usize) -> Option<usize> {
        match slot {
            2 => Some(3), 3 => Some(2),
            5 => Some(6), 6 => Some(5),
            _ => None,
        }
    }

    fn pet_move_line(owner: usize, from: usize, to: usize) -> String {
        let who = |i| if i < FIRST { owner } else { 0 };
        format!("Cpa {} {} {} {}",who(from),number(from as i32),who(to),number(to as i32))
    }

    fn move_pet_item(&mut self, connection: &Connection, owner: usize, from: usize, to: usize) {
        self.reset_selection();
        self.pet_gear.reset();
        if let Err(e) = connection.send(Self::pet_move_line(owner,from,to)) { self.notice = e; }
        else { self.track_gear(owner,from,to); }
    }

    fn gear_to_bag(&self, from: usize, preferred: Option<usize>, pet: Option<&Pets>) -> Result<usize,&'static str> {
        if let Some(i) = preferred {
            let Some(item) = &self.slots[i] else { return Ok(i) };
            let first = match from { 3 => 2, 6 => 5, _ => from };
            if let Some(pets) = pet {
                if item.matches_pet_slot(from) {
                    return item.can_equip_pet(pets,from).then_some(i).ok_or("无法替换");
                }
            } else if item.equipment() == Some(first) {
                return match self.drag_equip_target(i,from) {
                    Some(target) if target == from => Ok(i),
                    _ => Err("无法替换"),
                };
            }
        }
        (FIRST..END).find(|&i| self.slots[i].is_none()).ok_or("背包已满，无法解除装备")
    }

    fn drag_equip_target(&self, from: usize, to: usize) -> Option<usize> {
        let item = self.slots[from].as_ref()?;
        let first = match to { 3 => 2, 6 => 5, _ => to };
        if item.flags & 0x88 != 0x88 || item.equipment() != Some(first) { return None; }
        if matches!(first,2 | 5) {
            let other = first + usize::from(to == first);
            if let Some(existing) = &self.slots[other] {
                let redirect = match &self.slots[to] {
                    Some(target) => first == 2 && !item.two_handed && (item.kind == 7) != (target.kind == 7),
                    None if first == 2 => item.two_handed || existing.two_handed || (item.kind == 7) == (existing.kind == 7),
                    None => item.kind == existing.kind,
                };
                if redirect { return Some(other); }
            }
        }
        Some(to)
    }

    pub(super) fn update_drag(&mut self, input: &FrameInput, connection: &Connection, tile: Option<Tile>, zone: DropZone, pets: &Pets) {
        let Some((from,start,split,owner)) = self.drag else { return };
        let pet = owner != 0;
        if input.left.pressed || input.right.pressed || input.keys_pressed.contains(&KeyCode::Escape) ||
            (!input.left.down && !input.left.released) || self.equipped(owner,from).is_none() ||
            (pet && (pets.equipment_slot() != Some(owner-1) || self.pet_gear.owner != owner)) {
            self.reset_selection();
            return;
        }
        self.drop_zone = Some(zone);
        if !input.left.released { return; }
        self.drag = None;
        self.drop_zone = None;
        let moved = Self::drag_moved(start,input.position.into());
        let bag_slot = BagLayout::new(self).slot_at(input.position);
        let gear_slot = if zone == DropZone::Pet {
            self.pet_gear.hit(&pets.gear_layout(),input.position)
        } else { self.gear.view.hit(&self.panel_layout(true),input.position) };
        if from < FIRST {
            self.reset_selection();
            let same_panel = zone == if pet { DropZone::Pet } else { DropZone::Gear };
            if !moved && same_panel && gear_slot == Some(from) {
                self.select_slot(pet,Some(from));
            } else if moved && zone == DropZone::Bag {
                match self.gear_to_bag(from,bag_slot,pet.then_some(pets)) {
                    Ok(to) if pet => self.move_pet_item(connection,owner,from,to),
                    Ok(to) => self.move_item(connection,from,to),
                    Err(reason) => self.notice = reason.into(),
                }
            } else if moved && same_panel && pet {
                if matches!(from,3 | 4) && gear_slot == Some(7-from) {
                    self.move_pet_item(connection,owner,from,7-from);
                }
            } else if moved && same_panel {
                if let Some(to) = Self::paired_slot(from).filter(|&i| gear_slot == Some(i)) {
                    self.move_item(connection,from,to);
                }
            }
            return;
        }
        if !moved {
            self.menu_open = zone == DropZone::Bag && bag_slot == Some(from);
            return;
        }
        match zone {
            DropZone::Bag => {
                let Some(to) = bag_slot.filter(|&i| i != from) else { return };
                if split || input.keys_down.contains(&KeyCode::LeftShift) || input.keys_down.contains(&KeyCode::RightShift) {
                    let Some(item) = &self.slots[from] else { return };
                    match &self.slots[to] {
                        Some(target) if !item.can_merge(target) =>
                            self.notice = "只能合并同种已鉴定的可堆叠物品".into(),
                        None if item.count < 2 => self.notice = "物品数量不足，无法拆分".into(),
                        _ => self.split = Some(Split { from, to, amount: Edit::default() }),
                    }
                } else { self.move_item(connection,from,to); }
            }
            DropZone::Gear => {
                if let Some(to) = gear_slot.and_then(|i| self.drag_equip_target(from,i)) {
                    self.move_item(connection,from,to);
                } else { self.reset_selection(); }
            }
            DropZone::Pet => {
                let owner = self.pet_gear.owner;
                if let Some(to) = gear_slot.filter(|&i| pets.equipment_slot().map(|n| n+1) == Some(owner)
                    && self.slots[from].as_ref().is_some_and(|item| item.can_equip_pet(pets,i))) {
                    self.move_pet_item(connection,owner,from,to);
                } else { self.reset_selection(); }
            }
            DropZone::Quick => {
                if let Some(i) = Self::quick_hit(input.position) { self.set_shortcut(i,Some(from),connection); }
                self.reset_selection();
            }
            DropZone::Ground => self.drop_item(connection,tile,from),
            DropZone::Blocked => self.reset_selection(),
        }
    }

    pub fn draw(&self, ui: &Ui, gold: Option<i32>) {
        if !self.open { return; }
        let layout = BagLayout::new(self);
        let p = layout.panel.bounds;
        let s = layout.panel.scale;
        let font = |size| layout.panel.font_size(size);
        let hovered = if ui.interactive { layout.slot_at(mouse_position()) } else { None };
        let used = self.slots[FIRST..].iter().flatten().count();
        self.frame.draw(ui,p,s,&format!("背包    {used} / 20"),0.0);
        if !self.editing_quantity() {
            for (index,&r) in layout.cells.iter().enumerate() {
                let i = FIRST+index;
                let hover = hovered == Some(i);
                let border = if self.selected == Some(i) { GOLD }
                    else if hover { SKYBLUE } else { DARKGRAY };
                draw_rectangle(r.x,r.y,r.w,r.h,Color::from_rgba(8,15,24,255));
                draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*s,border);
                let Some(item) = &self.slots[i] else { continue };
                self.draw_item(ui,item,r,&layout.panel);
            }
            ui.button_sized(layout.gold,"丢弃金币",false,font(17));
            let x = p.x+PADDING*s;
            if self.notice.is_empty() {
                let balance = gold.map_or_else(|| "—".into(),|n| n.to_string());
                ui.label(&format!("金币  {balance}"),x,layout.gold.y+25.0*s,font(18),GOLD);
            } else {
                let button = layout.gold;
                let lines = ui.wrap(&self.notice,button.x-x-6.0*s,font(15));
                for (i,line) in lines.iter().take(2).enumerate() {
                    ui.label(line,x,button.y+(16.0+i as f32*18.0)*s,font(15),GOLD);
                }
            }
        } else {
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
                    ui.label("空间不足时只合并可容纳的数量。",x,p.y+204.0*s,font(16),LIGHTGRAY);
                    ui.label("任一组已满时，可能交换整组。",x,p.y+231.0*s,font(16),ORANGE);
                    "确认合并"
                } else {
                    ui.label_fmt(format_args!("拆分  {:.13}",item.name),x,first_line,font(20),WHITE);
                    ui.label_fmt(format_args!("共有 {} 个，输入 1 至 {}",item.count,item.count-1),
                        x,first_line+32.0*s,size,LIGHTGRAY);
                    "确认拆分"
                };
                split.amount.draw(ui,layout.panel.rect(72.0,132.0,188.0,42.0),true,false);
                ui.button_sized(layout.adjust(false),"-",false,font(22));
                ui.button_sized(layout.adjust(true),"+",false,font(22));
                ui.button_sized(layout.action,action,true,font(20));
                ui.button_sized(layout.cancel,"取消",false,font(20));
                return;
            }
            if let Some(step) = &self.gold_drop {
                let balance = gold.map_or_else(|| "—".into(),|n| n.to_string());
                ui.label(&format!("金币  {balance}"),x,p.y+182.0*s,size,GOLD);
                match step {
                    GoldDrop::Input(edit) => {
                        ui.label("输入丢弃金额",x,first_line,font(20),WHITE);
                        edit.draw(ui,layout.panel.rect(PADDING,110.0,260.0,42.0),true,false);
                        ui.button_sized(layout.action,"下一步",false,font(20));
                    }
                    GoldDrop::Confirm(amount) => {
                        ui.label(&format!("确认丢弃 {amount} 金币？"),x,first_line,font(20),GOLD);
                        ui.label("其他玩家也可以拾取。",x,first_line+36.0*s,size,WHITE);
                        ui.button_sized(layout.panel.rect(PADDING,210.0,132.0,38.0),"确认丢弃",true,font(20));
                    }
                }
                ui.button_sized(layout.cancel,"取消",false,font(20));
                return;
            }
        }
        if let Some((menu,slot,actions)) = self.item_menu(&layout) {
            ui.flush_text();
            let r = menu.bounds;
            draw_rectangle(r.x,r.y,r.w,r.h,Color::from_rgba(15,27,39,255));
            for (i,action) in actions.into_iter().flatten().enumerate() {
                let row = menu.row(i);
                if ui.interactive && row.contains(mouse_position().into()) {
                    draw_rectangle(row.x,row.y,row.w,row.h,Color::from_rgba(43,84,118,255));
                }
                let (label,color) = match action {
                    ItemAction::Use => ("使用",GOLD),
                    ItemAction::Equip(_) => ("装备",GOLD),
                    ItemAction::Drop if self.slots[slot].as_ref().is_some_and(|item| item.flags & 0x20 != 0) =>
                        ("丢弃（销毁）",ORANGE),
                    ItemAction::Drop => ("丢弃",WHITE),
                };
                ui.label(label,row.x+8.0*s,row.y+row.h*0.5+font(16) as f32/3.0,font(16),color);
            }
            draw_rectangle_lines(r.x,r.y,r.w,r.h,2.0*s,SKYBLUE);
        }
    }

    pub(super) fn draw_quick_drag(&self, ui: &Ui) {
        let Some(i) = self.active_quick_drag() else { return };
        let item = self.quick_item(i).map(|(_,item)| item);
        let icon = item.and_then(|v| v.icon).or_else(|| self.shortcuts[i].and_then(|v| v.icon));
        ui.flush_text();
        self.draw_drag_icon(ui,icon,item.map_or("?",|v| v.name.as_str()),&self.panel_layout(false));
    }

    fn draw_drag_icon(&self, ui: &Ui, icon: Option<Key>, name: &str, panel: &PanelLayout) {
        let s = panel.scale;
        let center = Vec2::from(mouse_position());
        if let Some(icon) = icon.and_then(|k| self.icons.get(k)) {
            let size = icon.texture.size();
            let fit = size*(48.0/size.x.max(size.y)).min(1.0)*s;
            let pos = center - fit*0.5;
            draw_texture_ex(&icon.texture,pos.x,pos.y,WHITE,
                DrawTextureParams { dest_size: Some(fit), ..Default::default() });
        } else {
            ui.label(name,center.x,center.y,panel.font_size(18),GOLD);
        }
    }

    pub(super) fn draw_drag(&self, ui: &Ui, pets: &Pets) {
        let Some((slot,start,_,owner)) = self.drag else { return };
        let panel = if owner != 0 { pets.gear_layout() } else { self.panel_layout(slot < FIRST) };
        let s = panel.scale;
        let font = |n| panel.font_size(n);
        {
            let mouse = Vec2::from(mouse_position());
            if !Self::drag_moved(start,mouse) { return; }
            let Some(item) = self.equipped(owner,slot) else { return };
            ui.flush_text();
            if self.drop_zone == Some(DropZone::Pet) && pets.equipping() {
                let gear = pets.gear_layout();
                let target = self.pet_gear.hit(&gear,mouse_position());
                for i in 0..5 {
                    let valid = if owner != 0 {
                        if !matches!(slot,3 | 4) || i != 7-slot { continue; }
                        true
                    } else if slot >= FIRST { item.can_equip_pet(pets,i) } else { continue };
                    let r = self.pet_gear.cell(&gear,i);
                    let hover = target == Some(i);
                    let color = if !valid { RED } else if hover { GOLD } else { GREEN };
                    draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*gear.scale,color);
                    if hover && valid {
                        let label = "装备";
                        ui.label(label,mouse.x-ui.width(label,font(18))*0.5,mouse.y-18.0*s,font(18),GOLD);
                    }
                }
            } else if slot >= FIRST && self.gear.open && self.drop_zone == Some(DropZone::Gear) {
                let gear = self.panel_layout(true);
                for i in 0..FIRST {
                    let r = self.gear.view.cell(&gear,i);
                    let color = if self.drag_equip_target(slot,i).is_some() { GREEN } else { RED };
                    draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*s,color);
                }
                if let Some(to) = self.gear.view.hit(&gear,mouse_position()).and_then(|i| self.drag_equip_target(slot,i)) {
                    let r = self.gear.view.cell(&gear,to);
                    draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*s,GOLD);
                    let label = "装备";
                    ui.label(label,mouse.x-ui.width(label,font(18))*0.5,mouse.y-18.0*s,font(18),GOLD);
                }
            } else if let Some(to) = Self::paired_slot(slot).filter(|_| owner == 0 && self.drop_zone == Some(DropZone::Gear)) {
                let r = self.gear.view.cell(&panel,to);
                draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*s,GREEN);
                if r.contains(mouse) {
                    let label = "装备";
                    ui.label(label,mouse.x-ui.width(label,font(18))*0.5,mouse.y-18.0*s,font(18),GOLD);
                }
            } else if slot < FIRST && self.drop_zone == Some(DropZone::Bag) {
                let layout = BagLayout::new(self);
                let (label,color) = match self.gear_to_bag(slot,layout.slot_at(mouse_position()),(owner != 0).then_some(pets)) {
                    Ok(i) => {
                        let r = layout.cells[i-FIRST];
                        draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*s,GREEN);
                        ("解除装备",GOLD)
                    }
                    Err(reason) => (reason,RED),
                };
                ui.label(label,mouse.x-ui.width(label,font(18))*0.5,mouse.y-18.0*s,font(18),color);
            } else if slot >= FIRST && self.drop_zone == Some(DropZone::Ground) {
                let label = if item.flags & 0x20 != 0 { "丢弃（销毁）" } else { "丢弃" };
                let x = (mouse.x-ui.width(label,font(18))*0.5).clamp(0.0,(screen_width()-ui.width(label,font(18))).max(0.0));
                ui.label(label,x,mouse.y-18.0*s,font(18),ORANGE);
            }
            self.draw_drag_icon(ui,item.icon,&item.name,&panel);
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
