use cg_core::resources::{Graphic, Palette};
use macroquad::prelude::*;

pub fn upload(graphic: &Graphic, palette: Option<&Palette>) -> Result<Texture2D, &'static str> {
    let rgba = graphic.rgba(palette)?;
    let (width, height) = graphic.size;
    let texture = Texture2D::from_rgba8(width as u16, height as u16, &rgba);
    texture.set_filter(FilterMode::Nearest);
    Ok(texture)
}
