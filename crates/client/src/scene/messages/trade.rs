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
    hover_start: std::cell::Cell<Option<(usize,f64)>>,
}

fn decode(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    super::super::bag::append_field(&mut decoded,text);
    decoded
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

#[derive(Clone, Copy)]
enum Action { Buy, Sell }

pub(super) struct Menu {
    cell: Rect,
    bounds: Rect,
    actions: &'static [Action],
}

impl Menu {
    fn row(&self, i: usize) -> Rect {
        Rect::new(self.bounds.x,self.bounds.y+i as f32*36.0,self.bounds.w,34.0)
    }

    pub(super) fn click(&self, position: Vec2) -> Option<(i32,usize)> {
        self.actions.iter().enumerate().find_map(|(i,action)| {
            if !self.row(i).contains(position) { return None; }
            match action {
                Action::Buy | Action::Sell => Some((1,0)),
            }
        })
    }
}

impl Trade {
    pub(super) fn tooltip(&self, ui: &Ui, index: usize, price: &str) {
        let item = &self.rows[index];
        ui.flush_text();
        ui.item_tooltip(&item.name,price,&item.detail);
    }

    pub(super) fn prepare(&mut self, resources: &mut Resources, start: usize, count: usize) {
        if self.hover_start.get().is_some_and(|(i,_)| !(start..start+count).contains(&i)) {
            self.hover_start.set(None);
        }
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
        self.draw_icon(ui,item,center,icon_y,(p.h-60.0-extra).min(64.0));
        if !self.buying {
            ui.formatted(format_args!("×{}",item.count), |text| {
                ui.label(text,p.x+p.w-ui.width(text,14)-5.0,p.y+16.0,14,WHITE);
            });
            ui.formatted(format_args!("每组 {} 件",item.unit), |text| {
                ui.label(text,center-ui.width(text,15)*0.5,p.y+p.h-31.0,15,LIGHTGRAY);
            });
        }
        let elapsed = if ui.interactive && p.contains(mouse_position().into()) {
            let now = get_time();
            let start = self.hover_start.get().filter(|&(i,_)| i == index).map_or(now,|(_,t)| t);
            self.hover_start.set(Some((index,start)));
            now-start
        } else {
            if self.hover_start.get().is_some_and(|(i,_)| i == index) { self.hover_start.set(None); }
            0.0
        };
        let row = Rect::new(p.x+4.0,p.y+p.h-32.0-extra-10.0-16.0/3.0,p.w-8.0,20.0);
        ui.item_name(&item.name,row,16,true,elapsed);
        let mut size = 18;
        while size > 13 && ui.width(price,size) > p.w-8.0 { size -= 1; }
        let mut label = price;
        while !label.is_empty() && ui.width(label,size) > p.w-8.0 {
            label = &label[..label.char_indices().next_back().unwrap().0];
        }
        ui.label(label,center-ui.width(label,size)*0.5,p.y+p.h-9.0,size,GOLD);
    }

    fn draw_icon(&self, ui: &Ui, item: &Item, x: f32, y: f32, side: f32) {
        if let Some(icon) = item.icon.and_then(|key| self.icons.get(key)) {
            let size = icon.texture.size();
            let fit = size*(side/size.x.max(size.y)).min(1.0);
            draw_texture_ex(&icon.texture,x-fit.x*0.5,y-fit.y*0.5,WHITE,
                DrawTextureParams { dest_size: Some(fit), ..Default::default() });
        } else {
            ui.label("?",x-6.0,y+7.0,22,LIGHTGRAY);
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
                let usable = if row[4] == "0" { "当前角色无法使用或装备\n" } else { "" };
                (index, 0, 1, 1, format!("{usable}{}",decode(row[3])))
            } else {
                let slot = row[4].parse::<usize>().ok()?;
                if !(8..28).contains(&slot) { return None; }
                let count = row[1].parse::<i32>().ok()?;
                let unit = row[9].parse::<i32>().ok()?.max(1);
                let limit = row[8].parse::<i32>().ok()?;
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
        Some(Self { prompt, buying, gold, rows, icons: Textures::default(), selected: None, hover_start: Default::default() })
    }

    pub(super) fn labels(&self) -> Vec<String> {
        self.rows.iter().map(|item| {
            match item.price {
                Some(p) if !self.buying => format!("{p} 金币/组"),
                Some(p) => format!("{p} 金币"),
                None => "不可购买".into(),
            }
        }).collect()
    }

    pub(super) fn reply(&self) -> Option<String> {
        let item = self.rows.get(self.selected?)?;
        let price = item.price?;
        if item.limit < 1 || (self.buying && self.gold.is_some_and(|g| g < price)) { return None; }
        Some(format!("{}|1",item.key))
    }

    pub(super) fn blocked_reason(&self) -> &'static str {
        if !self.buying { "出售失败：该物品不可出售。" }
        else if self.selected.and_then(|i| self.rows.get(i)?.price).is_some() { "购买失败：金币不足。" }
        else { "购买失败：该商品不可购买。" }
    }

    pub(super) fn receipt(&self, serial: u64) -> Option<super::operations::Receipt> {
        let item = self.rows.get(self.selected?)?;
        Some(super::operations::Receipt {
            serial, name: item.name.clone(), buying: self.buying,
            count: item.unit, price: item.price?, icon: item.icon,
            item_seen: None, gold_seen: false, confirmed: false, expires: get_time()+super::TRADE_TIMEOUT,
        })
    }

    pub(super) fn clear_selection(&mut self) -> bool { self.selected.take().is_some() }

    pub(super) fn menu(&self, grid: Grid, start: usize) -> Option<Menu> {
        let i = self.selected?.checked_sub(start)?;
        if i >= grid.capacity { return None; }
        let cell = grid.cell(i);
        let actions: &'static [Action] = if self.buying { &[Action::Buy] } else { &[Action::Sell] };
        let h = actions.len() as f32*36.0-2.0;
        let bounds = Rect::new(cell.x+4.0,cell.y+cell.h-h-4.0,cell.w-8.0,h);
        Some(Menu { cell, bounds, actions })
    }

    pub(super) fn draw_menu(&self, ui: &Ui, menu: Menu) {
        let cell = menu.cell;
        ui.flush_text();
        draw_rectangle_lines(cell.x,cell.y,cell.w,cell.h,3.0,GOLD);
        for (i,action) in menu.actions.iter().enumerate() {
            let row = menu.row(i);
            let enabled = self.reply().is_some();
            let color = if enabled && ui.interactive && row.contains(mouse_position().into()) {
                Color::from_rgba(43,84,118,255)
            } else {
                Color::from_rgba(15,27,39,255)
            };
            draw_rectangle(row.x,row.y,row.w,row.h,color);
            draw_rectangle_lines(row.x,row.y,row.w,row.h,2.0,SKYBLUE);
            let label = match action {
                Action::Buy if self.rows[self.selected.unwrap()].price.is_none() => "不可购买",
                Action::Buy if !enabled => "金币不足",
                Action::Buy => "购买",
                Action::Sell => "出售 1 组",
            };
            ui.label(label,row.x+(row.w-ui.width(label,16))*0.5,row.y+row.h*0.5+16.0/3.0,16,if enabled { WHITE } else { GRAY });
        }
    }
}

impl Dialog {

    pub(super) fn grid(&self) -> Option<Grid> {
        let trade = self.trade.as_ref()?;
        if trade.rows.is_empty() { return None; }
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
        if button != 0 { return false; }
        let index = option-1;
        trade.selected = (trade.selected != Some(index)).then_some(index);
        true
    }
}
