use super::Ui;
use macroquad::prelude::*;

// cg.exe 0x450720 reads RGB triples from 0x542F00.
const COLORS: [[u8;3];10] = [
    [255,255,255], [0,255,255], [255,0,255], [0,0,255], [255,255,0],
    [0,255,0], [255,0,0], [160,160,164], [166,202,240], [192,220,192],
];

#[derive(Default)]
pub(crate) struct ItemLine {
    runs: Vec<(usize,String)>,
}

impl ItemLine {
    pub(crate) fn wrap(text: &str, styled: bool, width: f32, measure: impl Fn(&str) -> f32) -> Vec<Self> {
        let mut rows = Vec::new();
        let mut row = Self::default();
        let mut used = 0.0;
        let mut color = 0;
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if styled && c == '$' {
                match chars.peek().copied() {
                    Some(d @ '0'..='9') => {
                        color = (d as u8 - b'0') as usize;
                        chars.next();
                        continue;
                    }
                    Some('$') => { chars.next(); }
                    _ => {}
                }
            }
            let advance = if c == '\n' { 0.0 } else { measure(c.encode_utf8(&mut [0;4])) };
            if c == '\n' || (used > 0.0 && used + advance > width) {
                rows.push(std::mem::take(&mut row));
                used = 0.0;
                if c == '\n' { continue; }
            }
            if row.runs.last().is_none_or(|run| run.0 != color) {
                row.runs.push((color,String::new()));
            }
            row.runs.last_mut().unwrap().1.push(c);
            used += advance;
        }
        if !row.runs.is_empty() { rows.push(row); }
        rows
    }

    pub(crate) fn draw(&self, ui: &Ui, mut x: f32, y: f32, size: u16) {
        for &(index,ref text) in &self.runs {
            let [r,g,b] = COLORS[index];
            ui.label(text,x,y,size,Color::from_rgba(r,g,b,255));
            x += ui.width(text,size);
        }
    }
}

impl Ui {
    pub(crate) fn item_lines(&self, detail: &str, width: f32, size: u16) -> Vec<ItemLine> {
        ItemLine::wrap(detail.trim_matches('\n'),true,width,|s| self.width(s,size))
    }
}
