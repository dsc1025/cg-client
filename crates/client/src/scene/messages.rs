#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
use std::collections::VecDeque;
mod techshop;
mod social;
mod trade;
pub(super) mod operations;
use trade::Trade;
use techshop::{Shop, Selection};
use macroquad::{miniquad::window, prelude::*};
use cg_core::coords::Tile;
use crate::ui::{WindowFrame, CONTENT_TOP, PADDING};
use crate::{input::FrameInput, network::{Connection, integer, number}, ui::{Ui, ChatEdit, clicked}};

const CHANNELS: [(&str, &str); 5] = [
    ("附近", ""), ("家族", "/G "), ("职业", "/J "), ("新手", "/N "), ("私聊", "/W "),
];
const BUTTONS: [(i32, &str); 6] = [(16,"上一页"), (32,"下一页"), (4,"是"), (8,"否"), (1,"确定"), (2,"取消")];


struct Dialog {
    trade: Option<Trade>,
    shop: Option<Shop>,
    frame: WindowFrame,
    title: String,
    body: String,
    sequence: i32,
    object: i32,
    serial: u64,
    reply_to: u64,
    buttons: Vec<(i32, String)>,
    options: Vec<String>,
    back_option: Option<usize>,
    page: usize,
    scroll: usize,
    just_opened: bool,
}

impl Dialog {
    fn parse(rest: &str, name: impl FnOnce(i32) -> String, pending: &mut Option<Selection>,
             gold: Option<i32>, has_pet: bool) -> Option<Self> {
        let mut fields = rest.splitn(5, ' ');
        let kind = integer(fields.next()?)?;
        let mask = integer(fields.next()?)?;
        let sequence = integer(fields.next()?)?;
        let object = integer(fields.next()?)?;
        let mut body = fields.next()?.replace("\\n", "\n").replace('\r', "");
        let (serial, reply_to) = if matches!(sequence, 333..=335) {
            if !matches!((kind, sequence), (5,333) | (6,335) | (7,334)) { return None; }
            let (serial, rest) = body.split_once('|')?;
            let (parent, text) = rest.split_once('|')?;
            let ids = (serial.parse::<u64>().ok()?, parent.parse::<u64>().ok()?);
            if ids.0 == 0 || ids.1 >= ids.0 { return None; }
            body = text.to_owned();
            ids
        } else { (0, 0) };
        let mut title = name(object);
        let mut buttons = Vec::new();
        let mut options = Vec::new();
        let mut back_option = None;
        let mut shop = None;
        let mut trade = None;
        if matches!(kind, 0 | 2) {
            for (bit, label) in BUTTONS {
                if mask & bit != 0 { buttons.push((bit, label.to_owned())); }
            }
            if kind == 2 {
                if let Some((header, content)) = body.split_once('\n') {
                    if let Ok(n) = header.trim().parse::<usize>() {
                        let rows: Vec<_> = content.split('\n').collect();
                        if n < rows.len() {
                            options = rows[n..].iter().map(|s| s.trim()).filter(|s| !s.is_empty())
                                .take(8).map(str::to_owned).collect();
                            body = rows[..n].join("\n");
                        }
                    }
                }
            }
            if sequence == 316 && mask == 12 {
                body.push_str("\n\n遗忘后技能等级和经验无法恢复。");
            }
        } else if matches!((kind,sequence), (16,319) | (17,320) | (18,321)) {
            let fields: Vec<_> = body.split_terminator('|').collect();
            let decode = |s: &str| s.replace("\\z","|").replace("\\c",",").replace("\\y","\\");
            let npc = decode(fields.get(1)?);
            if !npc.is_empty() { title = npc; }
            let mut prompt = decode(fields.get(2)?);
            match kind {
                16 => {
                    options.push("学习技能".into());
                    options.push("遗忘技能".into());
                    buttons.push((-1,"离开".into()));
                }
                17 => {
                    let skill = decode(fields.get(3)?);
                    let detail = decode(fields.get(4)?);
                    let slots = fields.get(5)?.parse::<u32>().ok()?;
                    let fee = fields.get(6)?.parse::<u32>().ok()?;
                    prompt = format!("{skill}    占用 {slots} 格    学习费用 {fee} 金币\n{detail}\n{prompt}");
                    options.push("确认学习".into());
                    back_option = Some(2);
                }
                _ => {
                    let rows = fields.get(3..)?.chunks_exact(3);
                    if !rows.remainder().is_empty() { return None; }
                    let mut used = 0i64;
                    for row in rows {
                        let level = row[1].parse::<i32>().ok()?;
                        let slots = row[2].parse::<i32>().ok()?;
                        used += i64::from(slots.max(0));
                        let name = decode(row[0]);
                        options.push(format!("{name}  Lv.{level}  {slots} 格"));
                    }
                    prompt = format!("已占用 {used} 格。选择要遗忘的技能，确认后无法恢复。\n{prompt}");
                    back_option = Some(99);
                }
            }
            if back_option.is_some() { buttons.push((0,"返回".into())); }
            body = prompt;
        } else if matches!(kind, 24..=26 | 42..=44) {
            let parsed = Shop::parse(kind, object, &body, pending.take(), gold, has_pet, &mut title)?;
            body = parsed.prompt.clone();
            options = parsed.labels();
            if !parsed.catalog() { buttons.push((2, "返回".into())); }
            shop = Some(parsed);
        } else if kind == 5 && sequence == 333 {
            let parts: Vec<_> = body.split('|').collect();
            if parts.len() >= 4 {
                title = parts[1].to_owned();
                options.push("购买".into());
                options.push("出售".into());
                body = parts[2].to_owned();
            }
        } else if matches!((kind, sequence), (6,335) | (7,334)) {
            let parsed = Trade::parse(kind == 6, &body, gold, &mut title)?;
            body = parsed.prompt.clone();
            options = parsed.labels();
            buttons.push((2,"返回".into()));
            trade = Some(parsed);
        } else {
            body = "该专用窗口尚未接入。".into();
            if matches!(sequence, 334 | 335) { buttons.push((2, "返回".into())); }
        }
        Some(Self { trade, shop, frame: WindowFrame::default(), title, body, sequence, object, serial, reply_to, buttons, options, back_option, page: 0, scroll: 0, just_opened: true })
    }

    fn panel(&self) -> Rect {
        let w = (screen_width()-32.0).clamp(280.0, 620.0);
        let h = (screen_height()-32.0).clamp(270.0, 410.0);
        self.frame.place(Rect::new((screen_width()-w)*0.5, (screen_height()-h)*0.5, w, h))
    }

    fn button(&self, i: usize) -> Rect {
        let p = self.panel();
        let step = ((p.w-2.0*PADDING)/self.buttons.len().max(1) as f32).min(118.0);
        Rect::new(p.x+p.w*0.5+step*(i as f32-self.buttons.len() as f32*0.5)+3.0, p.y+p.h-PADDING-38.0, step-6.0, 38.0)
    }

    fn capacity(&self) -> usize {
        if let Some(grid) = self.grid() { return grid.capacity; }
        if (self.shop.is_some() || self.trade.is_some()) && self.panel().h < 360.0 { 4 }
        else if self.back_option == Some(99) && self.panel().h < 340.0 { 4 } else { 8 }
    }

    fn turn(&self, right: bool) -> Rect {
        let p = self.panel();
        let x = if right { p.x+p.w-PADDING-42.0 } else { p.x+PADDING };
        Rect::new(x,self.button(0).y,42.0,38.0)
    }

    fn choice_rows(&self) -> usize { self.options.len().min(self.capacity()).div_ceil(2) }

    fn footer(&self) -> f32 {
        if self.buttons.is_empty() && self.options.len() <= self.capacity() { 0.0 } else { 46.0 }
    }

    fn choice(&self, i: usize) -> Rect {
        if let Some(grid) = self.grid() { return grid.cell(i); }
        let p = self.panel();
        let w = (p.w-2.0*PADDING+5.0)*0.5;
        Rect::new(p.x+PADDING+(i%2) as f32*w, p.y+p.h-PADDING-self.footer()-(self.choice_rows()-i/2) as f32*38.0, w-5.0, 34.0)
    }

    fn track(p: Rect, count: usize) -> Rect {
        Rect::new(p.x+p.w-PADDING-8.0,p.y+CONTENT_TOP,8.0,count as f32*25.0)
    }

    fn body_lines(&self) -> (Vec<crate::ui::ItemLine>, usize) {
        if self.grid().is_some() { return (Vec::new(),1); }
        let p = self.panel();
        let height = p.h-CONTENT_TOP-PADDING-self.footer()-self.choice_rows() as f32*38.0;
        let width = p.w-2.0*PADDING-12.0;
        let rows = crate::ui::ItemLine::wrap(self.body.trim(),false,width,
            |s| if s.is_ascii() { 11.0 } else { 22.0 });
        (rows, (height/25.0).max(1.0) as usize)
    }

    fn update(&mut self, input: &FrameInput) -> Option<(i32, usize)> {
        if std::mem::take(&mut self.just_opened) { return None; }
        let p = self.panel();
        if self.frame.drag(input,p,1.0) { return None; }
        let key = |k| input.keys_pressed.contains(&k);
        let (rows, count) = self.body_lines();
        let max = rows.len().saturating_sub(count);
        if input.wheel.1 < 0.0 || key(KeyCode::Down) { self.scroll += 1; }
        if input.wheel.1 > 0.0 || key(KeyCode::Up) { self.scroll = self.scroll.saturating_sub(1); }
        self.scroll = crate::ui::scroll_to(input,Self::track(p,count),max).unwrap_or(self.scroll.min(max));
        if key(KeyCode::Escape) && self.trade.as_mut().is_some_and(Trade::clear_selection) { return None; }
        if key(KeyCode::Escape) || clicked(input, WindowFrame::close(p,1.0))
            || (self.buttons.is_empty() && self.options.is_empty() && key(KeyCode::Enter)) {
            if self.trade.is_some() { return Some((-1,0)); }
            if let Some(option) = self.back_option { return Some((0,option)); }
            return Some((if self.buttons.iter().any(|b| b.0 == 2) { 2 } else { -1 }, 0));
        }
        let capacity = self.capacity();
        let last = self.options.len().saturating_sub(1)/capacity;
        let old_page = self.page;
        self.page = self.page.min(last);
        let grid = self.grid();
        if grid.is_some() {
            self.page = self.page.saturating_add_signed(crate::ui::page_step(input,0)).min(last);
        }
        if self.page > 0 && clicked(input,self.turn(false)) { self.page -= 1; }
        else if self.page < last && clicked(input,self.turn(true)) { self.page += 1; }
        if self.page != old_page {
            if let Some(trade) = &mut self.trade { trade.clear_selection(); }
            return None;
        }
        let start = self.page*capacity;
        if let (Some(grid),Some(trade)) = (grid,&mut self.trade) {
            if input.left.pressed {
                if let Some(action) = trade.menu(grid,start).and_then(|m| m.click(input.position.into())) {
                    return Some(action);
                }
            }
            if input.right.pressed || (input.left.pressed && !(0..capacity.min(self.options.len()-start))
                .any(|i| clicked(input,grid.cell(i)))) {
                trade.clear_selection();
            }
        }
        for i in 0..capacity.min(self.options.len()-start) {
            if clicked(input, self.choice(i)) { return Some((0, start+i+1)); }
        }
        for (i, (bit, _)) in self.buttons.iter().enumerate() {
            if let Some(option) = self.back_option {
                if clicked(input,self.button(i)) { return Some((0,option)); }
                continue;
            }
            if clicked(input, self.button(i)) || (self.trade.is_none() && key(KeyCode::Enter) && self.options.is_empty()
                && matches!(*bit, 1 | 32 | -1)) { return Some((*bit, 0)); }
        }
        None
    }

    fn draw(&self, ui: &Ui) {
        let p = self.panel();
        let _text = ui.text_layer();
        self.frame.draw(ui,p,1.0,&self.title,88.0);
        let (rows, count) = self.body_lines();
        if rows.len() > count { ui.label("滚轮翻阅",p.x+p.w-132.0,p.y+29.0,17,LIGHTGRAY); }
        ui.scrollbar(Self::track(p,count),self.scroll,count,rows.len());
        for (i, line) in rows.iter().skip(self.scroll).take(count).enumerate() {
            line.draw(ui,p.x+PADDING,p.y+CONTENT_TOP+17.0+i as f32*25.0,20);
        }
        let capacity = self.capacity();
        let start = self.page*capacity;
        if self.page > 0 { ui.button(self.turn(false),"<",false); }
        if start+capacity < self.options.len() { ui.button(self.turn(true),">",false); }
        let grid = self.grid();
        if grid.is_some() && self.options.len() > capacity {
            ui.label_fmt(format_args!("{} / {}",self.page+1,self.options.len().div_ceil(capacity)),
                p.x+p.w-122.0,p.y+29.0,17,LIGHTGRAY);
        }
        for (i, option) in self.options.iter().skip(start).take(capacity).enumerate() {
            if let (Some(grid), Some(trade)) = (grid, &self.trade) {
                trade.draw_item(ui,start+i,grid.cell(i),option);
                continue;
            }
            let rect = self.choice(i);
            let label = format!("{}. {}",start+i+1,option);
            if self.sequence == 321 || self.shop.is_some() {
                ui.button_sized(rect,&label.chars().take(((rect.w-8.0)/16.0) as usize).collect::<String>(),false,16);
            } else { ui.button(rect,&label,false); }
        }
        for (i, (bit, label)) in self.buttons.iter().enumerate() {
            ui.button(self.button(i), label, matches!(*bit,1|32));
        }
        if let (Some(grid), Some(trade)) = (grid, &self.trade) {
            if let Some(menu) = trade.menu(grid,start) {
                trade.draw_menu(ui,menu);
            }
            for (i, price) in self.options.iter().skip(start).take(capacity).enumerate() {
                if grid.cell(i).contains(mouse_position().into()) {
                    trade.tooltip(ui,start+i,price);
                    break;
                }
            }
        }
        if let Some(shop) = &self.shop {
            for i in 0..capacity.min(self.options.len().saturating_sub(start)) {
                if self.choice(i).contains(mouse_position().into()) { shop.tooltip(ui,start+i); }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum TradeWait { Result, Refresh, List(i32), Menu }

const TRADE_TIMEOUT: f64 = 5.0;

#[derive(Default)]
pub struct Messages {
    pub(super) ops: operations::Operations,
    social: social::Social,
    trade_wait: Option<TradeWait>,
    trade_deadline: f64,
    last_shop_serial: u64,
    closed_shop: Option<(i32, u64)>,
    pending_shop: Option<Selection>,
    dialog: Option<Dialog>,
    history: VecDeque<(String, Color)>,
    edit: ChatEdit,
    channel: usize,
    active: bool,
    scroll: usize,
    error: String,
    last: f64,
}

impl Messages {
    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn snapshot(&self) -> cg_pipe::Value {
        let dialog = self.dialog.as_ref().map(|d| {
            let cap = d.capacity();
            let start = d.page * cap;
            let choices = d.options.iter().skip(start).take(cap).enumerate().map(|(i,name)|
                cg_pipe::json!({"index":start+i,"name":name,"center":crate::automation::center(d.choice(i))})
            ).collect::<Vec<_>>();
            let buttons = d.buttons.iter().enumerate().map(|(i,(code,name))|
                cg_pipe::json!({"code":code,"name":name,"center":crate::automation::center(d.button(i))})
            ).collect::<Vec<_>>();
            cg_pipe::json!({"title":d.title,"body":d.body,"object":d.object,"page":d.page,
                "choices":choices,"buttons":buttons,"trade":d.trade.as_ref().map(|t|t.snapshot())})
        });
        let gm = self.history.iter().rev().filter(|(s,_)| s.contains("GM command") ||
            s.contains("Unknown GM")).take(4).map(|(s,_)|s).collect::<Vec<_>>();
        cg_pipe::json!({"dialog":dialog,"chat_active":self.active,"channel":CHANNELS[self.channel].0,
            "draft_empty":self.edit.text().is_empty(),"gm_messages":gm,"error":self.error})
    }


    fn next_channel(&mut self) { self.channel = (self.channel+1)%CHANNELS.len(); }

    pub fn modal(&self) -> bool { self.active || self.dialog.is_some() }

    pub(super) fn covers_chat(&self, pos: (f32,f32)) -> bool {
        self.modal() || (!self.history.is_empty() && get_time()-self.last < 12.0 &&
            Rect::new(8.0,screen_height()-132.0,(screen_width()-16.0).min(610.0),88.0).contains(pos.into()))
    }

    pub fn change_map(&mut self) {
        self.social.bank = None;
        for r in &mut self.ops.receipts { r.expires = 0.0; }
        self.flush_operations(true,false);
        self.ops = operations::Operations::default();
        self.pending_shop = None;
        self.close_trade();
        self.focus(false);
    }

    fn focus(&mut self, active: bool) {
        self.active = active;
        if !active { self.edit.blur(); }
        self.error.clear();
        window::set_ime_enabled(active);
    }

    fn close_trade(&mut self) {
        if matches!(self.trade_wait.take(), Some(TradeWait::Result)) {
            self.closed_shop = self.dialog.as_ref().map(|d| (d.object, d.serial));
        }
        self.dialog = None;
    }

    fn expire_trade(&mut self) -> bool {
        if self.trade_wait.is_none() || get_time() < self.trade_deadline { return false; }
        let message = if matches!(self.trade_wait, Some(TradeWait::Result)) {
            "交易结果未确认，请核对金币和背包后再与商人交互。"
        } else {
            "商店列表加载超时，请重新与商人交互。"
        };
        self.close_trade();
        self.system(message);
        true
    }

    pub fn open(&mut self, rest: &str, name: impl FnOnce(i32) -> String, gold: Option<i32>, has_pet: bool) -> bool {
        self.expire_trade();
        let Some(mut dialog) = Dialog::parse(rest, name, &mut self.pending_shop, gold, has_pet) else { return false };
        if dialog.serial != 0 {
            if self.closed_shop == Some((dialog.object, dialog.reply_to)) {
                self.closed_shop = None;
                self.trade_result(dialog.reply_to, rest.trim_end().ends_with("|refresh"), dialog.body.trim());
                return false;
            }
            if dialog.serial <= self.last_shop_serial { return false; }
            let refresh = dialog.sequence == 333 && rest.trim_end().ends_with("|refresh");
            if dialog.reply_to == 0 {
                if dialog.sequence != 333 || refresh || self.trade_wait.is_some() { return false; }
            } else {
                let Some(old) = self.dialog.as_mut() else { return false };
                if old.object != dialog.object || old.serial != dialog.reply_to { return false; }
                match (self.trade_wait, dialog.sequence) {
                    (Some(TradeWait::Result), 333) if refresh => {
                        old.serial = dialog.serial;
                        self.last_shop_serial = dialog.serial;
                        self.trade_wait = Some(TradeWait::Refresh);
                        self.trade_deadline = get_time()+TRADE_TIMEOUT;
                        self.trade_result(dialog.reply_to, true, "");
                        return false;
                    }
                    (Some(TradeWait::Result), 333) if !refresh => {
                        self.trade_result(dialog.reply_to, false, dialog.body.trim());
                    }
                    (Some(TradeWait::Menu), 333) if !refresh => {}
                    (Some(TradeWait::List(seq)), received) if seq == received && dialog.trade.is_some() => {
                        if old.sequence == received {
                            dialog.frame.position = old.frame.position;
                            dialog.page = old.page.min(dialog.options.len().saturating_sub(1)/dialog.capacity());
                        }
                    }
                    _ => return false,
                }
            }
            self.last_shop_serial = dialog.serial;
        } else if self.trade_wait.is_some() {
            self.close_trade();
        }
        self.pending_shop = None;
        self.trade_wait = None;
        self.focus(false);
        self.dialog = Some(dialog);
        true
    }

    pub fn receive(&mut self, rest: &str) {
        let mut fields = rest.rsplitn(3, ' ');
        let Some(_mode) = fields.next().and_then(integer) else { return };
        let Some(color) = fields.next().and_then(integer) else { return };
        let Some((id, payload)) = fields.next().and_then(|s| s.split_once(' ')) else { return };
        let text = payload.strip_prefix("P|").or_else(|| payload.strip_prefix("S|"))
            .or_else(|| payload.strip_prefix("D|")).unwrap_or(payload)
            .replace("\\n", "\n").replace("\\c", ",").replace("\\z", "|").replace("\\y", "\\");
        #[cfg(all(windows, feature = "automation"))]
        if id == "-1" && text.starts_with("SkillSlot = ") {
            crate::automation::event("gm_notice", &text);
        }
        let tint = match color {
            1 => GREEN, 2 => SKYBLUE, 3 => PINK, 4 => GOLD, 5 => ORANGE,
            _ if id == "-1" => GOLD, _ => WHITE,
        };
        self.push(text, tint);
    }

    pub fn system(&mut self, text: &str) {
        if !text.is_empty() { self.push(text.to_owned(), GOLD); }
    }

    fn push(&mut self, text: String, tint: Color) {
        if self.history.len() == 100 { self.history.pop_front(); }
        self.history.push_back((text, tint));
        self.last = get_time();
    }

    fn channel_rect() -> Rect { Rect::new(8.0, screen_height()-84.0, 82.0, 42.0) }
    fn edit_rect() -> Rect { Rect::new(94.0,screen_height()-84.0,(screen_width()-188.0).max(40.0),42.0) }
    fn send_rect() -> Rect { Rect::new(screen_width()-90.0, screen_height()-84.0, 82.0, 42.0) }

    pub fn update(&mut self, input: &FrameInput, tile: Tile, exit: bool, connection: &Connection,
                  resources: &mut cg_core::resources::Resources) -> bool {
        let key = |k| input.keys_pressed.contains(&k);
        if self.expire_trade() { return true; }
        if let Some(dialog) = &mut self.dialog {
            if let Some(wait) = &mut self.trade_wait {
                if key(KeyCode::Escape) || clicked(input, WindowFrame::close(dialog.panel(),1.0)) {
                    self.close_trade();
                } else if matches!(wait, TradeWait::Refresh) {
                    let choice = if dialog.sequence == 335 { 1 } else { 2 };
                    let line = format!("xD {} {} {} {} 0 {} {choice}", number(tile.x), number(tile.y),
                        number(333), number(dialog.object), dialog.serial);
                    if let Err(error) = connection.send(line) {
                        self.close_trade();
                        self.system(&error);
                    } else {
                        *wait = TradeWait::List(dialog.sequence);
                    }
                }
                return true;
            }
            let action = dialog.update(input);
            if let (Some(grid), Some(trade)) = (dialog.grid(), &mut dialog.trade) {
                trade.prepare(resources,dialog.page*grid.capacity,grid.capacity);
            }
            if let Some((mut button, option)) = action {
                if dialog.shop_local(button, option) { return true; }
                if dialog.trade_local(button, option) { return true; }
                let trade = if button == 1 && dialog.trade.is_some() {
                    let Some(trade) = dialog.trade.as_mut() else { return true };
                    let Some(reply) = trade.reply(option) else {
                        let reason = trade.blocked_reason();
                        trade.clear_selection();
                        self.push(reason.to_owned(),ORANGE);
                        return true;
                    };
                    button = 0;
                    Some(reply)
                } else { None };
                if button >= 0 {
                    let mut line = format!("xD {} {} {} {} {}", number(tile.x), number(tile.y),
                        number(dialog.sequence), number(dialog.object), number(button));
                    if dialog.serial != 0 { line.push_str(&format!(" {}", dialog.serial)); }
                    if let Some(reply) = trade {
                        line.push_str(&format!(" {reply}"));
                    } else if let Some(shop) = &dialog.shop {
                        if button == 0 { line.push_str(&format!(" {}",shop.index(option))); }
                    } else if option != 0 { line.push_str(&format!(" {option}")); }
                    if let Err(error) = connection.send(line) { self.error = error; return true; }
                    if dialog.trade.is_some() && button == 2 {
                        self.trade_wait = Some(TradeWait::Menu);
                        self.trade_deadline = get_time()+TRADE_TIMEOUT;
                        return true;
                    }
                    if dialog.sequence == 333 && button == 0 && matches!(option, 1 | 2) {
                        self.trade_wait = Some(TradeWait::List(if option == 1 { 335 } else { 334 }));
                        self.trade_deadline = get_time()+TRADE_TIMEOUT;
                        return true;
                    }
                    if let Some(trade) = dialog.trade.as_mut().filter(|_| button == 0) {
                        if let Some(r) = trade.receipt(dialog.serial, option) { self.ops.receipts.push(r); }
                        trade.clear_selection();
                        self.trade_wait = Some(TradeWait::Result);
                        self.trade_deadline = get_time()+TRADE_TIMEOUT;
                        return true;
                    }
                    if let Some(shop) = dialog.shop.take() { self.pending_shop = shop.next(button, option); }
                }
                self.dialog = None;
                self.error.clear();
            }
            return true;
        }
        if !self.active && key(KeyCode::Enter) && !exit {
            self.focus(true);
            self.scroll = 0;
            return true;
        }
        if !self.active { return false; }
        if key(KeyCode::Escape) { self.focus(false); return true; }
        if key(KeyCode::Tab) || clicked(input, Self::channel_rect()) {
            self.next_channel();
        }
        if input.wheel.1 > 0.0 { self.scroll = (self.scroll+1).min(self.history.len().saturating_sub(1)); }
        if input.wheel.1 < 0.0 { self.scroll = self.scroll.saturating_sub(1); }
        if self.edit.update(input, Self::edit_rect()) { return true; }
        if (key(KeyCode::Enter) && input.text.is_empty()) || clicked(input, Self::send_rect()) {
            let text = self.edit.text().trim();
            if !text.is_empty() {
                if self.channel == 4 && !text.contains(' ') {
                    self.error = "私聊请输入角色名、空格和消息".into();
                    return true;
                }
                let body = format!("{}{text}", CHANNELS[self.channel].1);
                if let Err(e) = connection.chat(tile.x, tile.y, &body) { self.error = e; return true; }
            }
            self.edit = ChatEdit::default();
            self.scroll = 0;
            self.focus(false);
        }
        true
    }

    pub fn draw(&self, ui: &Ui) {
        let bottom = screen_height();
        if self.active || (!self.history.is_empty() && get_time()-self.last < 12.0) {
            let width = (screen_width()-16.0).min(610.0);
            let end = bottom - if self.active { 90.0 } else { 44.0 };
            let size = 17;
            let height = size as f32+5.0;
            let count = if self.active { 8 } else { 4 };
            let mut y = end;
            for (text,color) in self.history.iter().rev().skip(self.scroll).take(count) {
                for line in ui.wrap(text,width-12.0,size).iter().rev() {
                    if y <= end-count as f32*height { break; }
                    y -= height;
                    draw_rectangle(8.0,y,width,height,Color::from_rgba(8,15,26,196));
                    ui.label(line,14.0,y+size as f32,size,*color);
                }
            }
        }
        if self.active {
            ui.button(Self::channel_rect(), CHANNELS[self.channel].0, true);
            ui.button(Self::send_rect(),"发送",true);
            self.edit.draw(ui,Self::edit_rect());
            let hint = match self.channel {
                2 => "职业频道每条消耗 1 金币    Tab 切换频道    Enter 发送    Esc 收起",
                4 => "私聊格式  角色名 消息    Tab 切换频道    Enter 发送    Esc 收起",
                _ => "Tab 切换频道    Enter 发送    Esc 收起    滚轮查看记录",
            };
            ui.center(hint,bottom-12.0,18,if self.channel == 2 { GOLD } else { SKYBLUE });
        }
        if let Some(dialog) = &self.dialog { dialog.draw(ui); }
        if !self.error.is_empty() { ui.center(&self.error, bottom-98.0,19,ORANGE); }
    }
}
