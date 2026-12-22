use cg_core::resources::Resources;
use macroquad::prelude::*;

use super::world::GearPreview;
use crate::input::FrameInput;
use crate::ui::{Ui, WindowFrame, clicked, list_selection, page_step, CONTENT_TOP, PADDING};

const TRIBES: [&str; 11] = ["全部种族","人形系","龙系","不死系","飞行系","昆虫系","植物系","野兽系","特殊系","金属系","其他"];
const PAGE: usize = 8;

#[derive(Default)]
pub(super) struct Album {
    pub frame: WindowFrame,
    pub open: bool,
    flags: Option<[u32; 30]>,
    tribe: usize,
    collected_only: bool,
    entries: Vec<u16>,
    selected: usize,
    preview: Option<GearPreview>,
}

fn row(p: Rect, i: usize) -> Rect {
    Rect::new(p.x+PADDING,p.y+104.0+i as f32*35.0,234.0,31.0)
}

fn arrow(p: Rect, category: bool, next: bool) -> Rect {
    let inset = if category { 0.0 } else { 38.0 };
    Rect::new(p.x+if next { 220.0-inset } else { PADDING+inset },p.y+if category { CONTENT_TOP } else { p.h-PADDING-30.0 },34.0,30.0)
}

fn jump(p: Rect, next: bool) -> Rect {
    Rect::new(p.x+if next { 220.0 } else { PADDING },p.y+p.h-PADDING-30.0,34.0,30.0)
}

fn filter(p: Rect) -> Rect { Rect::new(p.x+p.w-PADDING-148.0,p.y+CONTENT_TOP,148.0,30.0) }

impl Album {
    pub fn bounds(&self) -> Rect {
        self.frame.place(Rect::new((screen_width()-560.0)*0.5,(screen_height()-440.0)*0.5,560.0,440.0))
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.preview = None;
    }

    fn collected(&self, id: u16) -> bool {
        let bit = usize::from(id)-1;
        self.flags.as_ref().is_some_and(|words| words[bit/32] & (1u32 << (bit%32)) != 0)
    }

    pub fn receive(&mut self, text: &str, resources: &mut Resources) -> Option<()> {
        if text.is_empty() { return Some(()); }
        let mut fields = text.split_terminator('|');
        let mut words = [0; 30];
        for word in &mut words { *word = fields.next()?.parse::<i32>().ok()? as u32; }
        if fields.next().is_some() { return None; }
        words[29] &= 0x7fff_ffff;
        if self.flags == Some(words) { return Some(()); }
        self.flags = Some(words);
        self.rebuild(resources);
        Some(())
    }

    fn rebuild(&mut self, resources: &mut Resources) {
        let previous = self.entries.get(self.selected).copied();
        self.entries.clear();
        for id in 1..=959 {
            let entry = resources.album.get(&id);
            if !self.collected(id) && (self.collected_only || entry.is_none()) { continue; }
            if self.tribe != 0 && !entry.is_some_and(|v| v.tribe == self.tribe-1) { continue; }
            self.entries.push(id);
        }
        self.selected = previous.and_then(|id| self.entries.binary_search(&id).ok())
            .or_else(|| self.entries.iter().position(|&id| self.collected(id))).unwrap_or(0);
        if self.open { self.prepare(resources); }
    }

    pub fn prepare(&mut self, resources: &mut Resources) {
        self.preview = None;
        let Some(&id) = self.entries.get(self.selected) else { return };
        if !self.collected(id) { return; }
        if let Some(image) = resources.album.get(&id).map(|v| v.image) {
            self.preview = GearPreview::pet(resources, image);
        }
    }

    pub fn update(&mut self, input: &FrameInput, resources: &mut Resources) -> bool {
        let p = self.bounds();
        if self.frame.drag(input,p,1.0) { return true; }
        if clicked(input,WindowFrame::close(p,1.0)) || input.keys_pressed.contains(&KeyCode::Escape) {
            self.hide();
            return true;
        }
        let inside = p.contains(input.position.into());
        if self.flags.is_none() { return inside; }
        let step = |category| clicked(input,arrow(p,category,true)) as isize
            - clicked(input,arrow(p,category,false)) as isize;
        if step(true) != 0 || clicked(input,filter(p)) {
            if step(true) != 0 {
                self.tribe = (self.tribe as isize + step(true)).rem_euclid(TRIBES.len() as isize) as usize;
            } else { self.collected_only ^= true; }
            self.rebuild(resources);
            return true;
        }
        let page = self.selected / PAGE;
        let count = (self.entries.len() - page*PAGE).min(PAGE);
        let delta = if clicked(input,jump(p,true)) { 10 }
            else if clicked(input,jump(p,false)) { -10 }
            else if inside { page_step(input,step(false)) } else { 0 };
        let target = page.saturating_add_signed(delta).min(self.entries.len().saturating_sub(1)/PAGE);
        let next = if let Some(i) = list_selection(input,count,|i| row(p,i)) {
            page*PAGE+i
        } else if target != page {
            target*PAGE
        } else { self.selected };
        if next != self.selected && next < self.entries.len() {
            self.selected = next;
            self.prepare(resources);
        }
        inside
    }

    pub fn draw(&self, ui: &Ui, resources: &Resources) {
        let p = self.bounds();
        self.frame.draw(ui,p,1.0,"宠物图鉴",0.0);
        let Some(words) = &self.flags else {
            ui.label("等待服务器同步图鉴",p.x+PADDING,p.y+CONTENT_TOP+22.0,18,LIGHTGRAY);
            return;
        };
        for next in [false,true] {
            ui.button_sized(jump(p,next),if next { "+10" } else { "-10" },false,15);
            for category in [false,true] {
                ui.button(arrow(p,category,next),if next { ">" } else { "<" },false);
            }
        }
        ui.label(TRIBES[self.tribe],p.x+99.0,p.y+CONTENT_TOP+22.0,18,SKYBLUE);
        let total: u32 = words.iter().map(|v| v.count_ones()).sum();
        ui.label_fmt(format_args!("收录 {total}"),p.x+275.0,p.y+CONTENT_TOP+22.0,18,GOLD);
        ui.button(filter(p),"只看已收录",self.collected_only);
        let page = self.selected / PAGE;
        let pages = self.entries.len().div_ceil(PAGE);
        ui.formatted(format_args!("{} / {pages}",(page+1).min(pages)),|text| {
            ui.measured_label(text,p.x+137.0-ui.width(text,16)*0.5,p.y+411.0,16,WHITE);
        });
        for (i,&id) in self.entries.iter().skip(page*PAGE).take(PAGE).enumerate() {
            let name = if self.collected(id) {
                resources.album.get(&id).map_or("已收录",|v| v.name.as_str())
            } else { "未收录" };
            ui.formatted(format_args!("{id:03}    {name:.8}"),|label| ui.button(row(p,i),label,page*PAGE+i==self.selected));
        }
        let Some(&id) = self.entries.get(self.selected) else {
            ui.label("暂无符合条件的图鉴",p.x+275.0,p.y+150.0,18,LIGHTGRAY);
            return;
        };
        ui.label_fmt(format_args!("No. {id:03}"),p.x+275.0,p.y+130.0,19,SKYBLUE);
        if !self.collected(id) {
            ui.label("尚未收录",p.x+275.0,p.y+172.0,18,LIGHTGRAY);
            return;
        }
        let Some(entry) = resources.album.get(&id) else {
            ui.label("已收录，缺少本地资料",p.x+275.0,p.y+172.0,18,LIGHTGRAY);
            return;
        };
        ui.label(&entry.name,p.x+275.0,p.y+172.0,21,GOLD);
        if let Some(preview) = &self.preview {
            preview.draw_in(Rect::new(p.x+276.0,p.y+190.0,264.0,174.0));
        }
        let tribe = TRIBES.get(entry.tribe.saturating_add(1)).unwrap_or(&"其他");
        ui.label(tribe,p.x+275.0,p.y+408.0,18,WHITE);
    }
}
