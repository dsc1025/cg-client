use super::Resources;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;

pub struct Archive {
    pub name: String,
    pub pack: usize,
    pub count: usize,
    frame_offset: u32,
    index: PathBuf,
    rows: std::sync::OnceLock<std::collections::HashMap<u32, usize>>,
    data: PathBuf,
}

pub struct Animation {
    pub id: u32,
    pub clips: Vec<Clip>,
}

pub struct Clip {
    pub direction: u16,
    pub action: u16,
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
        let Some((family, _)) = suffix.rsplit_once('_') else { continue };
        let data = index.with_file_name(format!("Anime{suffix}"));
        let Some(pack) = resources.packs.iter().position(|p| {
            p.index.parent() == index.parent()
                && p.name.rsplit_once('_').is_some_and(|(stem, _)| {
                    stem.strip_prefix("GraphicInfo") == Some(family)
                })
        }) else { continue };
        if *len > 0 && *len % 12 == 0 && resources.files.contains_key(&data) {
            // Anime_4 starts at 19642, after 72 additional map graphics in GraphicInfo_66.
            let frame_offset = if name == "AnimeInfo_4.bin" && resources.packs[pack].name == "GraphicInfo_66.bin"
                && resources.packs[pack].count == 252824 { 72 } else { 0 };
            result.push(Archive {
                name: name.into(), pack, count: (*len / 12) as usize, frame_offset,
                index: index.clone(), data, rows: Default::default(),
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
        let extended = data.get_ref().get(16..20) == Some(&[255; 4][..]);
        for _ in 0..count {
            let mut head = [0; 12];
            data.read_exact(&mut head)?;
            let n = dword(&head, 8) as usize;
            if n > 16384 {
                return Err(io::Error::other("Invalid frame count"));
            }
            let pos = data.position() as usize;
            let flags = if extended {
                if data.get_ref().get(pos + 4..pos + 8) != Some(&[255; 4][..]) {
                    return Err(io::Error::other("Invalid extended animation header"));
                }
                data.set_position((pos + 8) as u64);
                word(data.get_ref(), pos + 2)
            } else { 0 };
            let mut frames = Vec::with_capacity(n);
            for _ in 0..n {
                let mut frame = [0; 10];
                data.read_exact(&mut frame)?;
                frames.push(Frame {
                    row: dword(&frame, 0).checked_add(self.frame_offset)
                        .ok_or_else(|| io::Error::other("Invalid animation frame"))?,
                    dx: word(&frame, 4) as i16,
                    dy: word(&frame, 6) as i16,
                    event: word(&frame, 8),
                });
            }
            if n != 0 {
                let duration = dword(&head, 4) as f32 / 1000.0;
                clips.push(Clip {
                    action: word(&head, 2), direction: word(&head, 0), flags, frames,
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
