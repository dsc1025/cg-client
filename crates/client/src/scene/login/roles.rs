#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
use macroquad::prelude::*;
use cg_core::resources::Resources;
use crate::{input::FrameInput, ui::{Ui, clicked}};
use crate::scene::world::RolePreview;

pub(super) struct Role {
    pub place: usize,
    pub(super) name: String,
    job: String,
    abilities: [String;5],
    elements: [String;4],
    preview: Option<RolePreview>,
    pub registration: i32,
    pub guild_leader: bool,
    pub image: u32,
}

impl Role {
    pub fn release_preview(&mut self) { self.preview = None; }

    pub fn parse(name: &str, values: &[&str], resources: &Resources) -> Result<Self,String> {
        if values.len() < 19 { return Err("角色字段不完整".into()); }
        let image = values[17].parse().unwrap_or(0);
        Ok(Self {
            place: values[0].parse().map_err(|_| "角色位置无效")?,
            name: name.to_owned(),
            job: format!("Lv.{}    {}",values[2],values[15]),
            abilities: std::array::from_fn(|i| values[i+3].to_owned()),
            elements: std::array::from_fn(|i| values[i+8].to_owned()),
            preview: RolePreview::new(resources,image),
            registration: values[14].parse().map_err(|_| "角色编号无效")?,
            guild_leader: values[18].parse::<i32>().map_err(|_| "家族职务无效")? == 0,
            image,
        })
    }
}

pub(super) struct Layout {
    slots: [Rect;2],
    enter: Rect,
    pub delete: Rect,
    pub confirm: Rect,
    pub back: Rect,
}

impl Layout {
    pub fn new() -> Self {
        let w = ((screen_width()-48.0)*0.5).clamp(136.0,264.0);
        let x = (screen_width()*0.5).round();
        let y = ((screen_height()-440.0)*0.5).round().max(0.0);
        let slots = [Rect::new(x-w-8.0,y+84.0,w,184.0),Rect::new(x+8.0,y+84.0,w,184.0)];
        let width = (2.0*w-8.0)/3.0;
        let enter = Rect::new(x-width*0.5,y+388.0,width,42.0);
        let delete = Rect::new(enter.x-width-12.0,enter.y,width,42.0);
        let back = Rect::new(enter.x+width+12.0,enter.y,width,42.0);
        let confirm = Rect::new(enter.x,enter.y-58.0,width,42.0);
        Self { slots, enter, delete, confirm, back }
    }

    pub fn cancel_delete(&self, input: &FrameInput) -> bool {
        clicked(input,self.enter)
            || input.keys_pressed.contains(&KeyCode::Escape)
    }

    pub fn draw_delete(&self, ui: &Ui, role: &Role, message: &str, pending: bool) {
        let top = self.slots[0].y;
        ui.center("删除角色",top-32.0,32,WHITE);
        ui.center(&role.name,top+40.0,if screen_width() < 520.0 { 16 } else { 24 },GOLD);
        ui.center(&role.job,top+78.0,18,LIGHTGRAY);
        ui.center("角色删除后无法恢复",top+138.0,21,RED);
        if !pending {
            ui.center("按住 Ctrl 并点击确认删除",top+178.0,18,WHITE);
            ui.button_sized(self.confirm,"确认删除",false,17);
            ui.button_sized(self.enter,"取消",true,17);
        }
        ui.center(message,top+220.0,16,GOLD);
    }

    fn indices(roles: &[Role], selected: usize) -> [Option<usize>;2] {
        if roles.len() == 1 && roles[0].place == 1 { return [None,Some(0)]; }
        let start = selected/2*2;
        std::array::from_fn(|i| (start+i < roles.len()).then_some(start+i))
    }

    pub fn create_slot(&self, roles: &[Role], input: &FrameInput) -> Option<usize> {
        if roles.is_empty() && input.keys_pressed.contains(&KeyCode::Enter) { return Some(0); }
        Self::indices(roles,0).iter().enumerate().position(|(i,index)|
            index.is_none() && roles.iter().all(|role| role.place != i) && clicked(input,self.slots[i]))
    }

    pub fn update(&self, roles: &mut [Role], selected: &mut usize, input: &FrameInput,
                  resources: &mut Resources, dt: f32) -> bool {
        let n = roles.len();
        if n == 0 { return false; }
        let key = |k| input.keys_pressed.contains(&k);
        if key(KeyCode::Left) || key(KeyCode::Up) || input.wheel.1 > 0.0 {
            *selected = (*selected+n-1)%n;
        } else if key(KeyCode::Right) || key(KeyCode::Down) || input.wheel.1 < 0.0 {
            *selected = (*selected+1)%n;
        }
        for (slot,index) in self.slots.iter().zip(Self::indices(roles,*selected)) {
            let Some(i) = index else { continue };
            if clicked(input,*slot) { *selected = i; }
            if let Some(preview) = &mut roles[i].preview { preview.update(resources,dt); }
        }
        key(KeyCode::Enter) || clicked(input,self.enter)
    }

    pub fn draw(&self, ui: &Ui, roles: &[Role], selected: usize, server: &str, message: &str, pending: bool) {
        let top = self.slots[0].y;
        ui.center("选择角色",top-48.0,34,WHITE);
        ui.center(server,top-17.0,17,SKYBLUE);
        for (place,(slot,index)) in self.slots.iter().zip(Self::indices(roles,selected)).enumerate() {
            let x = slot.x+slot.w*0.5;
            let y = slot.y;
            let active = index == Some(selected);
            let available = roles.len() < 2 && roles.iter().all(|role| role.place != place);
            let hover = !pending && (index.is_some() || available) && slot.contains(mouse_position().into());
            let tint = if active { GOLD } else if hover { SKYBLUE } else { GRAY };
            if active || hover {
                draw_rectangle(slot.x,y,slot.w,slot.h,Color::from_rgba(30,55,74,145));
            }
            draw_rectangle(slot.x,y+slot.h-2.0,slot.w,2.0,tint);
            let center = |text: &str, dy: f32, size, color| {
                let width = ui.width(text,size);
                if width <= slot.w-12.0 {
                    ui.measured_label(text,x-width*0.5,y+dy,size,color);
                    return;
                }
                let mut label = text.to_owned();
                let limit = slot.w-12.0-ui.width("…",size);
                while label.pop().is_some() && ui.width(&label,size) > limit {}
                label.push('…');
                ui.measured_label(&label,x-ui.width(&label,size)*0.5,y+dy,size,color);
            };
            let Some(i) = index else {
                if !available { center("空位",98.0,20,GRAY); }
                else { center("创建角色",98.0,20,if pending { GRAY } else { SKYBLUE }); }
                continue
            };
            let role = &roles[i];
            draw_ellipse(x,y+105.0,38.0,9.0,0.0,Color::new(0.0,0.0,0.0,0.35));
            if !role.preview.as_ref().is_some_and(|preview| preview.draw(x,y+104.0)) {
                center("暂无预览",68.0,16,GRAY);
            }
            center(&role.name,139.0,22,if active { GOLD } else { WHITE });
            center(&role.job,166.0,18,LIGHTGRAY);
        }
        if let Some(role) = roles.get(selected) {
            let size = if screen_width() < 460.0 { 14 } else { 18 };
            let [v,s,t,q,m] = &role.abilities;
            let [earth,water,fire,wind] = &role.elements;
            ui.center(&format!("体力 {v}   力量 {s}   强度 {t}   速度 {q}   魔法 {m}"),top+216.0,size,WHITE);
            ui.center(&format!("地 {earth}    水 {water}    火 {fire}    风 {wind}"),top+244.0,size,SKYBLUE);
            super::draw_action(ui,self.delete,"删除角色",false,17,pending);
            super::draw_action(ui,self.enter,if self.enter.w < 135.0 { "进入世界" } else { "进入世界  Enter" },true,17,pending);
        }
        ui.center(message,top+278.0,17,GOLD);
        ui.button_sized(self.back,"返回选服",false,17);
    }
}
