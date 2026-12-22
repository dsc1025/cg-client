use macroquad::prelude::{Image, Rect, Texture2D};

use crate::render::texture;

const SIDE: u32 = 1024;
const PAGE_BYTES: usize = (SIDE * SIDE * 4) as usize;
const MAX_PAGES: usize = 16;

struct Row {
    y: u32,
    height: u32,
    next: u32,
}

struct Page {
    texture: Texture2D,
    rows: Vec<Row>,
    live: usize,
    free: Vec<Rect>,
}

impl Page {
    fn place(&mut self, w: u32, h: u32) -> Option<Rect> {
        if let Some(i) = self.free.iter().position(|r| r.w == w as f32 && r.h == h as f32) {
            return Some(self.free.swap_remove(i));
        }
        let (width, height) = (w+2, h+2);
        let row = self.rows.iter_mut().filter(|r| r.height >= height && r.next+width <= SIDE)
            .min_by_key(|r| r.height);
        let (x,y) = if let Some(row) = row {
            row.next += width;
            (row.next-width, row.y)
        } else {
            let y = self.rows.last().map_or(0, |r| r.y+r.height);
            if y+height > SIDE { return None; }
            self.rows.push(Row { y, height, next: width });
            (0,y)
        };
        Some(Rect::new((x+1) as f32, (y+1) as f32, w as f32, h as f32))
    }
}

#[derive(Default)]
pub(super) struct MapAtlas {
    pages: Vec<Option<Page>>,
    pixels: Vec<u8>,
}

impl MapAtlas {
    fn place(&mut self, w: u32, h: u32) -> Option<(usize, Rect, usize)> {
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) { return None; }
        for (i, slot) in self.pages.iter_mut().enumerate() {
            if let Some(rect) = slot.as_mut().and_then(|page| page.place(w,h)) {
                return Some((i, rect, 0));
            }
        }
        let i = self.pages.iter().position(Option::is_none).unwrap_or(self.pages.len());
        if i == MAX_PAGES { return None; }
        let mut page = Page {
            texture: texture::upload_rgba((SIDE,SIDE), &vec![0; PAGE_BYTES]),
            rows: Vec::new(), live: 0, free: Vec::new(),
        };
        let rect = page.place(w,h)?;
        if i == self.pages.len() { self.pages.push(None); }
        self.pages[i] = Some(page);
        Some((i, rect, PAGE_BYTES))
    }

    pub(super) fn upload(&mut self, size: (u32,u32), rgba: &[u8]) -> (Texture2D, Option<(usize, Rect)>, usize) {
        let (w,h) = size;
        let Some((i, rect, bytes)) = self.place(w,h) else {
            return (texture::upload_rgba(size, rgba), None, rgba.len());
        };
        let page = self.pages[i].as_mut().unwrap();
        let stride = w as usize * 4;
        let mut image = Image {
            bytes: std::mem::take(&mut self.pixels), width: (w+2) as u16, height: (h+2) as u16,
        };
        image.bytes.clear();
        for y in 0..h+2 {
            let start = y.saturating_sub(1).min(h-1) as usize * stride;
            let row = &rgba[start..start+stride];
            image.bytes.extend_from_slice(&row[..4]);
            image.bytes.extend_from_slice(row);
            image.bytes.extend_from_slice(&row[stride-4..]);
        }
        page.texture.update_part(&image, rect.x as i32-1, rect.y as i32-1, (w+2) as i32, (h+2) as i32);
        texture::record_upload(image.bytes.len());
        self.pixels = image.bytes;
        page.live += 1;
        (page.texture.clone(), Some((i,rect)), bytes)
    }

    pub(super) fn release(&mut self, (i, rect): (usize, Rect)) -> usize {
        let page = self.pages[i].as_mut().unwrap();
        page.live -= 1;
        if page.live == 0 {
            self.pages[i] = None;
            PAGE_BYTES
        } else {
            page.free.push(rect);
            0
        }
    }
}
