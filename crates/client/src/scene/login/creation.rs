#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
use macroquad::prelude::*;
use cg_core::resources::Resources;
use crate::{input::FrameInput, network::number, render::texture, ui::{clicked, Ui}};
use macroquad::miniquad::window;
mod points;

const PAGE: usize = 14;
// Third page: zero-based slot, character image, portrait serial.
const EXTRA: [(usize,u32,u32);8] = [
    (0,105502,205000), (1,105527,205100), (2,104402,205200), (3,104432,205300),
    (4,104462,205400), (5,104492,205500), (6,120102,270000), (10,120126,270100),
];
const BASE: [u32;PAGE] = [
    100002,100027,100052,100077,100102,100127,100152,
    100252,100277,100302,100327,100352,100377,100402,
];
const FACES: [u32;PAGE] = [
    30000,34000,38000,46000,42000,50000,54000,
    70000,74000,78000,82000,86000,90000,94000,
];
const EARLY_SECOND_PAGE: [u32;PAGE] = [
    200000,200200,200800,201000,201200,201400,201600,
    200400,200600,201800,202000,202200,202400,202600,
];

#[derive(Default,Clone,Copy)]
struct Choice {
    model: usize,
    alternate: bool,
    color: usize,
}

impl Choice {
    fn image(self) -> u32 {
        let base = match self.model / PAGE {
            0 => BASE[self.model] + if self.alternate { 5000 } else { 0 },
            1 => BASE[self.model-PAGE]+6000,
            _ => EXTRA[self.model-2*PAGE].1,
        };
        base+6*self.color as u32
    }

    fn serial(self, trial: u8) -> u32 {
        let i = self.model % PAGE;
        let color = self.color as u32;
        match self.model / PAGE {
            0 if !self.alternate => FACES[i]+1000*color,
            0 => 202800+100*i as u32+25*color,
            1 if trial < 7 => EARLY_SECOND_PAGE[i]+25*color,
            1 => 241400+100*i as u32+25*color,
            _ => EXTRA[i].2+25*color,
        }
    }

    fn portrait(self, resources: &mut Resources, trial: u8) -> Option<Texture2D> {
        let serial = self.serial(trial);
        let (pack,row) = resources.picture_by_serial(serial).ok()??.key;
        let (graphic,_,palette) = resources.graphic(pack,row).ok()?;
        texture::upload(graphic,palette).ok()
    }
}

#[derive(Default)]
pub(super) struct Creation {
    trial: u8,
    preview_trial: u8,
    points: points::Form,
    pub naming: bool,
    pub registration: Option<i32>,
    place: Option<usize>,
    choice: Choice,
    faces: [Option<Texture2D>;PAGE],
    colors: [Option<Texture2D>;4],
}

struct Layout {
    faces: [Rect;PAGE],
    colors: [Rect;4],
    styles: [Rect;2],
    prev: Rect,
    next: Rect,
    confirm: Rect,
    back: Rect,
}

impl Layout {
    fn new() -> Self {
        let x = (screen_width()*0.5).round();
        let y = ((screen_height()-464.0)*0.5).round().max(0.0);
        let w = ((screen_width()-20.0)/7.0).min(76.0).floor();
        let button = (3.5*w-8.0).min(200.0);
        let face = |col:f32,top:f32| Rect::new(x+col*w+2.0,y+top,w-4.0,80.0);
        Self {
            faces: std::array::from_fn(|i| face((i%7) as f32-3.5,88.0+(i/7) as f32*84.0)),
            colors: std::array::from_fn(|i| face(i as f32-2.0,310.0)),
            styles: std::array::from_fn(|i| Rect::new(x-90.0+i as f32*94.0,y+264.0,86.0,32.0)),
            prev: Rect::new(x-140.0,y+44.0,48.0,32.0),
            next: Rect::new(x+92.0,y+44.0,48.0,32.0),
            confirm: Rect::new(x-button-8.0,y+410.0,button,42.0),
            back: Rect::new(x+8.0,y+410.0,button,42.0),
        }
    }
}

impl Creation {
    pub fn set_trial(&mut self, trial: i32) {
        self.trial = match trial { 0..=8 => trial as u8, _ => 0 };
    }

    fn count(&self) -> usize {
        match self.trial {
            8 => 2*PAGE+EXTRA.len(),
            5..=7 => 2*PAGE,
            _ => PAGE,
        }
    }

    fn model_at(&self, page: usize, slot: usize) -> Option<usize> {
        let index = if page == 2 {
            EXTRA.iter().position(|entry| entry.0 == slot)?
        } else { slot };
        let model = page*PAGE+index;
        (model < self.count()).then_some(model)
    }

    pub fn active(&self) -> bool { self.place.is_some() }

    pub fn open(&mut self, place: usize, resources: &mut Resources) {
        self.place = Some(place);
        self.preview_trial = self.trial;
        let initial = Choice { model: if self.trial >= 5 { PAGE } else { 0 }, ..Default::default() };
        self.choice = initial;
        self.points = Default::default();
        self.load(resources,true);
    }

    fn load(&mut self, resources: &mut Resources, page_changed: bool) {
        let page = self.choice.model/PAGE;
        let trial = self.trial;
        if page_changed {
            self.faces = std::array::from_fn(|i| {
                let model = self.model_at(page,i)?;
                Choice { model, ..Default::default() }.portrait(resources,trial)
            });
        }
        self.colors = std::array::from_fn(|color| Choice { color, ..self.choice }.portrait(resources,trial));
    }

    pub fn finish(&mut self) {
        *self = Self { trial:self.trial, ..Default::default() };
        window::set_ime_enabled(false);
    }

    pub fn failed(&mut self, message: &str) {
        self.points.message = message.into();
        window::set_ime_enabled(true);
    }

    pub fn request(&self, roles: &[super::Role]) -> Option<String> {
        let place = self.place?;
        if self.preview_trial != self.trial || roles.len() >= 2 || roles.iter().any(|r| r.place == place) ||
            self.choice.model >= self.count() || (self.choice.alternate && self.trial < 5) {
            return None;
        }
        let fields = [self.choice.image() as i32,self.choice.serial(self.trial) as i32]
            .into_iter().chain(self.points.values).map(number).collect::<Vec<_>>().join(" ");
        Some(format!("aSEl {place} {} {fields}",self.points.name.value))
    }

    pub fn update(&mut self, input: &FrameInput, resources: &mut Resources) -> bool {
        let layout = Layout::new();
        let key = |k| input.keys_pressed.contains(&k);
        if self.naming {
            if key(KeyCode::Escape) || clicked(input,points::Form::back()) {
                self.naming = false;
                self.points.message.clear();
                window::set_ime_enabled(false);
                return false;
            }
            return self.points.update(input);
        }
        if key(KeyCode::Escape) || clicked(input,layout.back) {
            self.finish();
            return false;
        }
        let page = self.choice.model/PAGE;
        let count = self.count();
        let pages = count.div_ceil(PAGE);
        let old = self.choice;
        if page > 0 && (clicked(input,layout.prev) || input.wheel.1 > 0.0) {
            self.choice.model = (page-1)*PAGE;
        } else if page+1 < pages && (clicked(input,layout.next) || input.wheel.1 < 0.0) {
            self.choice.model = (page+1)*PAGE;
        } else if key(KeyCode::Left) {
            self.choice.model = (old.model+count-1)%count;
        } else if key(KeyCode::Right) {
            self.choice.model = (old.model+1)%count;
        } else if let Some(i) = layout.faces.iter().position(|r| clicked(input,*r)) {
            if let Some(model) = self.model_at(page,i) { self.choice.model = model; }
        } else if page == 0 && self.trial >= 5 {
            if let Some(i) = layout.styles.iter().position(|r| clicked(input,*r)) {
                self.choice.alternate = i == 1;
            }
        }
        if self.choice.model >= PAGE { self.choice.alternate = false; }
        if old.model != self.choice.model || old.alternate != self.choice.alternate {
            self.load(resources,page != self.choice.model/PAGE);
        }
        if let Some(i) = layout.colors.iter().position(|r| clicked(input,*r)) {
            self.choice.color = i;
        } else if key(KeyCode::Up) {
            self.choice.color = (old.color+3)%4;
        } else if key(KeyCode::Down) {
            self.choice.color = (old.color+1)%4;
        }
        if self.choice.model < count && (!self.choice.alternate || self.trial >= 5)
            && self.colors[self.choice.color].is_some() && (key(KeyCode::Enter) || clicked(input,layout.confirm)) {
            self.naming = true;
            window::set_ime_enabled(true);
        }
        false
    }

    pub fn draw(&self, ui: &Ui, pending: Option<&str>) {
        if self.naming {
            self.points.draw(ui,self.colors[self.choice.color].as_ref(),pending);
            return;
        }
        let layout = Layout::new();
        let y = layout.prev.y;
        let page = self.choice.model/PAGE;
        ui.center("创建角色",y-14.0,28,WHITE);
        let count = self.count();
        let pages = count.div_ceil(PAGE);
        if page > 0 { ui.button(layout.prev,"<",false); }
        if page+1 < pages { ui.button(layout.next,">",false); }
        ui.center(&format!("形象  {} / {}",page+1,pages),y+23.0,19,WHITE);
        let portrait = |r:Rect, face:&Option<Texture2D>, active:bool| {
            draw_rectangle(r.x,r.y,r.w,r.h,Color::from_rgba(30,55,74,145));
            if let Some(t) = face {
                let scale = ((r.w-6.0)/t.width()).min((r.h-6.0)/t.height()).min(1.0);
                let size = vec2(t.width(),t.height())*scale;
                draw_texture_ex(t,(r.x+(r.w-size.x)*0.5).round(),(r.y+(r.h-size.y)*0.5).round(),
                    WHITE,DrawTextureParams { dest_size:Some(size), ..Default::default() });
            } else {
                ui.label("缺图",r.x+r.w*0.5-14.0,r.y+45.0,14,GRAY);
            }
            if active || r.contains(mouse_position().into()) {
                draw_rectangle_lines(r.x,r.y,r.w,r.h,4.0,if active { GOLD } else { SKYBLUE });
            }
        };
        for (i,r) in layout.faces.iter().enumerate() {
            if let Some(model) = self.model_at(page,i) {
                portrait(*r,&self.faces[i],model == self.choice.model);
            }
        }
        if page == 0 && self.trial >= 5 {
            ui.button_sized(layout.styles[0],"造型一",!self.choice.alternate,16);
            ui.button_sized(layout.styles[1],"造型二",self.choice.alternate,16);
        } else {
            ui.center("选择配色",y+242.0,17,SKYBLUE);
        }
        for (i,r) in layout.colors.iter().enumerate() {
            portrait(*r,&self.colors[i],i == self.choice.color);
        }
        if self.colors[self.choice.color].is_some() {
            ui.button_sized(layout.confirm,"确定形象  Enter",true,17);
        }
        ui.button_sized(layout.back,"返回选角",false,17);
    }
}
