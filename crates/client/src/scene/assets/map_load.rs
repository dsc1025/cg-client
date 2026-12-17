use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use super::{Entry, ImageEntry, Key, Ordering, Resources, TEXTURE_BYTES, Textures, texture, vec2};

const BATCH_BYTES: usize = 1024 * 1024;
const BATCH_IMAGES: usize = 48;
const QUEUE_BATCHES: usize = 3;

struct Decoded {
    key: Key,
    size: (u32, u32),
    anchor: (i32, i32),
    rgba: Vec<u8>,
}

#[derive(Default)]
pub(in crate::scene) struct MapLoad {
    receiver: Option<Receiver<Vec<Decoded>>>,
    started: Option<Instant>,
    uploads: usize,
    bytes: usize,
    upload_time: Duration,
}

impl MapLoad {
    pub(in crate::scene) fn pending(&mut self, floor: u32, resources: &mut Resources, textures: &mut Textures,
                                    keys: impl Iterator<Item = Key>) -> bool {
        if self.receiver.is_none() {
            let mut seen = HashSet::new();
            let missing: Vec<_> = keys.filter(|&key| !textures.icon_cached(key) && seen.insert(key)).collect();
            if missing.is_empty() { return false; }
            self.started = Some(Instant::now());
            let mut reader = resources.graphic_reader();
            let selected = match resources.animation_palette(0) {
                Ok(palette) => palette,
                Err(_) => return false,
            };
            let (tx, rx) = mpsc::sync_channel(QUEUE_BATCHES);
            let worker = std::thread::Builder::new().name("map-graphics".into()).spawn(move || {
                let mut read = Duration::ZERO;
                let mut decode = Duration::ZERO;
                let mut batch = Vec::new();
                let mut bytes = 0;
                let mut decoded = 0;
                for &(pack, row) in &missing {
                    let start = Instant::now();
                    let source = reader.read(pack, row);
                    read += start.elapsed();
                    let Ok(graphic) = source else { continue };
                    let (w, h) = graphic.size;
                    let pixels = u64::from(w) * u64::from(h);
                    if pixels > (BATCH_BYTES / 4) as u64 { continue; }
                    if batch.len() == BATCH_IMAGES || bytes + pixels as usize * 4 > BATCH_BYTES {
                        if tx.send(std::mem::take(&mut batch)).is_err() { return; }
                        bytes = 0;
                    }
                    let start = Instant::now();
                    let result = graphic.animation_rgba(reader.palette.as_deref(), selected.as_deref());
                    decode += start.elapsed();
                    let Ok(rgba) = result else { continue };
                    decoded += 1;
                    bytes += rgba.len();
                    batch.push(Decoded { key: (pack, row), size: graphic.size, anchor: graphic.anchor, rgba });
                }
                if !batch.is_empty() && tx.send(batch).is_err() { return; }
                log::info!(target: "perf",
                    "map_decode floor={floor} requested={} decoded={decoded} fallback={} graphic_load_us={} rgba_decode_us={} queue_limit_bytes={}",
                    missing.len(), missing.len() - decoded, read.as_micros(), decode.as_micros(), BATCH_BYTES * QUEUE_BATCHES);
            });
            if let Err(error) = worker {
                log::warn!("Cannot start map graphics loader: {error}");
                return false;
            }
            self.receiver = Some(rx);
        } else {
            for key in keys { textures.icon_cached(key); }
        }
        match self.receiver.as_ref().unwrap().try_recv() {
            Ok(batch) => {
                let _timer = crate::timing::UpdateTimer::new("texture_upload");
                let start = Instant::now();
                for Decoded { key, size, anchor, rgba } in batch {
                    let Entry::Vacant(slot) = textures.entries.entry((key, 0)) else { continue };
                    let texture = texture::upload_rgba(size, &rgba);
                    textures.bytes += rgba.len();
                    TEXTURE_BYTES.fetch_add(rgba.len(), Ordering::Relaxed);
                    self.uploads += 1;
                    self.bytes += rgba.len();
                    slot.insert(Some(ImageEntry {
                        texture, offset: vec2(anchor.0 as f32, anchor.1 as f32),
                        opaque: Vec::new(), last_used: textures.tick,
                    }));
                }
                self.upload_time += start.elapsed();
                true
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                log::info!(target: "perf",
                    "map_upload floor={floor} count={} bytes={} upload_us={} elapsed_us={}",
                    self.uploads, self.bytes, self.upload_time.as_micros(), self.started.unwrap().elapsed().as_micros());
                false
            }
        }
    }
}
