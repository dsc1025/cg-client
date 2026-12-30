use macroquad::prelude::*;
use crate::{config::Server, input::FrameInput, ui::{Ui, clicked, list_selection, page_step}};
use super::{Scene, login::Login};

pub(super) struct Picker {
    entries: Vec<Server>,
    selected: usize,
}

struct Layout {
    first: Rect,
    rows: usize,
}

fn display_name(server: &Server, index: usize) -> String {
    let address = server.address.trim();
    if !address.is_empty() {
        address.to_owned()
    } else if server.name.trim().is_empty() {
        format!("服务器 {}",index+1)
    } else {
        server.name.trim().to_owned()
    }
}

impl Layout {
    fn new(count: usize) -> Self {
        let rows = (((screen_height()-226.0)/54.0) as usize).clamp(1,6).min(count);
        let width = (screen_width()-40.0).clamp(240.0,400.0);
        let y = ((screen_height()-rows as f32*54.0)*0.5-18.0).round();
        Self { first: Rect::new(((screen_width()-width)*0.5).round(),y,width,42.0), rows }
    }

    fn row(&self, i: usize) -> Rect {
        Rect { y: self.first.y+i as f32*54.0, ..self.first }
    }

    fn back(&self) -> Rect {
        Rect { y: self.row(self.rows).y+36.0, ..self.first }
    }
}

impl Picker {
    pub(super) fn new(entries: Vec<Server>) -> Self {
        Self { entries, selected: 0 }
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn automation_server(&mut self, server: Option<usize>) -> Result<&str,&'static str> {
        let index = match server {
            Some(n) => n.checked_sub(1).ok_or("server starts at 1")?,
            None if self.entries.len() == 1 => 0,
            None => return Err("specify configured server number"),
        };
        let entry = self.entries.get(index).ok_or("unknown server")?;
        let address = entry.address.trim();
        if address.is_empty() { return Err("empty server address"); }
        self.selected = index;
        Ok(address)
    }

    pub(super) fn update(&mut self, input: &FrameInput) -> Option<Scene> {
        let key = |k| input.keys_pressed.contains(&k);
        let count = self.entries.len();
        let layout = Layout::new(count);
        if key(KeyCode::Escape) || clicked(input,layout.back()) {
            return Some(Scene::Title { elapsed: 0.0 });
        }
        if count == 0 { return None; }
        let step = page_step(input,0);
        if key(KeyCode::Up) {
            self.selected = (self.selected+count-1)%count;
        } else if key(KeyCode::Down) {
            self.selected = (self.selected+1)%count;
        } else if step != 0 {
            self.selected = self.selected.saturating_add_signed(step*layout.rows as isize).min(count-1);
        }
        let start = self.selected/layout.rows*layout.rows;
        if let Some(i) = list_selection(input,layout.rows.min(count-start),|i| layout.row(i)) {
            self.selected = start+i;
        } else if !key(KeyCode::Enter) {
            return None;
        }
        let address = self.entries[self.selected].address.trim();
        if address.is_empty() { return None; }
        let name = display_name(&self.entries[self.selected],self.selected);
        Some(Scene::Login(Box::new(Login::new(address.to_owned(),name))))
    }

    pub(super) fn draw(&self, ui: &Ui) {
        clear_background(Color::from_rgba(17,24,34,255));
        let _text = ui.text_layer();
        let count = self.entries.len();
        let layout = Layout::new(count);
        ui.center("选择服务器",layout.first.y-60.0,36,WHITE);
        ui.button(layout.back(),"返回标题",false);
        if count == 0 {
            ui.center("暂无服务器",layout.first.y+24.0,20,GOLD);
            return;
        }
        let page = self.selected/layout.rows;
        if count > layout.rows {
            ui.center(&format!("{} / {}",page+1,count.div_ceil(layout.rows)),layout.first.y-24.0,18,LIGHTGRAY);
        }
        let start = page*layout.rows;
        for (i,server) in self.entries.iter().skip(start).take(layout.rows).enumerate() {
            let label = display_name(server,start+i);
            ui.button(layout.row(i),&label,start+i == self.selected);
        }
        let server = &self.entries[self.selected];
        if server.address.trim().is_empty() {
            ui.center("请在 client.toml 中配置服务器地址",layout.back().y-24.0,18,GOLD);
        }
    }
}
