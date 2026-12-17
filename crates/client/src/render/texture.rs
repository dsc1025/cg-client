use cg_core::resources::{Graphic, Palette};
use macroquad::prelude::*;

thread_local! {
    static UPLOADS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
}

pub fn upload_totals() -> (u64, u64) { UPLOADS.with(|v| v.get()) }

pub fn record_upload(bytes: usize) {
    UPLOADS.with(|v| {
        let (count, total) = v.get();
        v.set((count + 1, total + bytes as u64));
    });
}

pub fn upload(graphic: &Graphic, palette: Option<&Palette>) -> Result<Texture2D, &'static str> {
    let rgba = graphic.rgba(palette)?;
    Ok(upload_rgba(graphic.size, &rgba))
}

pub fn upload_rgba((width, height): (u32, u32), rgba: &[u8]) -> Texture2D {
    let texture = Texture2D::from_rgba8(width as u16, height as u16, rgba);
    record_upload(rgba.len());
    texture.set_filter(FilterMode::Nearest);
    texture
}
