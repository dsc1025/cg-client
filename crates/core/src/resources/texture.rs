use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use super::Graphic;

struct Bitmap<'a> {
    data: std::borrow::Cow<'a, [u8]>,
    pixels: usize,
}

impl Bitmap<'_> {
    fn palette(&self) -> Option<Palette> {
        let colors = &self.data[self.pixels..];
        if colors.is_empty() { return None; }
        let mut palette = Palette([[0; 4]; 256]);
        palette.set_bgr(0, colors);
        Some(palette)
    }
}

#[derive(Clone)]
pub struct Palette([[u8; 4]; 256]);

impl Palette {
    // Alpha 1 marks a world palette index. Embedded RGBA colors keep alpha 0 or 255.
    pub const INDEXED: Self = {
        let mut colors = [[0; 4]; 256];
        let mut i = 1;
        while i < 256 {
            colors[i] = [i as u8, 0, 0, 1];
            i += 1;
        }
        Self(colors)
    };

    pub fn colors(&self) -> &[[u8; 4]; 256] { &self.0 }

    pub(super) fn load(path: &Path) -> io::Result<Self> {
        let mut bytes = [0; 224 * 3];
        File::open(path)?.read_exact(&mut bytes)?;
        let mut palette = Self([[0; 4]; 256]);
        palette.set_bgr(16, &bytes);
        let reserved: [u32; 32] = [
            0x000000, 0x000080, 0x008000, 0x008080, 0x800080, 0x800000, 0x808000, 0xc0c0c0,
            0xc0dcc0, 0xf0caa6, 0x0000de, 0x005fff, 0xa0ffff, 0xd25f00, 0xffd250, 0x28e128,
            0x96c3f5, 0x5fa01e, 0x467dc3, 0x1e559b, 0x374146, 0x1e2328, 0xf0fbff, 0xa56e3a,
            0x808080, 0x0000ff, 0x00ff00, 0x00ffff, 0xff0000, 0xff80ff, 0xffff00, 0xffffff,
        ];
        for (index, color) in (0..16).chain(240..256).zip(reserved) {
            let [r, g, b, _] = color.to_le_bytes();
            palette.0[index] = [r, g, b, 255];
        }
        palette.0[0] = [0; 4];
        Ok(palette)
    }

    fn set_bgr(&mut self, start: usize, bytes: &[u8]) {
        for (dest, bgr) in self.0[start..].iter_mut().zip(bytes.chunks_exact(3)) {
            *dest = [bgr[2], bgr[1], bgr[0], 255];
        }
        self.0[0] = [0; 4];
    }
}

impl Graphic {
    fn bitmap(&self) -> Result<Bitmap<'_>, &'static str> {
        let header = self.bytes.get(..16).ok_or("Short RD header")?;
        let version = header[2];
        if version > 3 {
            return Err("Unsupported RD version");
        }
        let width = u32::from_le_bytes(header[4..8].try_into().unwrap());
        let height = u32::from_le_bytes(header[8..12].try_into().unwrap());
        if (width, height) != self.size || !(1..=4096).contains(&width)
            || !(1..=4096).contains(&height)
        {
            return Err("Invalid or mismatched RD dimensions");
        }
        let pixels = (width * height) as usize;
        let mut input = &self.bytes[16..];
        let mut palette_len = 0;
        if version >= 2 {
            let mut len = [0; 4];
            input.read_exact(&mut len).map_err(|_| "Short RD palette header")?;
            palette_len = u32::from_le_bytes(len) as usize;
            if palette_len > 768 || palette_len % 3 != 0 {
                return Err("Invalid RD palette size");
            }
        }
        let expected = pixels + palette_len;
        let data = if version & 1 == 1 {
            std::borrow::Cow::Owned(expand(input, expected)?)
        } else {
            std::borrow::Cow::Borrowed(input.get(..expected).ok_or("Short RD bitmap")?)
        };
        Ok(Bitmap { data, pixels })
    }

    pub(super) fn embedded_palette(&self) -> Result<Palette, &'static str> {
        self.bitmap()?.palette().ok_or("Missing animation palette")
    }

    pub fn rgba(&self, external: Option<&Palette>) -> Result<Vec<u8>, &'static str> {
        self.animation_rgba(external, None)
    }

    pub fn animation_rgba(&self, external: Option<&Palette>, selected: Option<&Palette>) -> Result<Vec<u8>, &'static str> {
        let bitmap = self.bitmap()?;
        let embedded = bitmap.palette();
        let palette = selected.or(embedded.as_ref()).or(external).ok_or("Cannot read bin/pal/palet_00.cgp")?;
        let pixels = bitmap.pixels;
        let indices = &bitmap.data[..pixels];
        let mut rgba = Vec::with_capacity(pixels);
        for row in indices.chunks_exact(self.size.0 as usize).rev() {
            rgba.extend(row.iter().map(|&index| palette.0[index as usize]));
        }
        Ok(rgba.into_flattened())
    }
}

fn expand(mut input: &[u8], expected: usize) -> Result<Vec<u8>, &'static str> {
    fn byte(input: &mut &[u8]) -> Result<u8, &'static str> {
        let (value, rest) = input.split_first().ok_or("Truncated RD stream")?;
        *input = rest;
        Ok(*value)
    }

    let mut output = Vec::with_capacity(expected);
    while output.len() < expected {
        let code = byte(&mut input)?;
        let run = match code >> 4 {
            0..=2 => None,
            8..=10 => Some(byte(&mut input)?),
            12..=14 => Some(0),
            _ => return Err("Unknown RD compression code"),
        };
        let mut count = (code & 15) as usize;
        for _ in 0..((code >> 4) & 3) {
            count = (count << 8) | byte(&mut input)? as usize;
        }
        if count > expected - output.len() {
            return Err("RD run exceeds bitmap size");
        }
        if let Some(value) = run {
            output.resize(output.len() + count, value);
        } else {
            output.extend_from_slice(input.get(..count).ok_or("Truncated RD literal")?);
            input = &input[count..];
        }
    }
    Ok(output)
}
