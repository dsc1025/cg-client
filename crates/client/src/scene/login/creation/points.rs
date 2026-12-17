use macroquad::prelude::*;
use crate::{input::FrameInput, ui::{clicked, Edit, PanelLayout, Ui}};

const LABELS: [&str;9] = ["体力","力量","强度","速度","魔法","地","水","火","风"];

#[derive(Default)]
pub(super) struct Form {
    pub name: Edit,
    pub values: [i32;9],
    pub message: String,
}

fn layout() -> PanelLayout { PanelLayout::centered(520.0,456.0) }

fn row(p: &PanelLayout, i: usize) -> (Rect,Rect) {
    let x = if i < 5 { 90.0 } else { 360.0 };
    let y = 168.0 + (i%5) as f32*40.0;
    (p.rect(x,y,36.0,32.0),p.rect(x+106.0,y,36.0,32.0))
}

impl Form {
    pub fn back() -> Rect { layout().rect(268.0,410.0,200.0,42.0) }

    fn remaining(&self) -> (i32,i32) {
        (30-self.values[..5].iter().sum::<i32>(),10-self.values[5..].iter().sum::<i32>())
    }

    fn blocked(&self, i: usize) -> Option<&'static str> {
        let (ability,element) = self.remaining();
        match i {
            0..=4 if self.values[i] >= 15 => Some("每项能力最多分配 15 点"),
            0..=4 if ability == 0 => Some("能力点已分配完"),
            0..=4 => None,
            5 | 7 if self.values[12-i] > 0 => Some("地和火不能同时加点"),
            6 | 8 if self.values[14-i] > 0 => Some("水和风不能同时加点"),
            _ if element == 0 => Some("属性点已分配完"),
            _ => None,
        }
    }

    pub fn update(&mut self, input: &FrameInput) -> bool {
        let p = layout();
        self.name.update(input,32);
        if !input.text.is_empty() || input.keys_pressed.contains(&KeyCode::Backspace)
            || input.keys_pressed.contains(&KeyCode::Delete) { self.message.clear(); }
        for i in 0..9 {
            let (minus,plus) = row(&p,i);
            if clicked(input,minus) {
                self.values[i] = (self.values[i]-1).max(0);
                self.message.clear();
            } else if clicked(input,plus) {
                if let Some(reason) = self.blocked(i) {
                    self.message = reason.into();
                } else {
                    self.values[i] += 1;
                    self.message.clear();
                }
            }
        }
        if !clicked(input,p.rect(52.0,410.0,200.0,42.0)) { return false; }
        let name = &self.name.value;
        let (ability,element) = self.remaining();
        self.message = if name.is_empty() { "请输入角色名称" }
            else if name.len() > 31 { "角色名称最多 31 个 UTF-8 字节" }
            else if name.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c,'\\'|'|')) {
                "角色名称不能包含空白、控制字符、反斜杠或竖线"
            } else if ability != 0 { "请分配全部 30 点能力点" }
            else if element != 0 { "请分配全部 10 点属性点" }
            else { return true; }.into();
        false
    }

    pub fn draw(&self, ui: &Ui, face: Option<&Texture2D>, pending: Option<&str>) {
        let p = layout();
        let label = |s:&str,x,y,size,color| {
            let r = p.rect(x,y,0.0,0.0);
            ui.label(s,r.x,r.y,p.font_size(size),color);
        };
        let button = |r,s,active| ui.button_sized(r,s,active,p.font_size(18));
        ui.center("创建角色",p.rect(0.0,30.0,0.0,0.0).y,p.font_size(28),WHITE);
        if let Some(t) = face {
            let r = p.rect(52.0,46.0,64.0,72.0);
            draw_texture_ex(t,r.x,r.y,WHITE,DrawTextureParams {
                dest_size:Some(vec2(r.w,r.h)), ..Default::default()
            });
        }
        label("名字",134.0,88.0,18,LIGHTGRAY);
        self.name.draw(ui,p.rect(186.0,60.0,282.0,42.0),pending.is_none(),false);
        let (ability,element) = self.remaining();
        label(&format!("能力点  剩余 {ability} / 30"),20.0,152.0,19,SKYBLUE);
        label(&format!("属性点  剩余 {element} / 10"),290.0,152.0,19,SKYBLUE);
        for (i,name) in LABELS.iter().enumerate() {
            let (minus,plus) = row(&p,i);
            let y = minus.y+22.0*p.scale;
            ui.label(name,minus.x-70.0*p.scale,y,p.font_size(18),WHITE);
            let value = self.values[i].to_string();
            ui.measured_label(&value,minus.x+71.0*p.scale-ui.width(&value,p.font_size(18))*0.5,y,p.font_size(18),GOLD);
            button(minus,"-",self.values[i]>0);
            button(plus,"+",self.blocked(i).is_none());
        }
        ui.center(pending.unwrap_or(&self.message),p.rect(0.0,390.0,0.0,0.0).y,p.font_size(17),GOLD);
        if pending.is_none() {
            button(p.rect(52.0,410.0,200.0,42.0),"创建角色",true);
            button(Self::back(),"返回形象",false);
        }
    }
}
