#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
pub(crate) mod font;
mod item_text;
pub(crate) use item_text::ItemLine;
use font::Font;
use macroquad::prelude::*;
use macroquad::miniquad::window;
use crate::input::FrameInput;
use std::cell::RefCell;
use std::rc::Rc;

fn text_origin(x: f32, y: f32) -> Vec2 {
    let scale = window::dpi_scale();
    (vec2(x, y) * scale).round() / scale
}

pub fn aligned_text(text: &str, x: f32, y: f32, size: f32, color: Color) {
    let p = text_origin(x, y);
    paint(Font::main().as_ref(), text, p, size as u16, color);
}

pub(crate) fn text_width(text: &str, size: u16) -> f32 {
    measure(Font::main().as_ref(), text, size)
}

fn measure(font: Option<&Font>, text: &str, size: u16) -> f32 {
    font.map_or_else(|| measure_text(text, None, size, 1.0).width, |f| f.width(text, size))
}

fn paint(font: Option<&Font>, text: &str, p: Vec2, size: u16, color: Color) {
    if let Some(font) = font {
        font.draw(text, p.x, p.y, size, color);
    } else {
        draw_text(text, p.x, p.y, size as f32, color);
    }
}

pub fn scroll_to(input: &FrameInput, track: Rect, last: usize) -> Option<usize> {
    if !clicked(input,track) || last == 0 { return None; }
    let offset = ((input.position.1-track.y)/track.h).clamp(0.0,1.0);
    Some((offset*last as f32).round() as usize)
}

pub fn list_selection(input: &FrameInput, count: usize, row: impl Fn(usize) -> Rect) -> Option<usize> {
    (0..count).find(|&i| clicked(input,row(i)))
}

pub fn page_step(input: &FrameInput, buttons: isize) -> isize {
    if buttons != 0 { buttons }
    else if input.wheel.1 > 0.0 || input.keys_pressed.contains(&KeyCode::PageUp) { -1 }
    else if input.wheel.1 < 0.0 || input.keys_pressed.contains(&KeyCode::PageDown) { 1 }
    else { 0 }
}

pub const PADDING: f32 = 20.0;
const BAR_HEIGHT: f32 = 44.0;
pub const CONTENT_TOP: f32 = BAR_HEIGHT + PADDING;

#[derive(Default)]
pub struct WindowFrame {
    pub(super) position: Option<Vec2>,
    pub(super) grab: Option<Vec2>,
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
        let header = rgba(ui.skin.header);
        let body = rgba(ui.skin.body);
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
        draw_rectangle(p.x,p.y+bar,p.w,1.0,rgba(ui.skin.border));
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
        let x = (close.x+close.w*0.5).round();
        let y = (close.y+close.h*0.5).round();
        if ui.interactive && close.contains(mouse_position().into()) {
            draw_circle(x,y,15.0*s,Color::from_rgba(190,67,70,235));
        }
        let radius = (7.0*s).round().max(2.0) as i32;
        let stroke = s.round().max(1.0);
        for row in 0..radius {
            let offset = row as f32;
            let inner = (offset-stroke).max(0.0);
            let outer = (offset+1.0+stroke).min(radius as f32);
            for top in [y-1.0-offset,y+offset] {
                draw_rectangle(x-outer,top,outer-inner,1.0,WHITE);
                draw_rectangle(x+inner,top,outer-inner,1.0,WHITE);
            }
        }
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

#[derive(Clone,Copy,serde::Serialize,serde::Deserialize)]
pub struct Skin {
    header: [u8;4],
    body: [u8;4],
    border: [u8;4],
    button: [u8;4],
    hover: [u8;4],
    active: [u8;4],
}

impl Default for Skin {
    fn default() -> Self {
        Self { header:[29,53,74,235], body:[12,24,38,204], border:[107,193,220,135],
            button:[38,49,65,255], hover:[46,70,95,255], active:[30,108,144,255] }
    }
}

impl Skin {
    pub fn warm() -> Self {
        Self { header:[83,55,42,235], body:[40,28,22,212], border:[217,172,96,210],
            button:[81,63,50,255], hover:[117,85,58,255], active:[143,90,45,255] }
    }
}

fn rgba([r,g,b,a]: [u8;4]) -> Color { Color::from_rgba(r,g,b,a) }

#[derive(Default)]
struct WindowText {
    active: bool,
    text: String,
    scratch: String,
    runs: Vec<(std::ops::Range<usize>, Vec2, u16, Color)>,
}

pub(crate) struct TextLayer<'a>(&'a Ui);

impl Drop for TextLayer<'_> {
    fn drop(&mut self) {
        self.0.flush_text();
        self.0.window.borrow_mut().active = false;
    }
}

#[derive(Clone)]
pub struct Ui {
    window: Rc<RefCell<WindowText>>,
    font: Option<Font>,
    pub(super) skin: Skin,
    pub(super) interactive: bool,
    title_font: Option<Font>,
}

impl Ui {
    pub(crate) fn font_stats(&self) -> [Option<font::FontAtlasStats>; 2] {
        [self.font.as_ref().map(Font::stats), self.title_font.as_ref().map(Font::stats)]
    }

    pub fn new(path: Option<&std::path::Path>) -> Self {
        let font = path.into_iter().chain([
            std::path::Path::new("C:/Windows/Fonts/msyh.ttc"),
            std::path::Path::new("C:/Windows/Fonts/simhei.ttf"),
            std::path::Path::new("/System/Library/Fonts/PingFang.ttc"),
            std::path::Path::new("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
        ]).find_map(|p| Font::load(std::fs::read(p).ok()?));
        if let Some(font) = &font {
            font.set_main();
        } else {
            log::warn!("No Chinese font found, configure font_file");
        }
        let title_font = std::fs::read("C:/Windows/Fonts/georgiab.ttf").ok().and_then(Font::load);
        measure(title_font.as_ref().or(font.as_ref()), "CROSSGATE", 52);
        for (size, text) in [
            (18, "状态装备技能物品宠物名片图鉴系统"),
            (18, "记住密码服务器 0123456789 /"),
            (21, "返回标题选服服务器账号密码创建重新登录 Enter 0123456789"),
            (24, "Enter  -  选择服务器"),
            (36, "选择服务器账号登录"),
        ] {
            measure(font.as_ref(), text, size);
        }
        Self { font, title_font, skin: Skin::default(), interactive: true, window: Default::default() }
    }

    pub fn title(&self, text: &str, y: f32, size: u16, color: Color) {
        let font = self.title_font.as_ref().or(self.font.as_ref());
        let width = measure(font, text, size);
        let p = text_origin((screen_width() - width) * 0.5, y);
        paint(font, text, p, size, color);
    }

    pub fn width(&self, text: &str, size: u16) -> f32 {
        measure(self.font.as_ref(), text, size)
    }

    pub(crate) fn text_layer(&self) -> TextLayer<'_> {
        self.window.borrow_mut().active = true;
        TextLayer(self)
    }

    pub(crate) fn flush_text(&self) {
        let mut layer = self.window.borrow_mut();
        for (range, p, size, color) in &layer.runs {
            paint(self.font.as_ref(), &layer.text[range.clone()], *p, *size, *color);
        }
        layer.runs.clear();
        layer.text.clear();
    }

    pub(crate) fn formatted(&self, args: std::fmt::Arguments<'_>, draw: impl FnOnce(&str)) {
        use std::fmt::Write;
        let mut text = std::mem::take(&mut self.window.borrow_mut().scratch);
        text.clear();
        let _ = text.write_fmt(args);
        draw(&text);
        self.window.borrow_mut().scratch = text;
    }

    pub(crate) fn label_fmt(&self, args: std::fmt::Arguments<'_>, x: f32, y: f32, size: u16, color: Color) {
        self.formatted(args, |text| self.label(text, x, y, size, color));
    }

    pub(crate) fn item_name(&self, text: &str, row: Rect, size: u16, centered: bool, hover: f64) {
        let width = self.width(text,size);
        let y = row.y+row.h*0.5+size as f32/3.0;
        let left = |w: f32| if centered { row.x+(row.w-w)*0.5 } else { row.x };
        if width <= row.w && text.chars().count() <= 8 {
            self.label(text,left(width),y,size,WHITE);
        } else if hover >= 0.5 {
            let speed = 2.0*size as f32;
            let distance = (width-row.w).max(0.0);
            let offset = ((hover-0.5) as f32 % (distance/speed+1.0)*speed).min(distance);
            self.scrolling_label(text,row,size,offset);
        } else {
            let mut prefix = text.char_indices().nth(7).map_or(text,|(end,_)| &text[..end]);
            let dots = self.width("…",size);
            while !prefix.is_empty() && self.width(prefix,size)+dots > row.w {
                prefix = &prefix[..prefix.char_indices().next_back().unwrap().0];
            }
            self.label_fmt(format_args!("{prefix}…"),left(self.width(prefix,size)+dots),y,size,WHITE);
        }
    }

    fn scrolling_label(&self, text: &str, row: Rect, size: u16, offset: f32) {
        let p = text_origin(row.x-offset,row.y+row.h*0.5+size as f32/3.0);
        if let Some(font) = &self.font {
            self.flush_text();
            font.draw_clipped(text,p.x,p.y,size,WHITE,Some((row.x,row.x+row.w)));
        } else {
            for (i,c) in text.char_indices() {
                let x = p.x+self.width(&text[..i],size);
                let glyph = &text[i..i+c.len_utf8()];
                if x >= row.x && x+self.width(glyph,size) <= row.x+row.w {
                    self.label(glyph,x,p.y,size,WHITE);
                }
            }
        }
    }

    pub fn label(&self, text: &str, x: f32, y: f32, size: u16, color: Color) {
        if text.is_empty() { return; }
        if self.window.borrow().active {
            if let Some(font) = &self.font { font.prepare(text, size); }
        }
        self.measured_label(text, x, y, size, color);
    }

    pub(crate) fn measured_label(&self, text: &str, x: f32, y: f32, size: u16, mut color: Color) {
        if text.is_empty() { return; }
        let p = text_origin(x, y);
        let mut layer = self.window.borrow_mut();
        if layer.active {
            if color == LIGHTGRAY { color = Color::from_rgba(236,239,242,255); }
            color.a = 1.0;
            let start = layer.text.len();
            layer.text.push_str(text);
            layer.runs.push((start..start+text.len(), p, size, color));
            return;
        }
        paint(self.font.as_ref(), text, p, size, color);
    }

    pub fn name_label(&self, text: &str, center: f32, y: f32, color: Color, highlight: bool) {
        if text.is_empty() { return; }
        let width = self.width(text,16);
        let x = center-width*0.5;
        if highlight {
            self.flush_text();
            draw_rectangle(x-5.0,y-16.0,width+10.0,21.0,Color::from_rgba(8,16,24,210));
        }
        self.measured_label(text, x, y, 16, color);
    }

    pub fn spans(&self, x: f32, y: f32, size: u16, parts: &[(&str,Color)]) {
        let mut left = x;
        for &(text,color) in parts {
            self.label(text,left,y,size,color);
            left += self.width(text,size);
        }
    }

    pub fn scrollbar(&self, track: Rect, first: usize, visible: usize, total: usize) {
        if total <= visible { return; }
        let h = (track.h*visible as f32/total as f32).max(8.0).min(track.h);
        let y = track.y+(track.h-h)*first.min(total-visible) as f32/(total-visible) as f32;
        draw_rectangle(track.x,track.y,track.w,track.h,Color::from_rgba(8,15,24,196));
        draw_rectangle(track.x,y,track.w,h,SKYBLUE);
    }

    pub fn progress(&self, p: Rect, fraction: f32, tint: Color) {
        self.progress_with_alpha(p,fraction,tint,255);
    }

    pub fn progress_with_alpha(&self, p: Rect, fraction: f32, tint: Color, background_alpha: u8) {
        draw_rectangle(p.x,p.y,p.w,p.h,Color::from_rgba(8,15,24,background_alpha));
        draw_rectangle(p.x,p.y,p.w*fraction.clamp(0.0,1.0),p.h,tint);
    }

    pub fn checkbox(&self, r: Rect, text: &str, checked: bool) {
        self.button_sized(r,text,checked,18);
        draw_rectangle_lines(r.x+10.0,r.y+9.0,16.0,16.0,2.0,WHITE);
        if checked { draw_rectangle(r.x+14.0,r.y+13.0,8.0,8.0,GOLD); }
    }

    pub fn wrapped_lines<'a>(&self, text: &'a str, width: f32, size: u16) -> impl Iterator<Item=&'a str> {
        let mut rest = Some(text);
        std::iter::from_fn(move || {
            let line = rest.take()?;
            let mut used = 0.0;
            for (i,ch) in line.char_indices() {
                if ch == '\n' {
                    rest = Some(&line[i+1..]);
                    return Some(&line[..i]);
                }
                used += self.width(&line[i..i+ch.len_utf8()],size);
                if i != 0 && used > width {
                    rest = Some(&line[i..]);
                    return Some(&line[..i]);
                }
            }
            Some(line)
        })
    }

    pub fn wrap<'a>(&self, text: &'a str, width: f32, size: u16) -> Vec<&'a str> {
        self.wrapped_lines(text,width,size).collect()
    }

    pub fn tooltip(&self, title: &str, body: &str) {
        self.tooltip_parts(title,&[body]);
    }

    pub fn tooltip_parts(&self, title: &str, parts: &[&str]) {
        self.tooltip_content(title,parts,None);
    }

    pub(crate) fn item_tooltip(&self, title: &str, summary: &str, detail: &str) {
        self.tooltip_content(title,&[summary],Some(detail));
    }

    fn tooltip_content(&self, title: &str, parts: &[&str], detail: Option<&str>) {
        if !self.interactive { return; }
        let w = screen_width().min(300.0);
        let mut rows = self.wrap(title,w-24.0,18);
        let heading = rows.len();
        for part in parts { rows.extend(self.wrapped_lines(part,w-24.0,18)); }
        let extra = detail.map(|s| self.item_lines(s,w-24.0,18)).unwrap_or_default();
        let limit = ((screen_height()-18.0)/23.0) as usize;
        rows.truncate(limit);
        let h = (rows.len()+extra.len()).min(limit) as f32*23.0+18.0;
        let (mx,my) = mouse_position();
        let x = (mx+16.0).min(screen_width()-w).max(0.0);
        let y = if my+h+18.0 <= screen_height() { my+18.0 } else { (my-h-8.0).max(0.0) };
        draw_rectangle(x,y,w,h,Color::from_rgba(10,18,29,248));
        draw_rectangle_lines(x,y,w,h,2.0,GOLD);
        for (i,line) in rows.iter().enumerate() {
            self.label(line,x+12.0,y+25.0+i as f32*23.0,18,if i<heading { GOLD } else { WHITE });
        }
        for (i,line) in extra.iter().take(limit-rows.len()).enumerate() {
            line.draw(self,x+12.0,y+25.0+(rows.len()+i) as f32*23.0,18);
        }
    }

    pub fn center(&self, text: &str, y: f32, size: u16, color: Color) {
        self.measured_label(text, (screen_width() - self.width(text, size)) * 0.5, y, size, color);
    }

    pub fn button(&self, rect: Rect, text: &str, active: bool) {
        self.button_sized(rect, text, active, 21);
    }

    pub fn button_sized(&self, rect: Rect, text: &str, active: bool, size: u16) {
        let hover = self.interactive && rect.contains(mouse_position().into());
        let color = rgba(if active { self.skin.active } else if hover { self.skin.hover } else { self.skin.button });
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, color);
        if hover { draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 2.0, SKYBLUE); }
        self.measured_label(text, rect.x + (rect.w - self.width(text, size)) * 0.5,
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
    pub fn filled(value: String) -> Self {
        Self { cursor: value.len(), value }
    }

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
        self.draw_field(ui, rect, focused, secret, None);
    }

    fn draw_field(&self, ui: &Ui, rect: Rect, focused: bool, secret: bool, chat: Option<&ChatEdit>) {
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, Color::from_rgba(12, 19, 29, 255));
        draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 2.0, if focused { SKYBLUE } else { GRAY });
        let (text, cursor) = if secret {
            ("*".repeat(self.value.chars().count()), self.value[..self.cursor].chars().count())
        } else { (self.value.clone(), self.cursor) };
        let mut start = chat.and_then(|c| c.stops.borrow().first().map(|s| s.0)).unwrap_or(0).min(cursor);
        while start < cursor && ui.width(&text[start..cursor], 22) > rect.w - 24.0 {
            start += text[start..].chars().next().unwrap().len_utf8();
        }
        let mut end = text.len();
        while end > cursor && ui.width(&text[start..end], 22) > rect.w - 24.0 {
            end -= text[..end].chars().next_back().unwrap().len_utf8();
        }
        if let Some(chat) = chat {
            let mut stops = chat.stops.borrow_mut();
            stops.clear();
            let mut x = rect.x + 10.0;
            for (i, c) in text[start..end].char_indices() {
                stops.push((start+i, x));
                x += ui.width(c.encode_utf8(&mut [0; 4]), 22);
            }
            stops.push((end, x));
            let left = chat.anchor.min(cursor).max(start);
            let right = chat.anchor.max(cursor).min(end);
            if left < right {
                let x = rect.x + 10.0 + ui.width(&text[start..left], 22);
                draw_rectangle(x, rect.y+7.0, ui.width(&text[left..right], 22), 28.0, Color::from_rgba(37,109,162,230));
            }
        }
        ui.label(&text[start..end], rect.x + 10.0, rect.y + 28.0, 22, WHITE);
        if focused {
            let x = rect.x + 11.0 + ui.width(&text[start..cursor], 22);
            if get_time().fract() < 0.6 { draw_rectangle(x, rect.y + 10.0, 2.0, 22.0, SKYBLUE); }
            if !secret { window::set_ime_position(x as i32, (rect.y + rect.h) as i32); }
        }
    }
}

#[derive(Default)]
pub struct ChatEdit {
    field: Edit,
    anchor: usize,
    dragging: bool,
    stops: std::cell::RefCell<Vec<(usize, f32)>>,
}

impl ChatEdit {
    pub fn text(&self) -> &str { &self.field.value }

    pub fn blur(&mut self) {
        self.dragging = false;
        self.anchor = self.field.cursor;
    }

    pub fn draw(&self, ui: &Ui, rect: Rect) {
        self.field.draw_field(ui, rect, true, false, Some(self));
    }

    fn mouse_cursor(&self, x: f32) -> usize {
        let stops = self.stops.borrow();
        let Some(&(first,left)) = stops.first() else { return self.field.cursor };
        if x < left && self.dragging {
            return self.text()[..first].char_indices().next_back().map_or(0, |(i,_)| i);
        }
        for pair in stops.windows(2) {
            if x < (pair[0].1 + pair[1].1) * 0.5 { return pair[0].0; }
        }
        let &(last,right) = stops.last().unwrap();
        if x > right && self.dragging {
            return last + self.text()[last..].chars().next().map_or(0, char::len_utf8);
        }
        last
    }

    fn replace(&mut self, text: &str) {
        self.stops.get_mut().clear();
        let start = self.anchor.min(self.field.cursor);
        let end = self.anchor.max(self.field.cursor);
        let remaining = self.text()[..start].chars().count() + self.text()[end..].chars().count();
        let limit = text.char_indices().nth(254usize.saturating_sub(remaining)).map_or(text.len(), |(i,_)| i);
        self.field.value.replace_range(start..end, &text[..limit]);
        self.field.cursor = start + limit;
        self.anchor = self.field.cursor;
    }

    pub fn update(&mut self, input: &FrameInput, rect: Rect) -> bool {
        let key = |k| input.keys_pressed.contains(&k);
        let down = |k| input.keys_down.contains(&k);
        let shift = down(KeyCode::LeftShift) || down(KeyCode::RightShift);
        if clicked(input, rect) {
            self.field.cursor = self.mouse_cursor(input.position.0);
            if !shift { self.anchor = self.field.cursor; }
            self.dragging = true;
        } else if self.dragging && (input.left.down || input.left.released) {
            self.field.cursor = self.mouse_cursor(input.position.0);
        }
        if !input.left.down { self.dragging = false; }

        let cursor = self.field.cursor;
        let selection = self.anchor.min(cursor)..self.anchor.max(cursor);
        if down(KeyCode::LeftControl) || down(KeyCode::RightControl) {
            if key(KeyCode::A) {
                self.anchor = 0;
                self.field.cursor = self.text().len();
            } else if key(KeyCode::C) || key(KeyCode::X) {
                if !selection.is_empty() {
                    let selected = &self.text()[selection];
                    window::clipboard_set(selected);
                    if key(KeyCode::X) && window::clipboard_get().as_deref() == Some(selected) {
                        self.replace("");
                    }
                }
            } else if key(KeyCode::V) {
                if let Some(text) = window::clipboard_get() {
                    let line: String = text.chars().filter(|&c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
                        .take(254).collect();
                    if !line.is_empty() { self.replace(&line); }
                }
            } else { return false; }
            self.dragging = false;
            return true;
        }
        if key(KeyCode::Backspace) || key(KeyCode::Delete) {
            if selection.is_empty() {
                self.stops.get_mut().clear();
                self.field.update(input, 254);
                self.anchor = self.field.cursor;
            } else { self.replace(""); }
        } else if key(KeyCode::Left) || key(KeyCode::Right) || key(KeyCode::Home) || key(KeyCode::End) {
            if !shift && !selection.is_empty() && (key(KeyCode::Left) || key(KeyCode::Right)) {
                self.field.cursor = if key(KeyCode::Left) { selection.start } else { selection.end };
            } else {
                if !input.text.is_empty() { self.stops.get_mut().clear(); }
                self.field.update(input, 254);
            }
            if !shift { self.anchor = self.field.cursor; }
        } else if !input.text.is_empty() {
            self.replace(&input.text);
        }
        false
    }
}
