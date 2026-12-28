pub mod animation;
pub mod map;
mod texture;

pub use texture::Palette;

use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const RECORD_SIZE: u64 = 40;
const CACHE_LIMIT: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;

fn pack_family(name: &str) -> &str {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    match stem.rsplit_once('_') {
        Some((family, version)) if !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()) => family,
        _ => stem,
    }
}

pub struct GraphicPack {
    pub name: String,
    pub count: u64,
    index: PathBuf,
    data: PathBuf,
}

pub struct AlbumEntry {
    pub name: String,
    pub tribe: usize,
    pub image: u32,
}

pub struct Graphic {
    pub id: u32,
    pub offset: u32,
    pub anchor: (i32, i32),
    pub size: (u32, u32),
    pub bytes: Vec<u8>,
}

pub struct GraphicReader {
    packs: Arc<[GraphicPack]>,
    files: Vec<Option<(File, File)>>,
    pub palette: Option<Arc<Palette>>,
}

impl GraphicReader {
    pub fn read(&mut self, pack: usize, row: u64) -> io::Result<Graphic> {
        let files = self.files.get_mut(pack)
            .ok_or_else(|| io::Error::other("Unknown graphic pack"))?;
        let pack = &self.packs[pack];
        if files.is_none() {
            *files = Some((File::open(&pack.index)?, File::open(&pack.data)?));
        }
        let (index, data) = files.as_mut().unwrap();
        pack.read_from(row, index, data)
    }
}

#[derive(Default)]
pub struct Resources {
    palettes: Vec<(String, Arc<Palette>)>,
    palette_serials: Arc<[u32]>,
    animation_palettes: BTreeMap<u16, Option<std::sync::Arc<Palette>>>,
    active_palette: usize,
    pub animations: Vec<animation::Archive>,
    pub maps: Vec<map::MapFile>,
    pub sounds: BTreeMap<u16, PathBuf>,
    pub warps: map::Warps,
    pub album: BTreeMap<u16, AlbumEntry>,
    tiles: Option<map::TileIndex>,
    tile_worker: Option<std::thread::JoinHandle<(io::Result<map::TileIndex>, map::MapLoadStats)>>,
    tile_report: Option<io::Result<map::MapLoadStats>>,
    files: BTreeMap<PathBuf, u64>,
    packs: Arc<[GraphicPack]>,
    cache: VecDeque<((usize, u64), Graphic)>,
    cached_bytes: usize,
}

impl Resources {
    pub fn open(root: &Path) -> io::Result<Self> {
        let mut resources = Self::default();
        resources.scan(&root.join("bin"))?;
        let custom = root.join("palettes");
        if custom.is_dir() {
            resources.scan(&custom)?;
        }
        let maps = root.join("map");
        if maps.is_dir() {
            resources.scan(&maps)?;
        }
        let mut packs = Vec::new();
        for (index, len) in &resources.files {
            let Some(name) = index.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if name.to_ascii_lowercase().ends_with(".cgp") {
                if let Ok(palette) = Palette::load(index) {
                    resources.palettes.push((name.to_owned(), Arc::new(palette)));
                }
            }
            let Some(suffix) = name.strip_prefix("GraphicInfo") else {
                continue;
            };
            if !suffix.to_ascii_lowercase().ends_with(".bin") {
                continue;
            }
            let data = index.with_file_name(format!("Graphic{suffix}"));
            if !resources.files.contains_key(&data) || *len == 0 || *len % RECORD_SIZE != 0 {
                continue;
            }
            packs.push(GraphicPack {
                name: name.to_owned(),
                count: *len / RECORD_SIZE,
                index: index.clone(),
                data,
            });
        }
        resources.packs = packs.into();
        resources.select_palette("palet_00.cgp");
        resources.palette_serials = animation::palette_serials(root).into();
        resources.animations = animation::archives(&resources);
        resources.maps = map::catalog(&resources, &maps);
        let monsters = [
            "00a","00b","01","02a","02b","03b","10","20","24","30","31","41","43",
            "50a","50b","51","52","60","61","","63","90","91","92","93","03a",
        ];
        for id in (101..=118).chain(131..=143).chain(151..=169).chain(171..=176)
            .chain(180..=187).chain(190..=192).chain(198..=202).chain(204..=218).chain(251..=264).chain(266..=291).chain(425..=432).chain([5,51,57,462,465]) {
            let suffix = if id % 2 == 1 { 'a' } else { 'b' };
            let file = match id {
                5 => "cgnat04".into(),
                51 | 57 => format!("cgsys{:02}", id-51),
                101..=112 => format!("cgply{:02}{suffix}", (id - 101) / 2),
                113..=116 => format!("cgply06{suffix}{}", 1 + (id - 113) / 2),
                117..=118 => format!("cgply07{suffix}"),
                131..=140 => format!("cgply{:02}{suffix}", 10 + (id - 131) / 2),
                141..=143 => format!("cgply{}", id - 126),
                151..=176 => format!("cgmon{}", monsters[(id-151) as usize]),
                180..=183 => format!("cgmon_bs{}", id-179),
                184..=187 => format!("cgmon_bh{}", id-183),
                190..=192 => format!("cgmon_m{:02}", id-190),
                198..=200 => format!("cgmon_sample{:02}", id-197),
                201..=218 => format!("cgbtl{:02}", id-201),
                288..=290 => format!("cgefc37{}", ['a','b','c'][(id-288) as usize]),
                291 => "cgefc38".into(),
                462 => "puk3_landing06".into(),
                465 => "puk3_jump03".into(),
                425..=432 => ["26ground_on","27ground_off","28_water_on","29_water_of",
                    "30fire_on","31fire_of","32_wind_on","33_wind_off"][(id-425) as usize].into(),
                _ => format!("cgefc{:02}", id - 251),
            };
            let path = root.join("bin/se").join(format!("{file}.wav"));
            if path.is_file() {
                resources.sounds.insert(id, path);
            }
        }
        Ok(resources)
    }

    pub fn load_album(&mut self, path: &Path) -> io::Result<()> {
        let data = fs::read_to_string(path)?;
        for line in data.trim_start_matches('\u{feff}').lines() {
            if line.is_empty() || line.starts_with('#') { continue; }
            let mut fields = line.split('\t');
            let name = fields.next().unwrap_or_default();
            let tribe = fields.nth(3).and_then(|v| v.parse().ok());
            let image = fields.nth(25).and_then(|v| v.parse().ok());
            let id = fields.nth(2).and_then(|v| v.parse::<u16>().ok());
            if let (Some(id @ 1..=959), Some(tribe), Some(image)) = (id, tribe, image) {
                self.album.entry(id).or_insert_with(|| AlbumEntry { name: name.into(), tribe, image });
            }
        }
        Ok(())
    }

    pub fn palette_name(&self) -> &str {
        self.palettes.get(self.active_palette).map_or("None", |p| p.0.as_str())
    }

    fn world_palette_index(&self, id: i32) -> Option<usize> {
        const SUFFIXES: &[&str] = &[
            "00","01","02","03","04","05","06","07","08","09","10","11","12","13","14","15",
            "opA","opB","opC","black","white","logo00","logo01","logo02J","idpass","opDJ",
            "logo02","opAex","opBex","ld2","ssv2","tiex","tiv2_1","tiv2_2","e_s","logo02cn",
            "logo36cn","logo37cn","10","06","08","04","14","15","e_s",
        ];
        let name = format!("palet_{}.cgp", SUFFIXES.get(id as usize)?);
        self.palettes.iter().position(|p| p.0.eq_ignore_ascii_case(&name))
    }

    pub fn world_palette(&self, id: i32) -> Option<&Palette> {
        Some(self.palettes[self.world_palette_index(id)?].1.as_ref())
    }

    pub fn select_world_palette(&mut self, id: i32) -> bool {
        let Some(index) = self.world_palette_index(id) else { return false };
        std::mem::replace(&mut self.active_palette, index) != index
    }

    pub fn select_palette(&mut self, name: &str) -> bool {
        let Some(index) = self.palettes.iter().position(|p| p.0.eq_ignore_ascii_case(name)) else {
            return false;
        };
        self.active_palette = index;
        true
    }

    pub fn cycle_palette(&mut self, step: i32) {
        if !self.palettes.is_empty() {
            self.active_palette = (self.active_palette as i64 + step as i64)
                .rem_euclid(self.palettes.len() as i64) as usize;
        }
    }

    fn scan(&mut self, dir: &Path) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                self.scan(&entry.path())?;
            } else if kind.is_file() {
                self.files.insert(entry.path(), entry.metadata()?.len());
            }
        }
        Ok(())
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    pub fn packs(&self) -> &[GraphicPack] {
        &self.packs
    }

    pub fn graphic_reader(&self) -> GraphicReader {
        GraphicReader {
            packs: Arc::clone(&self.packs),
            files: (0..self.packs.len()).map(|_| None).collect(),
            palette: self.palettes.get(self.active_palette).map(|p| Arc::clone(&p.1)),
        }
    }

    pub fn tile_index_bytes(&self) -> usize {
        self.tiles.as_ref().map_or(0, |tiles| tiles.capacity() * size_of::<(u32, map::Picture)>())
    }

    pub fn cache_usage(&self) -> (usize, usize) {
        (self.cache.len(), self.cached_bytes)
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
        self.cached_bytes = 0;
    }

    pub fn animation_palette(&mut self, index: u16) -> io::Result<Option<std::sync::Arc<Palette>>> {
        let Some(&serial) = self.palette_serials.get(index as usize) else { return Ok(None) };
        if serial == 0 { return Ok(None); }
        if let Some(cached) = self.animation_palettes.get(&index) {
            return Ok(cached.clone());
        }
        let result = (|| {
            let picture = self.picture_by_serial(serial)?.ok_or_else(|| io::Error::other("Missing palette picture"))?;
            let (graphic, _, _) = self.graphic(picture.key.0, picture.key.1)?;
            graphic.embedded_palette().map(std::sync::Arc::new).map_err(io::Error::other)
        })();
        self.animation_palettes.insert(index, result.as_ref().ok().cloned());
        result.map(Some)
    }

    pub fn graphic(&mut self, pack: usize, row: u64) -> io::Result<(&Graphic, bool, Option<&Palette>)> {
        let key = (pack, row);
        let hit = self.cache.iter().position(|(k, _)| *k == key);
        if let Some(i) = hit {
            let entry = self.cache.remove(i).unwrap();
            self.cache.push_front(entry);
        } else {
            let pack = self.packs.get(pack)
                .ok_or_else(|| io::Error::other("Unknown graphic pack"))?;
            let graphic = pack.read(row)?;
            while self.cache.len() >= MAX_ENTRIES
                || self.cached_bytes + graphic.bytes.len() > CACHE_LIMIT
            {
                let (_, old) = self.cache.pop_back().unwrap();
                self.cached_bytes -= old.bytes.len();
            }
            self.cached_bytes += graphic.bytes.len();
            self.cache.push_front((key, graphic));
        }
        Ok((&self.cache[0].1, hit.is_some(), self.palettes.get(self.active_palette).map(|p| p.1.as_ref())))
    }
}

impl GraphicPack {
    fn read(&self, row: u64) -> io::Result<Graphic> {
        self.read_from(row, &mut File::open(&self.index)?, &mut File::open(&self.data)?)
    }

    fn read_from(&self, row: u64, index: &mut File, data: &mut File) -> io::Result<Graphic> {
        if row >= self.count {
            return Err(io::Error::other("Graphic row out of bounds"));
        }
        index.seek(SeekFrom::Start(row * RECORD_SIZE))?;
        let mut record = [0; RECORD_SIZE as usize];
        index.read_exact(&mut record)?;
        let field = |i: usize| u32::from_le_bytes(record[i..i + 4].try_into().unwrap());
        let offset = field(4);
        let length = field(8) as usize;
        if !(16..=CACHE_LIMIT).contains(&length)
            || u64::from(offset) + length as u64 > data.metadata()?.len()
        {
            return Err(io::Error::other("Invalid graphic range or record exceeds 16 MiB"));
        }
        data.seek(SeekFrom::Start(u64::from(offset)))?;
        let mut bytes = vec![0; length];
        data.read_exact(&mut bytes)?;
        if !bytes.starts_with(b"RD") {
            return Err(io::Error::other("Missing RD signature"));
        }
        Ok(Graphic {
            id: field(0),
            offset,
            anchor: (field(12) as i32, field(16) as i32),
            size: (field(20), field(24)),
            bytes,
        })
    }
}
