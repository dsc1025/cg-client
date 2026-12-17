use super::Resources;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

pub(super) fn palette_serials(root: &std::path::Path) -> Vec<u32> {
    // cg.exe 0x575638, including the reserved slot at index zero.
    const BASE_COUNT: u16 = 1752;
    const RUNS: &[(u16, u32)] = &[
        (1, 110300), (75, 110380), (91, 110400), (106, 110420), (155, 110500),
        (157, 110600), (193, 110650), (229, 110700), (245, 110750), (262, 113000),
        (1262, 110401), (1274, 110414), (1275, 110504), (1276, 110376), (1280, 110469),
        (1289, 110520), (1355, 114165), (1390, 110767), (1393, 110505), (1397, 110396),
        (1401, 110509), (1407, 110586), (1421, 110770), (1451, 114200), (1476, 110599),
        (1477, 110400), (1478, 104332), (1481, 104344), (1490, 104339), (1495, 104353),
        (1535, 104400), (1555, 104393), (1565, 104520), (1606, 104335), (1608, 104561),
        (1674, 104669), (1690, 104337), (1692, 104627), (1734, 104685), (1748, 104700),
    ];
    let mut serials = vec![0];
    for index in 1..BASE_COUNT {
        let (start, serial) = RUNS[RUNS.partition_point(|&(k, _)| k <= index) - 1];
        let stride = if start == 1535 { 6 } else { 1 };
        serials.push(serial + u32::from(index - start) * stride);
    }
    if let Ok(bytes) = std::fs::read(root.join("data/CGLoadSpr.dbf")) {
        if let Some(records) = palette_records(&bytes) {
            serials.extend(records.into_values());
        }
    }
    serials
}

fn palette_records(bytes: &[u8]) -> Option<std::collections::BTreeMap<i32, u32>> {
    let (header, payload) = bytes.split_at_checked(32)?;
    if &header[..4] != b"DBF\0" { return None; }
    let packed = payload.get(..dword(header, 8) as usize)?;
    let decoded = unpack_lzo1x(packed, dword(header, 4) as usize)?;
    let (info, rows) = decoded.split_at_checked(8)?;
    let count = dword(info, 0) as usize;
    let size = dword(info, 4) as usize;
    if size < 8 || count.checked_mul(size)? != rows.len() { return None; }
    Some(rows.chunks_exact(size).map(|row| (dword(row, 0) as i32, dword(row, 4))).collect())
}

fn unpack_lzo1x(mut input: &[u8], expected: usize) -> Option<Vec<u8>> {
    fn byte(input: &mut &[u8]) -> Option<usize> {
        let (&value, rest) = input.split_first()?;
        *input = rest;
        Some(value as usize)
    }

    fn length(input: &mut &[u8], tag: usize, mask: usize) -> Option<usize> {
        if tag & mask != 0 { return Some(tag & mask); }
        let mut n = mask;
        loop {
            let extra = byte(input)?;
            if extra != 0 { return n.checked_add(extra); }
            n = n.checked_add(255)?;
        }
    }

    let mut output = Vec::new();
    let mut literals = 0;
    let mut first = true;
    loop {
        let tag = byte(&mut input)?;
        if first && tag > 17 {
            literals = tag - 17;
        } else if tag < 16 && literals == 0 {
            literals = length(&mut input, tag, 15)?.checked_add(3)?;
        } else {
            let (distance, count, tail) = match tag {
                0..=15 => {
                    let long = literals >= 4;
                    let offset = (tag >> 2) + (byte(&mut input)? << 2);
                    (offset + if long { 2049 } else { 1 }, if long { 3 } else { 2 }, tag & 3)
                }
                16..=63 => {
                    let far = tag < 32;
                    let count = length(&mut input, tag, if far { 7 } else { 31 })?.checked_add(2)?;
                    let bits = byte(&mut input)? | (byte(&mut input)? << 8);
                    let offset = bits >> 2;
                    let distance = if far {
                        let high = (tag & 8) << 11;
                        if high + offset == 0 {
                            return (tag == 17 && input.is_empty() && output.len() == expected).then_some(output);
                        }
                        16384 + high + offset
                    } else { 1 + offset };
                    (distance, count, bits & 3)
                }
                _ => (1 + ((tag >> 2) & 7) + (byte(&mut input)? << 3), (tag >> 5) + 1, tag & 3),
            };
            if distance > output.len() || count > expected - output.len() { return None; }
            output.try_reserve(count).ok()?;
            for _ in 0..count {
                output.push(output[output.len() - distance]);
            }
            literals = tail;
        }
        first = false;
        if literals > expected - output.len() { return None; }
        let (data, rest) = input.split_at_checked(literals)?;
        output.try_reserve(literals).ok()?;
        output.extend_from_slice(data);
        input = rest;
    }
}

pub struct Archive {
    pub name: String,
    pub pack: usize,
    pub count: usize,
    index: PathBuf,
    rows: std::sync::OnceLock<std::collections::HashMap<u32, usize>>,
    shared: Mutex<SharedAnimations>,
    data: PathBuf,
}

#[derive(Default)]
struct SharedAnimations {
    rows: std::collections::HashMap<usize, Weak<Animation>>,
    hits: usize,
    loads: usize,
}

pub struct Animation {
    pub id: u32,
    pub clips: Vec<Clip>,
}

pub struct Clip {
    pub direction: u16,
    pub action: u16,
    pub palette: u16,
    pub flags: u16,
    pub frames: Vec<Frame>,
    pub frame_time: f32,
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub row: u32,
    pub dx: i16,
    pub dy: i16,
    pub event: u16,
}

impl Frame {
    pub fn sound(self) -> u16 {
        self.event % 10000
    }
}

pub(super) fn archives(resources: &Resources) -> Vec<Archive> {
    let mut result = Vec::new();
    for (index, len) in &resources.files {
        let Some(name) = index.file_name().and_then(|s| s.to_str()) else { continue };
        let Some(suffix) = name.strip_prefix("AnimeInfo") else { continue };
        let family = super::pack_family(suffix);
        let mut data = index.with_file_name(format!("Anime{suffix}"));
        if !resources.files.contains_key(&data) { data.set_extension("bin"); }
        let Some(pack) = resources.packs.iter().position(|p| {
            p.index.parent() == index.parent()
                && super::pack_family(&p.name).strip_prefix("GraphicInfo") == Some(family)
        }) else { continue };
        if *len > 0 && *len % 12 == 0 && resources.files.contains_key(&data) {
            result.push(Archive {
                name: name.into(), pack, count: (*len / 12) as usize,
                index: index.clone(), data, rows: Default::default(), shared: Default::default(),
            });
        }
    }
    result.sort_by_key(|archive| archive.name.matches('_').count() != 1
        || !archive.name.starts_with("AnimeInfo_"));
    result
}

impl Archive {
    pub fn find(&self, id: u32) -> Option<usize> {
        self.rows.get_or_init(|| {
            std::fs::read(&self.index).unwrap_or_default().chunks_exact(12).enumerate()
                .map(|(i, row)| (dword(row, 0), i)).collect()
        }).get(&id).copied()
    }

    pub fn load_shared(&self, row: usize) -> io::Result<Arc<Animation>> {
        let mut cache = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(animation) = cache.rows.get(&row).and_then(Weak::upgrade) {
            cache.hits += 1;
            return Ok(animation);
        }
        let animation = Arc::new(self.load(row)?);
        cache.rows.insert(row, Arc::downgrade(&animation));
        cache.loads += 1;
        Ok(animation)
    }

    pub fn animation_stats(&self) -> (usize, usize, usize, usize) {
        let mut cache = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let mut bytes = 0;
        cache.rows.retain(|_, weak| {
            let Some(animation) = weak.upgrade() else { return false };
            bytes += size_of::<Animation>() + animation.clips.capacity() * size_of::<Clip>();
            bytes += animation.clips.iter().map(|clip| clip.frames.capacity() * size_of::<Frame>()).sum::<usize>();
            true
        });
        (cache.hits, cache.loads, cache.rows.len(), bytes)
    }

    pub fn load(&self, row: usize) -> io::Result<Animation> {
        if row >= self.count {
            return Err(io::Error::other("Animation row out of range"));
        }
        let mut index = File::open(&self.index)?;
        index.seek(SeekFrom::Start(row as u64 * 12))?;
        let mut entry = [0; 12];
        index.read_exact(&mut entry)?;
        let id = dword(&entry, 0);
        let offset = dword(&entry, 4) as u64;
        let count = word(&entry, 8);
        let extended = word(&entry, 10) == 1;
        let mut file = File::open(&self.data)?;
        let mut end = file.metadata()?.len();
        if row + 1 < self.count {
            index.read_exact(&mut entry)?;
            let next = dword(&entry, 4) as u64;
            if next > offset {
                end = end.min(next);
            }
        }
        if end <= offset || count > 2048 {
            return Err(io::Error::other("Invalid animation range"));
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        file.take((end - offset).min(8 * 1024 * 1024)).read_to_end(&mut bytes)?;
        let mut data = io::Cursor::new(bytes);
        let mut clips = Vec::new();
        for _ in 0..count {
            let mut head = [0; 12];
            data.read_exact(&mut head)?;
            let n = dword(&head, 8) as usize;
            if n > 16384 {
                return Err(io::Error::other("Invalid frame count"));
            }
            let (palette, flags) = if extended {
                let mut extra = [0; 8];
                data.read_exact(&mut extra)?;
                (word(&extra, 0), word(&extra, 2))
            } else { (0, 0) };
            let mut frames = Vec::with_capacity(n);
            for _ in 0..n {
                let mut frame = [0; 10];
                data.read_exact(&mut frame)?;
                frames.push(Frame {
                    row: dword(&frame, 0),
                    dx: word(&frame, 4) as i16,
                    dy: word(&frame, 6) as i16,
                    event: word(&frame, 8),
                });
            }
            if n != 0 {
                let duration = dword(&head, 4) as f32 / 1000.0;
                clips.push(Clip {
                    action: word(&head, 2), direction: word(&head, 0), palette, flags, frames,
                    frame_time: (duration / n as f32).max(0.001),
                });
            }
        }
        if clips.is_empty() {
            return Err(io::Error::other("No playable clips"));
        }
        clips.sort_by_key(|c| (c.action, c.direction));
        Ok(Animation { id, clips })
    }
}

fn word(bytes: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([bytes[i], bytes[i + 1]])
}

fn dword(bytes: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap())
}

#[derive(Default)]
pub struct Playback {
    pub index: usize,
    pub paused: bool,
    remainder: f32,
    started: bool,
}

impl Playback {
    pub fn retarget_loop(&mut self, from: &Clip, to: &Clip) {
        if from.frames.len() == to.frames.len() && from.frame_time == to.frame_time { return; }
        let phase = (self.index as f32 + self.remainder / from.frame_time) / from.frames.len() as f32;
        let frame = phase * to.frames.len() as f32;
        self.index = (frame as usize).min(to.frames.len()-1);
        self.remainder = frame.fract() * to.frame_time;
    }

    pub fn step(&mut self, clip: &Clip, direction: i32) {
        self.index = (self.index as i32 + direction).rem_euclid(clip.frames.len() as i32) as usize;
        self.remainder = 0.0;
        self.started = false;
        self.paused = true;
    }

    pub fn advance(&mut self, clip: &Clip, dt: f32, looping: bool, mut event: impl FnMut(Frame)) {
        if self.paused { return; }
        if !self.started {
            event(clip.frames[self.index]);
            self.started = true;
        }
        self.remainder += dt;
        while self.remainder >= clip.frame_time {
            self.remainder -= clip.frame_time;
            if self.index + 1 == clip.frames.len() && !looping {
                self.paused = true;
                self.remainder = 0.0;
                break;
            }
            self.index = (self.index + 1) % clip.frames.len();
            event(clip.frames[self.index]);
        }
    }
}
