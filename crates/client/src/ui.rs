use macroquad::prelude::*;
use macroquad::miniquad::window;
use crate::input::FrameInput;

pub const PADDING: f32 = 20.0;
const BAR_HEIGHT: f32 = 44.0;
pub const CONTENT_TOP: f32 = BAR_HEIGHT + PADDING;

#[derive(Default)]
pub struct WindowFrame {
    position: Option<Vec2>,
    grab: Option<Vec2>,
}

impl WindowFrame {
    pub fn place(&self, mut p: Rect) -> Rect {
        if let Some(pos) = self.position {
            p.x = pos.x.round().clamp(0.0, (screen_width()-p.w).max(0.0));
            p.y = pos.y.round().clamp(0.0, (screen_height()-p.h).max(0.0));
        }
        p
    }

    pub fn close(p: Rect, s: f32) -> Rect {
        Rect::new(p.x+p.w-42.0*s,p.y+6.0*s,32.0*s,32.0*s)
    }

    pub fn drag(&mut self, input: &FrameInput, p: Rect, s: f32) -> bool {
        let mouse: Vec2 = input.position.into();
        let bar = Rect::new(p.x,p.y,p.w,BAR_HEIGHT*s);
        if input.left.pressed {
            self.grab = (bar.contains(mouse) && !Self::close(p,s).contains(mouse))
                .then_some(mouse-vec2(p.x,p.y));
        }
        let Some(offset) = self.grab else { return false };
        if input.left.down || input.left.released {
            self.position = Some(mouse-offset);
        }
        if !input.left.down { self.grab = None; }
        true
    }

    pub fn draw(&self, ui: &Ui, p: Rect, s: f32, title: &str, reserved: f32) {
        let header = Color::from_rgba(29,53,74,235);
        let body = Color::from_rgba(12,24,38,204);
        let bar = BAR_HEIGHT*s;
        let radius = (12.0*s).round().min(p.h*0.25);
        for i in 0..radius as i32 {
            let y = i as f32;
            let dy = radius-y-0.5;
            let inset = radius-(radius*radius-dy*dy).sqrt();
            draw_rectangle(p.x+inset,p.y+y,p.w-2.0*inset,1.0,header);
            draw_rectangle(p.x+inset,p.y+p.h-y-1.0,p.w-2.0*inset,1.0,body);
        }
        draw_rectangle(p.x,p.y+radius,p.w,bar-radius,header);
        draw_rectangle(p.x,p.y+bar,p.w,p.h-bar-radius,body);
        draw_rectangle(p.x,p.y+bar,p.w,1.0,Color::from_rgba(107,193,220,135));
        let close = Self::close(p,s);
        let size = (21.0*s).round().max(1.0) as u16;
        let limit = close.x-p.x-(PADDING+12.0)*s-reserved;
        let mut label = title.to_owned();
        if ui.width(title,size) > limit {
            let dots = ui.width("…",size);
            while !label.is_empty() && ui.width(&label,size)+dots > limit { label.pop(); }
            label.push('…');
        }
        ui.label(&label,p.x+PADDING*s,p.y+29.0*s,size,Color::from_rgba(240,231,201,255));
        let x = close.x+close.w*0.5;
        let y = close.y+close.h*0.5;
        if close.contains(mouse_position().into()) {
            draw_circle(x,y,15.0*s,Color::from_rgba(190,67,70,235));
        }
        let d = 6.0*s;
        draw_line(x-d,y-d,x+d,y+d,2.0*s,WHITE);
        draw_line(x-d,y+d,x+d,y-d,2.0*s,WHITE);
    }
}

pub struct PanelLayout {
    pub bounds: Rect,
    pub scale: f32,
}

impl PanelLayout {
    pub fn centered(width: f32, height: f32) -> Self {
        let available = (screen_width() - 16.0).max(1.0);
        let preferred = ((screen_width() / 1280.0 + screen_height() / 720.0) * 0.5)
            .sqrt().clamp(0.75, 1.5);
        let scale = preferred.min(available / width).min((screen_height() - 54.0).max(1.0) / height);
        let (w, h) = (width * scale, height * scale);
        let bounds = Rect::new(((screen_width() - w) * 0.5).round(),
            ((screen_height() - h) * 0.5).min(screen_height() - h - 46.0).max(0.0).round(), w, h);
        Self { bounds, scale }
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(self.bounds.x + x * self.scale, self.bounds.y + y * self.scale,
            w * self.scale, h * self.scale)
    }

    pub fn font_size(&self, size: u16) -> u16 {
        (size as f32 * self.scale).round().max(1.0) as u16
    }
}

pub struct Ui {
    font: Option<Font>,
    title_font: Option<Font>,
}

impl Ui {
    pub fn new(path: Option<&std::path::Path>) -> Self {
        let font = path.into_iter().chain([
            std::path::Path::new("C:/Windows/Fonts/msyh.ttc"),
            std::path::Path::new("C:/Windows/Fonts/simhei.ttf"),
            std::path::Path::new("/System/Library/Fonts/PingFang.ttc"),
            std::path::Path::new("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
        ]).find_map(|p| load_ttf_font_from_bytes(&std::fs::read(p).ok()?).ok());
        if let Some(font) = &font {
            macroquad::text::set_default_font(font.clone());
        } else {
            log::warn!("No Chinese font found, configure font_file");
        }
        let title_font = std::fs::read("C:/Windows/Fonts/georgiab.ttf").ok()
            .and_then(|bytes| load_ttf_font_from_bytes(&bytes).ok());
        Self { font, title_font }
    }

    pub fn title(&self, text: &str, y: f32, size: u16, color: Color) {
        let font = self.title_font.as_ref().or(self.font.as_ref());
        let width = measure_text(text, font, size, 1.0).width;
        draw_text_ex(text, (screen_width() - width) * 0.5, y, TextParams {
            font, font_size: size, color, ..Default::default()
        });
    }

    pub fn width(&self, text: &str, size: u16) -> f32 {
        measure_text(text, self.font.as_ref(), size, 1.0).width
    }

    pub fn label(&self, text: &str, x: f32, y: f32, size: u16, color: Color) {
        draw_text_ex(text, x, y, TextParams {
            font: self.font.as_ref(), font_size: size, color, ..Default::default()
        });
    }

    pub fn center(&self, text: &str, y: f32, size: u16, color: Color) {
        self.label(text, (screen_width() - self.width(text, size)) * 0.5, y, size, color);
    }

    pub fn button(&self, rect: Rect, text: &str, active: bool) {
        self.button_sized(rect, text, active, 21);
    }

    pub fn button_sized(&self, rect: Rect, text: &str, active: bool, size: u16) {
        let hover = rect.contains(mouse_position().into());
        let color = if active { Color::from_rgba(30, 108, 144, 255) }
            else if hover { Color::from_rgba(46, 70, 95, 255) }
            else { Color::from_rgba(38, 49, 65, 255) };
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, color);
        if hover { draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 2.0, SKYBLUE); }
        self.label(text, rect.x + (rect.w - self.width(text, size)) * 0.5,
            rect.y + rect.h * 0.5 + size as f32 / 3.0, size, WHITE);
    }
}

pub fn clicked(input: &FrameInput, rect: Rect) -> bool {
    input.left.pressed && rect.contains(input.position.into())
}

#[derive(Default)]
pub struct Edit {
    pub value: String,
    cursor: usize,
}

impl Edit {
    pub fn update(&mut self, input: &FrameInput, limit: usize) {
        let key = |k| input.keys_pressed.contains(&k);
        let prev = self.value[..self.cursor].char_indices().next_back().map_or(0, |(i, _)| i);
        let next = self.cursor + self.value[self.cursor..].chars().next().map_or(0, char::len_utf8);
        if key(KeyCode::Backspace) {
            self.value.drain(prev..self.cursor);
            self.cursor = prev;
        } else if key(KeyCode::Delete) {
            self.value.drain(self.cursor..next);
        } else if key(KeyCode::Left) { self.cursor = prev; }
        else if key(KeyCode::Right) { self.cursor = next; }
        else if key(KeyCode::Home) { self.cursor = 0; }
        else if key(KeyCode::End) { self.cursor = self.value.len(); }
        for c in input.text.chars() {
            if self.value.chars().count() >= limit { break; }
            self.value.insert(self.cursor, c);
            self.cursor += c.len_utf8();
        }
    }

    pub fn draw(&self, ui: &Ui, rect: Rect, focused: bool, secret: bool) {
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, Color::from_rgba(12, 19, 29, 255));
        draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 2.0, if focused { SKYBLUE } else { GRAY });
        let (text, cursor) = if secret {
            ("*".repeat(self.value.chars().count()), self.value[..self.cursor].chars().count())
        } else { (self.value.clone(), self.cursor) };
        let mut start = 0;
        while start < cursor && ui.width(&text[start..cursor], 22) > rect.w - 24.0 {
            start += text[start..].chars().next().unwrap().len_utf8();
        }
        let mut end = text.len();
        while end > cursor && ui.width(&text[start..end], 22) > rect.w - 24.0 {
            end -= text[..end].chars().next_back().unwrap().len_utf8();
        }
        ui.label(&text[start..end], rect.x + 10.0, rect.y + 28.0, 22, WHITE);
        if focused {
            let x = rect.x + 11.0 + ui.width(&text[start..cursor], 22);
            if get_time().fract() < 0.6 { draw_rectangle(x, rect.y + 10.0, 2.0, 22.0, SKYBLUE); }
            if !secret { window::set_ime_position(x as i32, (rect.y + rect.h) as i32); }
        }
    }
}
