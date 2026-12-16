use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::PathBuf;

use cg_core::resources::{Resources, map::Map};

fn key(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |h,b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

pub(super) fn map_path(server: &str, header: &[i32; 12]) -> Option<PathBuf> {
    let [group, floor, width, height, _, _, dungeon, generation, extended, _, source, _] = *header;
    let root = std::env::var_os(if cfg!(windows) { "LOCALAPPDATA" } else { "HOME" })?;
    Some(PathBuf::from(root).join("cg-client").join("map").join(format!("{:016x}", key(server)))
        .join(group.to_string()).join(format!("{floor}-{dungeon}-{generation}-{extended}-{source}-{width}x{height}.dat")))
}

pub(super) fn exploration_path(server: &str, header: &[i32; 12], account: &str, role: i32) -> Option<PathBuf> {
    let map = map_path(server, header)?;
    Some(map.parent()?.join("explored").join(format!("{:016x}-{role}",key(account)))
        .join(map.file_name()?).with_extension("bin"))
}

pub(super) struct MapCache {
    path: PathBuf,
    file: Option<File>,
    missing: bool,
}

impl MapCache {
    fn lock(&self) -> io::Result<File> {
        let dir = self.path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let lock = OpenOptions::new().create(true).truncate(false).read(true).write(true)
            .open(dir.join("cache.lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    pub fn open(server: &str, header: &[i32; 12], resources: &mut Resources, art: u32) -> (Option<Self>, Map) {
        let [group, floor, width, height, ..] = *header;
        let id = floor as u32;
        let mut cache = map_path(server,header).map(|path| Self { path, file: None, missing: false });
        if let Some(c) = &mut cache {
            let loaded = c.lock().and_then(|_lock| resources.load_cached_map(&c.path, art, width, height));
            match loaded {
                Ok(mut map) => {
                    map.id = id;
                    match OpenOptions::new().write(true).open(&c.path) {
                        Ok(file) => c.file = Some(file),
                        Err(e) => {
                            log::warn!("Cannot update map cache {}: {e}", c.path.display());
                            return (None, map);
                        }
                    }
                    return (cache, map);
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => c.missing = true,
                Err(e) => log::warn!("Ignoring map cache {}: {e}", c.path.display()),
            }
        }
        let mut map = resources.maps.iter().position(|m| group == 0 && art == id && m.id == id)
            .and_then(|i| resources.load_map(i).ok())
            .filter(|m| m.width == width && m.height == height)
            .unwrap_or_else(|| resources.empty_map(art, width, height));
        map.id = id;
        (cache, map)
    }

    pub fn store(&mut self, map: &Map, rect: [i32; 4], changed: bool) -> io::Result<()> {
        if !changed && self.file.is_some() { return Ok(()); }
        let _lock = self.lock()?;
        let n = map.cells.len();
        if self.file.is_none() && self.missing && self.path.is_file() {
            self.file = Some(OpenOptions::new().write(true).open(&self.path)?);
        }
        if self.file.is_none() {
            let mut bytes = Vec::with_capacity(20 + 6*n);
            bytes.extend_from_slice(b"MAP\x01");
            bytes.extend_from_slice(&[0; 8]);
            bytes.extend_from_slice(&map.width.to_le_bytes());
            bytes.extend_from_slice(&map.height.to_le_bytes());
            for layer in 0..3 {
                for c in &map.cells {
                    bytes.extend_from_slice(&[c.ground, c.object, c.flags][layer].to_le_bytes());
                }
            }
            let temp = self.path.with_extension(format!("{}.tmp", std::process::id()));
            fs::write(&temp, bytes)?;
            fs::rename(temp, &self.path)?;
            self.file = Some(OpenOptions::new().write(true).open(&self.path)?);
            return Ok(());
        }
        let file = self.file.as_mut().unwrap();
        let [x, y, right, bottom] = rect.map(|v| v as usize);
        let mut row = Vec::with_capacity((right-x)*2);
        for layer in 0..3 {
            for line in y..bottom {
                let start = line * map.width as usize + x;
                row.clear();
                for c in &map.cells[start..start+right-x] {
                    row.extend_from_slice(&[c.ground, c.object, c.flags][layer].to_le_bytes());
                }
                file.seek(SeekFrom::Start((20 + 2*(layer*n + start)) as u64))?;
                file.write_all(&row)?;
            }
        }
        Ok(())
    }
}

pub(super) fn checksums(map: &Map, rect: [i32; 4]) -> Option<[i32; 3]> {
    let [x, y, right, bottom] = rect;
    let width = (right-x) as usize;
    let count = width * (bottom-y) as usize;
    if count > 729 { return None; }
    let mut sums = [0u16; 3];
    for i in 0..729 {
        let values = if i < count {
            let index = (y as usize + i/width) * map.width as usize + x as usize + i%width;
            let c = &map.cells[index];
            if c.flags & 0xc000 != 0xc000 { return None; }
            [c.ground, c.object, c.flags & 0x01ff]
        } else { [0; 3] };
        for (crc, value) in sums.iter_mut().zip(values) {
            for byte in value.to_le_bytes() {
                for _ in 0..8 {
                    *crc = (*crc << 1) ^ if *crc & 0x8000 != 0 { 0x1021 } else { 0 };
                }
                *crc ^= u16::from(byte.reverse_bits());
            }
        }
    }
    Some(sums.map(i32::from))
}
