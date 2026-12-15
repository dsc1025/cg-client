mod texture;

pub use texture::Palette;

use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const RECORD_SIZE: u64 = 40;
const CACHE_LIMIT: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;

pub struct GraphicPack {
    pub name: String,
    pub count: u64,
    index: PathBuf,
    data: PathBuf,
}

pub struct Graphic {
    pub id: u32,
    pub offset: u32,
    pub anchor: (i32, i32),
    pub size: (u32, u32),
    pub bytes: Vec<u8>,
}

#[derive(Default)]
pub struct Resources {
    palette: Option<Palette>,
    files: BTreeMap<PathBuf, u64>,
    packs: Vec<GraphicPack>,
    cache: VecDeque<((usize, u64), Graphic)>,
    cached_bytes: usize,
}

impl Resources {
    pub fn open(root: &Path) -> io::Result<Self> {
        let mut resources = Self::default();
        resources.scan(&root.join("bin"))?;
        resources.palette = Palette::load(&root.join("bin/pal/palet_00.cgp")).ok();
        let maps = root.join("map");
        if maps.is_dir() {
            resources.scan(&maps)?;
        }
        for (index, len) in &resources.files {
            let Some(name) = index.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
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
            resources.packs.push(GraphicPack {
                name: name.to_owned(),
                count: *len / RECORD_SIZE,
                index: index.clone(),
                data,
            });
        }
        Ok(resources)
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

    pub fn cache_usage(&self) -> (usize, usize) {
        (self.cache.len(), self.cached_bytes)
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
        self.cached_bytes = 0;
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
        Ok((&self.cache[0].1, hit.is_some(), self.palette.as_ref()))
    }
}

impl GraphicPack {
    fn read(&self, row: u64) -> io::Result<Graphic> {
        if row >= self.count {
            return Err(io::Error::other("Graphic row out of bounds"));
        }
        let mut index = File::open(&self.index)?;
        index.seek(SeekFrom::Start(row * RECORD_SIZE))?;
        let mut record = [0; RECORD_SIZE as usize];
        index.read_exact(&mut record)?;
        let field = |i: usize| u32::from_le_bytes(record[i..i + 4].try_into().unwrap());
        let offset = field(4);
        let length = field(8) as usize;
        let mut data = File::open(&self.data)?;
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
