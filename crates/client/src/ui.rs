use macroquad::prelude::*;
use macroquad::miniquad::window;
use crate::input::FrameInput;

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
        let hover = rect.contains(mouse_position().into());
        let color = if active { Color::from_rgba(30, 108, 144, 255) }
            else if hover { Color::from_rgba(46, 70, 95, 255) }
            else { Color::from_rgba(38, 49, 65, 255) };
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, color);
        if hover { draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 2.0, SKYBLUE); }
        self.label(text, rect.x + (rect.w - self.width(text, 21)) * 0.5, rect.y + rect.h * 0.5 + 7.0, 21, WHITE);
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
