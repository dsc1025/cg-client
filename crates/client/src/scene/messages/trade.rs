use super::Dialog;
use super::super::assets::{Key, Textures};
use crate::ui::{Ui, CONTENT_TOP, PADDING};
use cg_core::resources::Resources;
use macroquad::prelude::*;

struct Item {
    key: usize,
    image: Option<u32>,
    icon: Option<Key>,
    name: String,
    count: i32,
    detail: String,
    price: Option<i32>,
    limit: i32,
    unit: i32,
}

pub(super) struct Trade {
    pub(super) prompt: String,
    buying: bool,
    gold: Option<i32>,
    rows: Vec<Item>,
    icons: Textures,
    selected: Option<usize>,
    quantity: i32,
}

fn decode(text: &str) -> String {
    text.replace("\\z","|").replace("\\c",",").replace("\\y","\\")
}

#[derive(Clone, Copy)]
pub(super) struct Grid {
    x: f32,
    y: f32,
    side: f32,
    columns: usize,
    pub(super) capacity: usize,
}

impl Grid {
    pub(super) fn cell(self, i: usize) -> Rect {
        let step = self.side+8.0;
        Rect::new(self.x+(i%self.columns) as f32*step,self.y+(i/self.columns) as f32*step,self.side,self.side)
    }
}

impl Trade {
    pub(super) fn prepare(&mut self, resources: &mut Resources, start: usize, count: usize) {
        self.icons.begin();
        for item in self.rows.iter_mut().skip(start).take(count) {
            if let Some(id) = item.image.take() {
                item.icon = resources.picture_by_serial(id).ok().flatten().map(|pic| pic.key);
            }
            if let Some(key) = item.icon { self.icons.prepare_icon(key,resources); }
        }
    }

    pub(super) fn draw_item(&self, ui: &Ui, index: usize, p: Rect, price: &str) {
        let item = &self.rows[index];
        ui.button_sized(p,"",false,16);
        let center = p.x+p.w*0.5;
        let extra = if self.buying { 0.0 } else { 20.0 };
        let icon_y = p.y+(p.h-50.0-extra)*0.5;
        if let Some(icon) = item.icon.and_then(|key| self.icons.get(key)) {
            let size = icon.texture.size();
            let fit = size*((p.h-60.0-extra).min(64.0)/size.x.max(size.y)).min(1.0);
            draw_texture_ex(&icon.texture,center-fit.x*0.5,icon_y-fit.y*0.5,WHITE,
                DrawTextureParams { dest_size: Some(fit), ..Default::default() });
        } else {
            ui.label("?",center-6.0,icon_y+7.0,22,LIGHTGRAY);
        }
        if !self.buying {
            ui.formatted(format_args!("数量 {}",item.count), |text| {
                ui.label(text,center-ui.width(text,15)*0.5,p.y+p.h-31.0,15,LIGHTGRAY);
            });
        }
        for (text,y,color) in [(item.name.as_str(),p.y+p.h-32.0-extra,WHITE),(price,p.y+p.h-9.0,GOLD)] {
            let mut size = 18;
            while size > 13 && ui.width(text,size) > p.w-8.0 { size -= 1; }
            let mut label = text;
            while !label.is_empty() && ui.width(label,size) > p.w-8.0 {
                label = &label[..label.char_indices().next_back().unwrap().0];
            }
            ui.label(label,center-ui.width(label,size)*0.5,y,size,color);
        }
    }

    pub(super) fn parse(buying: bool, body: &str, gold: Option<i32>, title: &mut String) -> Option<Self> {
        let fields: Vec<_> = body.split('|').collect();
        let npc = decode(fields.get(1)?);
        if !npc.is_empty() { *title = npc; }
        let action = if buying { "购买" } else { "出售" };
        title.push_str(&format!(" · {action}"));
        let mut prompt = String::new();
        let (header, width) = if buying { (5,6) } else { (3,10) };
        let records = fields.get(header..)?.chunks_exact(width);
        if !records.remainder().is_empty() { return None; }
        let mut rows = Vec::new();
        for (index, row) in records.enumerate() {
            let name = decode(row[0]);
            let price = row[if buying { 2 } else { 3 }].parse::<i32>().ok().filter(|&p| p >= 0);
            let (key, count, limit, unit, detail) = if buying {
                let stack = row[5].parse::<i32>().ok()?.max(1);
                let usable = if row[4] == "0" { "当前角色无法使用或装备\n" } else { "" };
                (index, 0, i32::MAX, 1, format!("{usable}每格最多 {stack} 件\n{}",decode(row[3])))
            } else {
                let slot = row[4].parse::<usize>().ok()?;
                if !(8..28).contains(&slot) { return None; }
                let count = row[1].parse::<i32>().ok()?;
                let unit = row[9].parse::<i32>().ok()?.max(1);
                let limit = row[8].parse::<i32>().ok()?.min(count / unit);
                if limit <= 0 || price.is_none() { continue; }
                (slot, count, limit, unit, format!("背包第 {} 格，持有 {count} 件，每组 {unit} 件\n{}\n{}",
                    slot-7,decode(row[6]),decode(row[7])))
            };
            let image = row[if buying { 1 } else { 2 }].parse::<u32>().ok().filter(|&id| id > 0);
            rows.push(Item { key, image, icon: None, name, count, detail, price, limit, unit });
        }
        if rows.is_empty() {
            prompt.push_str(if buying { "暂无商品。" } else { "暂无可出售的物品。" });
        }
        Some(Self { prompt, buying, gold, rows, icons: Textures::default(), selected: None, quantity: 1 })
    }

    pub(super) fn labels(&self) -> Vec<String> {
        self.rows.iter().map(|item| {
            match item.price {
                Some(p) if item.unit > 1 => format!("{p} 金币/组"),
                Some(p) => format!("{p} 金币"),
                None => "不可购买".into(),
            }
        }).collect()
    }

    pub(super) fn reply(&self) -> Option<String> {
        let item = self.rows.get(self.selected?)?;
        let total = i64::from(item.price?) * i64::from(self.quantity);
        if !(1..=item.limit).contains(&self.quantity) || total > i64::from(i32::MAX) { return None; }
        if self.buying && self.gold.is_some_and(|g| i64::from(g) < total) { return None; }
        Some(format!("{}|{}",item.key,self.quantity))
    }
}

impl Dialog {
    pub(super) fn grid(&self) -> Option<Grid> {
        let trade = self.trade.as_ref()?;
        if trade.selected.is_some() || trade.rows.is_empty() { return None; }
        let p = self.panel();
        let width = p.w-2.0*PADDING;
        let height = p.h-CONTENT_TOP-PADDING-46.0;
        let columns = ((width+8.0)/136.0).floor().max(2.0) as usize;
        let rows = ((height+8.0)/112.0).floor().max(1.0) as usize;
        let side = ((width+8.0)/columns as f32).min((height+8.0)/rows as f32).min(144.0).floor()-8.0;
        let x = p.x+(p.w-columns as f32*(side+8.0)+8.0)*0.5;
        Some(Grid { x, y: p.y+CONTENT_TOP, side, columns, capacity: columns*rows })
    }

    pub(super) fn trade_local(&mut self, button: i32, option: usize) -> bool {
        let Some(trade) = &mut self.trade else { return false };
        if button < 0 || button == 1 { return false; }
        let index = if let Some(index) = trade.selected {
            if button == 2 {
                trade.selected = None;
                self.options = trade.labels();
                self.body.clone_from(&trade.prompt);
                self.buttons = vec![(2,"返回".into())];
                self.scroll = 0;
                self.page = index / self.capacity();
                return true;
            }
            let delta = match option { 1 => -1, 2 => 1, 3 => -10, 4 => 10, _ => return true };
            trade.quantity = trade.quantity.saturating_add(delta).clamp(1,trade.rows[index].limit);
            index
        } else {
            if button == 2 { return false; }
            let index = option-1;
            trade.selected = Some(index);
            trade.quantity = 1;
            self.page = 0;
            index
        };
        let item = &trade.rows[index];
        self.scroll = 0;
        self.options.clear();
        self.buttons = vec![(2,"返回".into())];
        let Some(price) = item.price.filter(|_| item.limit > 0) else {
            let reason = if trade.buying { "暂不可购买" } else { "商店不收购此物品或数量不足一组" };
            self.body = format!("{}  {reason}\n{}",item.name,item.detail);
            return true;
        };
        let quantity = trade.quantity;
        let total = i64::from(price) * i64::from(quantity);
        self.body = if trade.buying {
            format!("{}   {price} 金币/件   购买 {quantity} 件\n合计 {total} 金币",item.name)
        } else if price == 1 && quantity > 1 {
            format!("{}   可售 {} 组\n出售 {quantity} 组（{} 件）\n已鉴定可得 {total} 金币，未鉴定整笔仅得 1 金币。",
                item.name,item.limit,quantity*item.unit)
        } else {
            format!("{}   {price} 金币/组   可售 {} 组\n出售 {quantity} 组（{} 件），预计获得 {total} 金币",
                item.name,item.limit,quantity*item.unit)
        };
        if trade.reply().is_some() {
            self.buttons.insert(0,(1,if trade.buying { "确认购买" } else { "确认出售" }.into()));
        } else {
            self.body.push_str(if total > i64::from(i32::MAX) { "\n金额超出范围。" } else { "\n金币不足。" });
        }
        if item.limit > 1 {
            self.options = ["-1","+1","-10","+10"].map(String::from).to_vec();
        }
        self.body.push_str(&format!("\n{}",item.detail));
        true
    }
}
