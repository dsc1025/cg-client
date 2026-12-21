use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::coords::Tile;
use super::Resources;

pub type Warps = HashMap<(u32, Tile), (u32, Tile)>;
pub(super) type TileIndex = HashMap<u32, Picture>;

#[derive(Default)]
pub struct MapLoadStats {
    pub index_wait: Duration,
    pub index_read: Duration,
    pub index_build: Duration,
    pub index_files: usize,
    pub cut_lookup: Duration,
    pub map_read: Duration,
    pub header: Duration,
    pub cut_read: Duration,
    pub cells: Duration,
    pub picture_lookups: usize,
    pub empty: Duration,
}

fn timed<T>(elapsed: &mut Duration, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = f();
    *elapsed += start.elapsed();
    result
}

pub fn read_warps(path: &Path) -> io::Result<Warps> {
    let bytes = fs::read(path)?;
    let mut warps = Warps::new();
    for line in String::from_utf8_lossy(&bytes).lines() {
        if line.starts_with('#') { continue; }
        let values = line.split('\t').skip(1).take(6)
            .map(|v| v.trim().parse::<i32>()).collect::<Result<Vec<_>, _>>();
        let Ok(fields) = values else { continue };
        if let [from, x, y, to, tx, ty] = fields[..] {
            warps.insert((from as u32, Tile { x, y }), (to as u32, Tile { x: tx, y: ty }));
        }
    }
    Ok(warps)
}

pub struct MapFile {
    pub id: u32,
    path: PathBuf,
    cut: Option<PathBuf>,
}

pub(super) fn catalog(resources: &Resources, root: &Path) -> Vec<MapFile> {
    let mut files = Vec::new();
    for path in resources.files.keys().filter(|p| p.starts_with(root)) {
        if path.parent().is_none_or(|p| p != root && p != root.join("0")) { continue; }
        if path.extension().and_then(|e| e.to_str()) != Some("dat") { continue; }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok()) else {
            continue;
        };
        let cut = resources.map_cut(id);
        files.push(MapFile { id, path: path.clone(), cut });
    }
    files.sort_by_key(|m| m.id);
    files
}

#[derive(Clone, Copy)]
pub struct Picture {
    pub key: (usize, u64),
    pub crop: Option<[u16; 4]>,
    pub offset: (i32, i32),
    pub size: (u32, u32),
    pub ground: bool,
    pub footprint: (u8, u8),
    passage: u8,
}

#[derive(Clone, Default)]
pub struct Cell {
    pub ground: u16,
    pub object: u16,
    pub flags: u16,
    pub exit: bool,
    pub walkable: bool,
    base_walkable: bool,
}

pub struct Map {
    pub id: u32,
    pub width: i32,
    pub height: i32,
    pub cells: Vec<Cell>,
    pub pictures: HashMap<(u16, bool), Picture>,
    pub margin: (f32, f32),
    cuts: Option<Vec<u8>>,
}

fn word(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn dword(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

impl Resources {
    pub fn load_map(&mut self, index: usize) -> io::Result<Map> {
        self.load_map_timed(index, &mut MapLoadStats::default())
    }

    pub fn load_map_timed(&mut self, index: usize, stats: &mut MapLoadStats) -> io::Result<Map> {
        self.ensure_tiles_timed(stats)?;
        let map = self.maps.get(index).ok_or_else(|| io::Error::other("No map data"))?;
        let data = map.data(stats)?;
        map.decode(&data, self.tiles.as_ref().unwrap(), stats)
    }

    pub fn load_cached_map(&mut self, path: &Path, id: u32, width: i32, height: i32) -> io::Result<Map> {
        self.load_cached_map_timed(path, id, width, height, &mut MapLoadStats::default())
    }

    pub fn load_cached_map_timed(&mut self, path: &Path, id: u32, width: i32, height: i32,
                                 stats: &mut MapLoadStats) -> io::Result<Map> {
        self.ensure_tiles_timed(stats)?;
        let cut = timed(&mut stats.cut_lookup, || self.map_cut(id));
        let file = MapFile { id, path: path.to_owned(), cut };
        let data = file.data(stats)?;
        if !timed(&mut stats.header, || data.starts_with(b"MAP\x01") && dword(&data, 12) == width as u32 && dword(&data, 16) == height as u32) {
            return Err(io::Error::other("Map cache header mismatch"));
        }
        file.decode(&data, self.tiles.as_ref().unwrap(), stats)
    }

    fn map_cut(&self, id: u32) -> Option<PathBuf> {
        let name = format!("{id}.cut");
        self.files.keys().find(|p| p.file_name().and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(&name))).cloned()
    }

    pub fn empty_map(&self, id: u32, width: i32, height: i32) -> Map {
        self.empty_map_timed(id, width, height, &mut MapLoadStats::default())
    }

    pub fn empty_map_timed(&self, id: u32, width: i32, height: i32, stats: &mut MapLoadStats) -> Map {
        let cut = timed(&mut stats.cut_lookup, || self.map_cut(id));
        let cuts = timed(&mut stats.cut_read, || cut.and_then(|path| fs::read(path).ok()).filter(|b| valid_cut(b)));
        let cells = timed(&mut stats.empty, || vec![Cell::default(); width as usize * height as usize]);
        Map { id, width, height, cells,
            pictures: HashMap::new(), margin: (32.0, 24.0), cuts }
    }

    pub fn picture_by_serial(&mut self, serial: u32) -> io::Result<Option<Picture>> {
        self.ensure_tiles()?;
        Ok(self.tiles.as_ref().and_then(|tiles| tiles.get(&serial)).copied())
    }

    fn ensure_tiles(&mut self) -> io::Result<()> {
        if self.tiles.is_some() { return Ok(()); }
        self.ensure_tiles_timed(&mut MapLoadStats::default())
    }

    pub fn preload_tiles(&mut self) -> io::Result<()> {
        if self.tiles.is_some() || self.tile_worker.is_some() || self.packs.is_empty() { return Ok(()); }
        let build = self.tile_builder();
        self.tile_worker = Some(std::thread::Builder::new().name("tile-index".into()).spawn(move || {
            let mut stats = MapLoadStats::default();
            (build(&mut stats), stats)
        })?);
        Ok(())
    }

    pub fn poll_tile_preload(&mut self) -> Option<io::Result<MapLoadStats>> {
        if self.tile_worker.as_ref().is_some_and(|worker| worker.is_finished()) {
            self.finish_tile_preload();
        }
        self.tile_report.take()
    }

    fn finish_tile_preload(&mut self) -> Duration {
        let Some(worker) = self.tile_worker.take() else { return Duration::ZERO };
        let start = Instant::now();
        let result = worker.join();
        let wait = start.elapsed();
        self.tile_report = Some(match result {
            Ok((Ok(tiles), mut stats)) => {
                self.tiles = Some(tiles);
                stats.index_wait = wait;
                Ok(stats)
            }
            Ok((Err(error), _)) => Err(error),
            Err(_) => Err(io::Error::other("Graphic index worker panicked")),
        });
        wait
    }

    fn ensure_tiles_timed(&mut self, stats: &mut MapLoadStats) -> io::Result<()> {
        if self.tiles.is_some() { return Ok(()); }
        stats.index_wait += self.finish_tile_preload();
        if self.tiles.is_none() {
            self.tiles = Some(self.tile_builder()(stats)?);
        }
        Ok(())
    }

    fn tile_builder(&self) -> impl FnOnce(&mut MapLoadStats) -> io::Result<TileIndex> + Send + 'static + use<> {
        let sources = self.packs.clone();
        let serials = self.palette_serials.clone();
        move |stats| {
            let start = Instant::now();
            let before = stats.index_read;
            let mut tiles = TileIndex::new();
            let palettes: std::collections::HashSet<_> = serials.iter().copied().collect();
            let priorities: Vec<_> = sources.iter().map(|source| {
                let family = super::pack_family(&source.name);
                ["GraphicInfo", "GraphicInfoEx", "GraphicInfoV2", "GraphicInfoV3",
                 "GraphicInfo_PUK2", "GraphicInfo_PUK3", "GraphicInfo_Joy",
                 "GraphicInfo_Joy_EX", "GraphicInfo_Joy_CH1"].iter().position(|&s| s == family)
            }).collect();
            for (pack, source) in sources.iter().enumerate() {
                let bytes = timed(&mut stats.index_read, || fs::read(&source.index))?;
                stats.index_files += 1;
                for (row, entry) in bytes.chunks_exact(40).enumerate() {
                    let serial = dword(entry, 36);
                    if serial == 0 || !(1..=4096).contains(&dword(entry, 20))
                        || !(1..=4096).contains(&dword(entry, 24)) {
                        continue;
                    }
                    let picture = Picture {
                        key: (pack, row as u64),
                        crop: None,
                        offset: (dword(entry, 12) as i32, dword(entry, 16) as i32),
                        size: (dword(entry, 20), dword(entry, 24)),
                        ground: entry[31] == 1,
                        footprint: (entry[28].max(1), entry[29].max(1)),
                        passage: entry[30] & 3,
                    };
                    tiles.entry(serial).and_modify(|old| {
                        let portrait = match serial {
                            30000..=97000 => serial % 1000 == 0,
                            200000..=204175 | 205000..=205575 | 241400..=242775 | 270000..=270175 => serial % 25 == 0,
                            _ => false,
                        };
                        if (portrait || palettes.contains(&serial)) && priorities[pack] >= priorities[old.key.0] {
                            *old = picture;
                        }
                    }).or_insert(picture);
                }
            }
            stats.index_build += start.elapsed().saturating_sub(stats.index_read - before);
            Ok(tiles)
        }
    }

    pub fn apply_region(&mut self, map: &mut Map, origin: Tile, width: usize, layers: &[Vec<u16>; 3]) -> io::Result<bool> {
        self.ensure_tiles()?;
        let n = layers[0].len();
        if !(1..=45).contains(&width) || n == 0 || n % width != 0 || n / width > 45
            || layers[1].len() != n || layers[2].len() > n || origin.x < 0 || origin.y < 0
            || origin.x > map.width - width as i32 || origin.y > map.height - (n / width) as i32 {
            return Err(io::Error::other("Invalid region"));
        }
        let region = build(map.id, width as u32, (n / width) as u32, self.tiles.as_ref().unwrap(), map.cuts.take(),
            &mut 0, |i| (layers[0][i], layers[1][i], 0xc000 | (layers[2].get(i).copied().unwrap_or(0) & 0x01ff)));
        map.cuts = region.cuts;
        map.pictures.extend(region.pictures);
        map.margin.0 = map.margin.0.max(region.margin.0);
        map.margin.1 = map.margin.1.max(region.margin.1);
        let mut changed = false;
        for (i, cell) in region.cells.into_iter().enumerate() {
            let offset = (origin.y as usize + i / width) * map.width as usize + origin.x as usize + i % width;
            let old = &map.cells[offset];
            changed |= (old.ground, old.object, old.flags) != (cell.ground, cell.object, cell.flags);
            map.cells[offset] = cell;
        }
        map.update_passage(origin.x, origin.y, origin.x + width as i32, origin.y + (n / width) as i32);
        Ok(changed)
    }
}

impl MapFile {
    fn data(&self, stats: &mut MapLoadStats) -> io::Result<Vec<u8>> {
        let data = timed(&mut stats.map_read, || {
            if fs::metadata(&self.path)?.len() > 24_000_020 {
                return Err(io::Error::other("Oversized map file"));
            }
            fs::read(&self.path)
        })?;
        timed(&mut stats.header, || Self::validate(&data))?;
        Ok(data)
    }

    fn validate(data: &[u8]) -> io::Result<()> {
        if data.len() < 20 || !data.starts_with(b"MAP") {
            return Err(io::Error::other("Invalid MAP header"));
        }
        let width = dword(data, 12);
        let height = dword(data, 16);
        let area = u64::from(width) * u64::from(height);
        if !(1..=4_000_000).contains(&area) || data.len() != 20 + 6 * area as usize {
            return Err(io::Error::other("Incomplete or oversized map"));
        }
        Ok(())
    }

    fn decode(&self, data: &[u8], tiles: &TileIndex, stats: &mut MapLoadStats) -> io::Result<Map> {
        let width = dword(data, 12);
        let height = dword(data, 16);
        let n = width as usize * height as usize;
        let cuts = timed(&mut stats.cut_read, || self.cut.as_ref().map(fs::read).transpose())?;
        if let Some(bytes) = &cuts {
            if !valid_cut(bytes) {
                return Err(io::Error::other("Invalid CUT data"));
            }
        }
        let mut map = timed(&mut stats.cells, || build(self.id, width, height, tiles, cuts, &mut stats.picture_lookups, |i| (
            word(data, 20 + i * 2), word(data, 20 + (i + n) * 2), word(data, 20 + (i + 2 * n) * 2),
        )));
        map.update_passage(0, 0, map.width, map.height);
        Ok(map)
    }
}

fn valid_cut(bytes: &[u8]) -> bool {
    bytes.starts_with(b"CUT") && bytes.len() >= 12 && (bytes.len() - 12) % 18 == 0
}

fn build(id: u32, width: u32, height: u32, tiles: &TileIndex, cuts: Option<Vec<u8>>,
         lookups: &mut usize, read: impl Fn(usize) -> (u16, u16, u16)) -> Map {
        let n = width as usize * height as usize;
        let mut cells = Vec::with_capacity(n);
        let mut pictures = HashMap::new();
        let mut passages: [[Option<Box<[u8; 256]>>; 256]; 2] = [const { [const { None }; 256] }; 2];
        let mut margin = (32.0_f32, 24.0_f32);
        for i in 0..n {
            let (ground, object, flag) = read(i);
            let exit = matches!(flag & 0xff, 10 | 11);
            let mut ground_passage = 0;
            let mut object_passage = 1;
            for (id, is_object) in [(ground, false), (object, true)] {
                if id == 0 || (is_object && (200..=265).contains(&id)) { continue; }
                let [lo, hi] = id.to_le_bytes();
                let page = passages[is_object as usize][hi as usize].get_or_insert_with(|| Box::new([u8::MAX; 256]));
                let passage = &mut page[lo as usize];
                if *passage == u8::MAX {
                    *lookups += 1;
                    *passage = 0;
                    if let Some(pic) = picture(tiles, cuts.as_deref(), id, is_object) {
                        *passage = pic.passage;
                        let (x, y) = (pic.offset.0 as f32, pic.offset.1 as f32);
                        margin.0 = margin.0.max(x.abs()).max((x + pic.size.0 as f32).abs());
                        margin.1 = margin.1.max(y.abs()).max((y + pic.size.1 as f32).abs());
                        pictures.insert((id, is_object), pic);
                    }
                }
                if is_object { object_passage = *passage; } else { ground_passage = *passage; }
            }
            let walkable = flag & 0xff00 == 0xc000 && (cuts.is_some() || match object_passage {
                2 => true,
                1 => ground != 0 && ground_passage == 1,
                _ => false,
            });
            cells.push(Cell { ground, object, flags: flag, exit, walkable, base_walkable: walkable });
        }
        Map { id, width: width as i32, height: height as i32, cells, pictures, margin, cuts }
}

fn picture(tiles: &TileIndex, cuts: Option<&[u8]>, id: u16, object: bool) -> Option<Picture> {
    if let Some(cuts) = cuts {
        let start = 12 + id.checked_sub(1000)? as usize * 18;
        let record = cuts.get(start..start + 18)?;
        let mut pic = *tiles.get(&dword(record, 0))?;
        let rect = [word(record, 6), word(record, 8), word(record, 10), word(record, 12)];
        if rect[2] == 0 || rect[3] == 0 || rect[0] as u32 + rect[2] as u32 > pic.size.0
            || rect[1] as u32 + rect[3] as u32 > pic.size.1 { return None; }
        pic.crop = Some(rect);
        pic.size = (rect[2] as u32, rect[3] as u32);
        pic.offset = (-(word(record, 14) as i16 as i32), -(word(record, 16) as i16 as i32));
        pic.ground = !object;
        pic.footprint = (1, 1);
        return Some(pic);
    }
    let extended = if object { id == 25290 || id >= 30000 } else { id >= 20000 };
    let serial = id as u32;
    let key = if extended { serial + 200000 } else { serial };
    tiles.get(&key).or_else(|| tiles.get(&serial)).copied()
}

impl Map {
    fn update_passage(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        if self.cuts.is_some() { return; }
        let mut dx = 0;
        let mut dy = 0;
        for (&(_, object), pic) in &self.pictures {
            if object && matches!(pic.passage, 0 | 2) {
                dx = dx.max(i32::from(pic.footprint.0) - 1);
                dy = dy.max(i32::from(pic.footprint.1) - 1);
            }
        }
        if dx == 0 && dy == 0 { return; }
        let right = (right + dx).min(self.width);
        let top = (top - dy).max(0);
        for y in top..bottom {
            let row = y * self.width;
            for cell in &mut self.cells[(row + left) as usize..(row + right) as usize] {
                cell.walkable = cell.base_walkable;
            }
        }
        // Include anchors outside the updated region and apply forced passage last.
        for passage in [0, 2] {
            for y in top..(bottom + dy).min(self.height) {
                for x in (left - dx).max(0)..right {
                    let id = self.cells[(y * self.width + x) as usize].object;
                    if id == 0 { continue; }
                    let Some(pic) = self.pictures.get(&(id, true)) else { continue };
                    if pic.passage != passage || (passage == 0 && pic.footprint == (1, 1)) { continue; }
                    let end = (x + i32::from(pic.footprint.0)).min(right);
                    for ty in (y + 1 - i32::from(pic.footprint.1)).max(top)..=y.min(bottom - 1) {
                        for tx in x.max(left)..end {
                            let cell = &mut self.cells[(ty * self.width + tx) as usize];
                            cell.walkable = passage == 2 && cell.flags & 0xff00 == 0xc000;
                        }
                    }
                }
            }
        }
    }

    pub fn storage_bytes(&self) -> usize {
        self.cells.capacity() * size_of::<Cell>()
            + self.pictures.capacity() * size_of::<((u16, bool), Picture)>()
            + self.cuts.as_ref().map_or(0, Vec::capacity)
    }

    pub fn index(&self, tile: Tile) -> Option<usize> {
        if tile.x < 0 || tile.y < 0 || tile.x >= self.width || tile.y >= self.height {
            return None;
        }
        Some((tile.y * self.width + tile.x) as usize)
    }

    pub fn tile(&self, index: usize) -> Tile {
        Tile { x: index as i32 % self.width, y: index as i32 / self.width }
    }

    pub fn cell(&self, tile: Tile) -> Option<&Cell> {
        self.cells.get(self.index(tile)?)
    }

    pub fn walkable(&self, tile: Tile) -> bool {
        self.cell(tile).is_some_and(|cell| cell.walkable)
    }

    pub fn spawn(&self, near: Tile) -> Option<Tile> {
        if self.walkable(near) { return Some(near); }
        self.cells.iter().enumerate().filter(|(_, c)| c.walkable)
            .map(|(i, _)| self.tile(i))
            .min_by_key(|t| t.x.abs_diff(near.x) as u64 + t.y.abs_diff(near.y) as u64)
    }
}
