#[cfg(all(windows, feature = "automation"))]
use crate::automation::{mouse_position, is_mouse_button_down};
use cg_core::{coords::Tile,resources::Resources};
use macroquad::prelude::*;
use serde::{Deserialize, Serialize};
use crate::{audio::{Audio,Channel},input::FrameInput,network::Connection,ui::{Skin,Ui,WindowFrame,clicked,CONTENT_TOP,PADDING}};
use super::{bag::{Bag,DropZone},pets::Pets,skills::Skills,status::Status,menu_slot};

#[derive(Clone,Copy,PartialEq,Eq)]
enum Panel { Status, Skills, Bag, Pets, Gear, Album }

const PANELS: [Panel;6] = [Panel::Status,Panel::Skills,Panel::Bag,Panel::Pets,Panel::Gear,Panel::Album];
const MENU: [(Panel,&str);5] = [(Panel::Status,"状态"),(Panel::Skills,"技能"),(Panel::Gear,"装备"),
    (Panel::Bag,"物品"),(Panel::Pets,"宠物")];
const VOLUME_ROWS: [(usize,Channel,&str);2] = [(4,Channel::Music,"音乐音量"),(5,Channel::Effect,"音效音量")];
const KEYS: [KeyCode;5] = [KeyCode::C,KeyCode::K,KeyCode::B,KeyCode::P,KeyCode::V];

#[derive(Default,Deserialize,Serialize)]
#[serde(default)]
struct Preferences {
    warm: bool,
    hide_names: bool,
    show_stats: Option<bool>,
    muted: Option<bool>,
    music_volume: Option<u8>,
    effect_volume: Option<u8>,
    skin: Skin,
    positions: Vec<[f32;2]>,
}

impl Preferences {
    fn load() -> Self {
        std::fs::read_to_string("client-ui.toml").ok()
            .and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
    }
}

pub(crate) fn apply_preferences(config: &mut crate::config::Config) {
    let prefs = Preferences::load();
    if let Some(value) = prefs.show_stats { config.show_stats = value; }
    if let Some(value) = prefs.muted { config.audio.muted = value; }
    if let Some(value) = prefs.music_volume { config.audio.music_volume = value.min(100); }
    if let Some(value) = prefs.effect_volume { config.audio.effect_volume = value.min(100); }
}

#[derive(Default)]
pub(super) struct Desktop {
    pub status: Status,
    pub skills: Skills,
    pub bag: Bag,
    pub pets: Pets,
    pub album: super::album::Album,
    order: Vec<Panel>,
    prefs: Preferences,
    settings: bool,
    pub(super) logout: bool,
    pub(super) quit: bool,
    frame: WindowFrame,
    note: String,
    held: Option<KeyCode>,
}

impl Desktop {
    pub fn new() -> Self {
        let prefs = Preferences::load();
        let mut d = Self { prefs, ..Self::default() };
        for (i,id) in PANELS.into_iter().enumerate() {
            if let Some([x,y]) = d.prefs.positions.get(i).copied() {
                if x.is_finite() && y.is_finite() && x >= 0.0 && y >= 0.0 {
                    d.window(id).position = Some(vec2(x,y));
                }
            }
        }
        d
    }

    fn window(&mut self, id: Panel) -> &mut WindowFrame {
        match id {
            Panel::Status => &mut self.status.frame,
            Panel::Skills => &mut self.skills.frame,
            Panel::Bag => &mut self.bag.frame,
            Panel::Gear => &mut self.bag.gear.frame,
            Panel::Pets => &mut self.pets.frame,
            Panel::Album => &mut self.album.frame,
        }
    }

    fn bounds(&self, id: Panel) -> Rect {
        match id {
            Panel::Status => self.status.bounds(),
            Panel::Skills => self.skills.bounds(),
            Panel::Bag => self.bag.bounds(),
            Panel::Gear => self.bag.panel_layout(true).bounds,
            Panel::Pets => self.pets.bounds(),
            Panel::Album => self.album.bounds(),
        }
    }

    fn hit(&self, pos: (f32,f32)) -> Option<Panel> {
        self.order.iter().rev().copied().find(|&id| self.bounds(id).contains(pos.into()))
    }

    fn front(&mut self, id: Panel) {
        self.order.retain(|&p| p != id);
        self.order.push(id);
    }

    fn close(&mut self, id: Panel) {
        self.window(id).grab = None;
        match id {
            Panel::Status => self.status.hide(),
            Panel::Skills => self.skills.hide(),
            Panel::Bag => self.bag.hide(),
            Panel::Gear => self.bag.gear.hide(),
            Panel::Pets => self.pets.hide(),
            Panel::Album => self.album.hide(),
        }
        self.order.retain(|&p| p != id);
    }

    pub fn close_all(&mut self) {
        for id in PANELS { self.close(id); }
        self.settings = false;
        self.frame.grab = None;
        self.held = None;
    }

    pub fn modal(&self) -> bool { self.settings || !self.order.is_empty() }
    pub fn editing(&self) -> bool { self.settings || self.bag.editing_quantity() || self.status.editing() || self.pets.editing() }

    fn toggle(&mut self, id: Panel) {
        if self.order.last() == Some(&id) {
            self.close(id);
            return;
        }
        match id {
            Panel::Status => self.status.open = true,
            Panel::Skills => self.skills.open = true,
            Panel::Bag => self.bag.open = true,
            Panel::Gear => self.bag.gear.open = true,
            Panel::Pets => self.pets.open = true,
            Panel::Album => self.album.open = true,
        }
        self.front(id);
    }

    pub fn show_names(&self) -> bool { !self.prefs.hide_names }

    fn settings_rect(&self) -> Rect {
        let bottom = Self::option(Rect::new(0.0,0.0,406.0,0.0),7);
        let height = bottom.y + bottom.h + PADDING + if self.note.is_empty() { 0.0 } else { 26.0 };
        self.frame.place(Rect::new((screen_width()-406.0)*0.5,(screen_height()-height)*0.5,406.0,height))
    }

    fn option(p: Rect,i: usize) -> Rect {
        Rect::new(p.x+PADDING,p.y+CONTENT_TOP+42.0*i as f32,p.w-2.0*PADDING,34.0)
    }

    fn volume_button(row: Rect, plus: bool) -> Rect {
        Rect::new(row.x+row.w-if plus { 42.0 } else { 94.0 },row.y,42.0,row.h)
    }

    fn save(&mut self) {
        let positions = PANELS.iter().map(|&id| {
            self.window(id).position.map_or([-1.0,-1.0],|v| [v.x,v.y])
        }).collect();
        self.prefs.positions = positions;
        self.note = match toml::to_string(&self.prefs) {
            Ok(s) if std::fs::write("client-ui.toml",s.as_bytes()).is_ok() => "",
            _ => "自动保存失败，请检查工作目录权限",
        }.into();
    }

    fn settings_input(&mut self, input: &FrameInput, audio: &mut Audio, show_stats: &mut bool) {
        let p = self.settings_rect();
        if self.frame.drag(input,p,1.0) { return; }
        if clicked(input,WindowFrame::close(p,1.0)) || input.keys_pressed.contains(&KeyCode::Escape) {
            self.settings = false;
            return;
        }
        if clicked(input,Self::option(p,0)) {
            self.prefs.warm ^= true;
        } else if clicked(input,Self::option(p,1)) {
            self.prefs.hide_names ^= true;
        } else if clicked(input,Self::option(p,2)) {
            *show_stats ^= true;
            self.prefs.show_stats = Some(*show_stats);
        } else if clicked(input,Self::option(p,3)) {
            audio.toggle_mute();
            self.prefs.muted = Some(audio.config.muted);
        } else {
            for (index,channel,_) in VOLUME_ROWS {
                let row = Self::option(p,index);
                let plus = clicked(input,Self::volume_button(row,true));
                if !plus && !clicked(input,Self::volume_button(row,false)) { continue; }
                audio.adjust(channel,if plus { 5 } else { -5 });
                let value = Some(audio.volume(channel));
                match channel {
                    Channel::Music => self.prefs.music_volume = value,
                    Channel::Effect => self.prefs.effect_volume = value,
                }
                self.save();
                return;
            }
            if clicked(input,Self::option(p,6)) {
                self.close_all();
                self.logout = true;
            } else if clicked(input,Self::option(p,7)) {
                self.close_all();
                self.quit = true;
            }
            return;
        }
        self.save();
    }

    pub fn update(&mut self,input:&FrameInput,connection:&Connection,resources:&mut Resources,
                  tile:Option<Tile>,audio:&mut Audio,show_stats:&mut bool,minimap:&mut super::world::MiniMap,
                  empty_ground: bool) -> bool {
        let key = |k| input.keys_pressed.contains(&k);
        let down = |k| input.keys_down.contains(&k);
        let ctrl = down(KeyCode::LeftControl) || down(KeyCode::RightControl);
        let shift = down(KeyCode::LeftShift) || down(KeyCode::RightShift);
        self.prefs.show_stats.get_or_insert(*show_stats);
        if self.settings { self.settings_input(input,audio,show_stats); return true; }
        self.pets.prepare_gear(&mut self.bag,resources);
        if self.pets.editing() {
            self.pets.update(input,connection,tile,&mut self.bag,resources);
            if !self.pets.open { self.close(Panel::Pets); }
            return true;
        }
        if self.status.editing() {
            self.status.update(input,connection);
            if !self.status.open { self.close(Panel::Status); }
            return true;
        }
        if self.bag.editing_quantity() {
            self.bag.update(input,connection,tile,self.status.gold());
            if !self.bag.open { self.close(Panel::Bag); }
            return true;
        }
        let top = self.order.last().copied();
        let moving = top.is_some_and(|id| self.window(id).grab.is_some());
        let captured = self.skills.dragging() || self.pets.dragging() || moving;
        let hit = self.hit(input.position);
        if self.bag.update_quick_drag(input,hit.is_none(),connection) { return true; }
        if self.bag.dragging() {
            let zone = match hit {
                Some(Panel::Bag) => DropZone::Bag,
                Some(Panel::Gear) => DropZone::Gear,
                Some(Panel::Pets) if self.pets.equipping() => DropZone::Pet,
                Some(_) => DropZone::Blocked,
                None if Bag::quick_hit(input.position).is_some() => DropZone::Quick,
                None if Status::hud_rect().is_some_and(|r| r.contains(input.position.into())) => DropZone::Blocked,
                None if empty_ground => DropZone::Ground,
                None => DropZone::Blocked,
            };
            self.bag.update_drag(input,connection,tile,zone,&self.pets);
            return true;
        }
        if !captured {
            if key(KeyCode::Enter) && !input.left.pressed && !input.right.pressed { return false; }
            if !ctrl && !shift && !down(KeyCode::LeftAlt) && !down(KeyCode::RightAlt) {
                if let Some(i) = [KeyCode::F1,KeyCode::F2,KeyCode::F3].into_iter().position(|k| key(k)) {
                    self.bag.use_shortcut(i,connection,tile);
                    return true;
                }
                for (i,k) in KEYS.into_iter().enumerate() {
                    if key(k) {
                        self.held = Some(k);
                        self.toggle(PANELS[i]);
                        return true;
                    }
                }
            }
            if self.held.is_some_and(down) { return true; }
            self.held = None;
            if key(KeyCode::Escape) && top.is_none() {
                self.settings = true;
                return true;
            }
            if hit.is_none() && input.position.1 >= screen_height()-38.0 && !key(KeyCode::Escape) {
                for (i,(id,_)) in MENU.into_iter().enumerate() {
                    if clicked(input,menu_slot(i)) { self.toggle(id); return true; }
                }
                if clicked(input,menu_slot(6)) { minimap.toggle(); return true; }
                if clicked(input,menu_slot(7)) {
                    self.toggle(Panel::Album);
                    if self.album.open { self.album.prepare(resources); }
                    return true;
                }
                if clicked(input,menu_slot(8)) { self.settings = true; }
                if let Some(i) = Bag::quick_hit(input.position) {
                    if input.left.pressed || input.right.pressed {
                        self.bag.press_shortcut(i,input,connection);
                    }
                }
                if input.left.pressed || input.right.pressed || input.wheel.1 != 0.0 { return true; }
            }
            if hit.is_none() && Status::hud_rect().is_some_and(|p| p.contains(input.position.into())) && !key(KeyCode::Escape) {
                if input.left.pressed { self.toggle(Panel::Status); }
                return true;
            }
            if let Some(id) = hit {
                if input.left.pressed || input.right.pressed || input.wheel.1 != 0.0 { self.front(id); }
            }
        }
        let Some(id) = self.order.last().copied() else { return ctrl };
        let (used,open) = match id {
            Panel::Status => (self.status.update(input,connection),self.status.open),
            Panel::Skills => (self.skills.update(input,connection,&self.bag,tile.is_some(),self.status.mp()),self.skills.open),
            Panel::Bag => (self.bag.update(input,connection,tile,self.status.gold()),self.bag.open),
            Panel::Gear => (self.bag.update_gear(input,connection),self.bag.gear.open),
            Panel::Pets => (self.pets.update(input,connection,tile,&mut self.bag,resources),self.pets.open),
            Panel::Album => (self.album.update(input,resources),self.album.open),
        };
        if moving && input.left.released { self.save(); }
        if !open { self.close(id); }
        used || captured || hit.is_some() || ctrl
    }

    pub fn themed(&self, ui: &Ui) -> Ui {
        let mut themed = ui.clone();
        themed.skin = if self.prefs.warm { Skin::warm() } else { self.prefs.skin };
        themed
    }

    pub fn draw(&self, ui: &Ui, audio: &Audio, resources: &Resources, minimap: &super::world::MiniMap) {
        let mut ui = ui.clone();
        self.status.hud(&ui);
        let hit = self.hit(mouse_position());
        ui.interactive = hit.is_none() && !self.settings;
        for (i,(id,label)) in MENU.into_iter().enumerate() {
            let active = self.order.contains(&id);
            ui.button_sized(menu_slot(i),label,active,18);
        }
        let r = menu_slot(5);
        ui.label("名片",r.x+(r.w-ui.width("名片",18))*0.5,r.y+23.0,18,GRAY);
        minimap.draw_button(&ui,menu_slot(6));
        ui.button_sized(menu_slot(7),"图鉴",self.album.open,18);
        ui.button_sized(menu_slot(8),"系统",false,18);
        self.bag.draw_quick(&ui);
        for &id in &self.order {
            ui.interactive = !self.settings && hit == Some(id);
            let _text = ui.text_layer();
            match id {
                Panel::Status => self.status.draw(&ui),
                Panel::Skills => self.skills.draw(&ui,&self.bag,self.status.mp()),
                Panel::Bag => self.bag.draw(&ui,self.status.gold()),
                Panel::Gear => self.bag.draw_gear(&ui),
                Panel::Pets => self.pets.draw(&ui,&self.bag),
                Panel::Album => self.album.draw(&ui,resources),
            }
        }
        ui.interactive = true;
        let _text = ui.text_layer();
        if self.settings {
            let p = self.settings_rect();
            self.frame.draw(&ui,p,1.0,"系统设置",0.0);
            ui.checkbox(Self::option(p,0),"暖色主题",self.prefs.warm);
            ui.checkbox(Self::option(p,1),"显示角色名称",self.show_names());
            ui.checkbox(Self::option(p,2),"显示性能信息",self.prefs.show_stats.unwrap_or_default());
            ui.checkbox(Self::option(p,3),"游戏静音",audio.config.muted);
            for (index,channel,label) in VOLUME_ROWS {
                let row = Self::option(p,index);
                ui.label(&format!("{label}   {}%",audio.volume(channel)),row.x+10.0,row.y+23.0,18,WHITE);
                ui.button(Self::volume_button(row,false),"-",false);
                ui.button(Self::volume_button(row,true),"+",false);
            }
            ui.button(Self::option(p,6),"登出游戏",false);
            ui.button(Self::option(p,7),"退出游戏",false);
            if !self.note.is_empty() {
                ui.label(&self.note,p.x+PADDING,p.y+p.h-PADDING,17,GOLD);
            }
        } else if self.bag.dragging() {
            self.bag.draw_drag(&ui,&self.pets);
        } else if is_mouse_button_down(MouseButton::Left) {
            self.bag.draw_quick_drag(&ui);
        } else if !self.bag.editing_quantity() {
            match hit {
                Some(Panel::Bag) => self.bag.tooltip(&ui),
                Some(Panel::Gear) => self.bag.gear_tooltip(&ui,&self.bag.panel_layout(true),false),
                Some(Panel::Skills) => self.skills.tooltip(&ui),
                Some(Panel::Pets) => self.pets.tooltip(&ui,&self.bag),
                _ => {}
            }
        }
    }
}
