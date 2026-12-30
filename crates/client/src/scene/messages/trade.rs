#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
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
    choosing_quantity: bool,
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

const QUANTITIES: [(usize,&str); 2] = [(1,"购买x1"), (20,"购买x20")];

pub(super) struct Menu {
    cell: Rect,
    button: Rect,
    dropdown: Option<Rect>,
    choose: bool,
}

impl Menu {
    fn row(bounds: Rect, i: usize) -> Rect {
        Rect::new(bounds.x,bounds.y+i as f32*26.0,bounds.w,26.0)
    }

    pub(super) fn click(&self, position: Vec2) -> Option<(i32,usize)> {
        if let Some(bounds) = self.dropdown {
            for (i,(quantity,_)) in QUANTITIES.iter().enumerate() {
                if Self::row(bounds,i).contains(position) { return Some((1,*quantity)); }
            }
        }
        self.button.contains(position).then_some((1,if self.choose { 0 } else { 1 }))
    }
}

impl Trade {
    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn snapshot(&self) -> cg_pipe::Value {
        let rows = self.rows.iter().enumerate().map(|(i,r)|cg_pipe::json!({
            "index":i,"name":r.name,"count":r.count,"price":r.price,"limit":r.limit,"unit":r.unit
        })).collect::<Vec<_>>();
        cg_pipe::json!({"buying":self.buying,"gold":self.gold,"selected":self.selected,
            "choosing_quantity":self.choosing_quantity,"rows":rows})
    }

    pub(super) fn tooltip(&self, ui: &Ui, index: usize, price: &str) {
        if self.choosing_quantity { return; }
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
                let limit = if matches!(row[5], "20" | "40") { 20 } else { 1 };
                (index, 0, limit, 1, format!("{usable}{}",decode(row[3])))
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
        Some(Self { prompt, buying, gold, rows, icons: Textures::default(), selected: None, choosing_quantity: false, hover_start: Default::default() })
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

    fn total(&self, quantity: usize) -> Option<i32> {
        let item = self.rows.get(self.selected?)?;
        if quantity != 1 && !(self.buying && quantity == 20 && item.limit == 20) { return None; }
        let total = item.price?.checked_mul(quantity as i32)?;
        if self.buying && self.gold.is_some_and(|g| g < total) { return None; }
        Some(total)
    }

    pub(super) fn reply(&self, quantity: usize) -> Option<String> {
        self.total(quantity)?;
        Some(format!("{}|{quantity}",self.rows.get(self.selected?)?.key))
    }

    pub(super) fn blocked_reason(&self) -> &'static str {
        if !self.buying { "出售失败：该物品不可出售。" }
        else if self.selected.and_then(|i| self.rows.get(i)?.price).is_some() { "购买失败：金币不足。" }
        else { "购买失败：该商品不可购买。" }
    }

    pub(super) fn receipt(&self, serial: u64, quantity: usize) -> Option<super::operations::Receipt> {
        let item = self.rows.get(self.selected?)?;
        Some(super::operations::Receipt {
            serial, name: item.name.clone(), buying: self.buying,
            count: item.unit.checked_mul(quantity as i32)?, price: self.total(quantity)?, icon: item.icon,
            item_seen: None, gold_seen: false, confirmed: false, expires: get_time()+super::TRADE_TIMEOUT,
        })
    }

    pub(super) fn clear_selection(&mut self) -> bool {
        self.choosing_quantity = false;
        self.selected.take().is_some()
    }

    pub(super) fn menu(&self, grid: Grid, start: usize) -> Option<Menu> {
        let index = self.selected?;
        let i = index.checked_sub(start)?;
        if i >= grid.capacity { return None; }
        let cell = grid.cell(i);
        let button = Rect::new(cell.x+4.0,cell.y+cell.h-38.0,cell.w-8.0,34.0);
        let choose = self.buying && self.rows[index].limit == 20 && self.total(1).is_some();
        let dropdown = (choose && self.choosing_quantity).then(|| {
            let h = QUANTITIES.len() as f32*26.0;
            Rect::new(button.x,button.y-h-3.0,button.w,h)
        });
        Some(Menu { cell, button, dropdown, choose })
    }

    pub(super) fn draw_menu(&self, ui: &Ui, menu: Menu) {
        let cell = menu.cell;
        ui.flush_text();
        draw_rectangle_lines(cell.x,cell.y,cell.w,cell.h,3.0,GOLD);
        let row = menu.button;
        let enabled = self.total(1).is_some();
        let mouse = mouse_position().into();
        let background = Color::from_rgba(15,27,39,255);
        let hover = Color::from_rgba(43,84,118,255);
        let color = if enabled && ui.interactive && row.contains(mouse) { hover } else { background };
        draw_rectangle(row.x,row.y,row.w,row.h,color);
        draw_rectangle_lines(row.x,row.y,row.w,row.h,2.0,SKYBLUE);
        let label = if !self.buying { "出售 1 组" }
            else if self.rows[self.selected.unwrap()].price.is_none() { "不可购买" }
            else if !enabled { "金币不足" }
            else { "购买" };
        ui.label(label,row.x+(row.w-ui.width(label,16))*0.5,row.y+row.h*0.5+16.0/3.0,16,if enabled { WHITE } else { GRAY });
        if let Some(r) = menu.dropdown {
            ui.flush_text();
            draw_rectangle(r.x,r.y,r.w,r.h,background);
            for (i,&(quantity,label)) in QUANTITIES.iter().enumerate() {
                let row = Menu::row(r,i);
                let enabled = self.total(quantity).is_some();
                if enabled && ui.interactive && row.contains(mouse) {
                    draw_rectangle(row.x,row.y,row.w,row.h,hover);
                }
                let color = if enabled { WHITE } else { GRAY };
                ui.label(label,row.x+8.0,row.y+row.h*0.5+16.0/3.0,16,color);
            }
            draw_rectangle_lines(r.x,r.y,r.w,r.h,2.0,SKYBLUE);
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
        if button == 1 && option == 0 {
            trade.choosing_quantity = !trade.choosing_quantity;
            return true;
        }
        trade.choosing_quantity = false;
        if button != 0 { return false; }
        let index = option-1;
        trade.selected = (trade.selected != Some(index)).then_some(index);
        true
    }
}
