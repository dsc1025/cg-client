use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use super::{Entry, ImageEntry, Key, Ordering, Resources, TEXTURE_BYTES, Textures, vec2};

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
    large_done: Option<mpsc::Sender<()>>,
    started: Option<Instant>,
    uploads: usize,
    bytes: usize,
    upload_time: Duration,
}

impl MapLoad {
    pub(in crate::scene) fn large((w, h): (u32, u32)) -> bool {
        u64::from(w) * u64::from(h) > (BATCH_BYTES / 4) as u64
    }

    pub(in crate::scene) fn pending(&mut self, floor: u32, resources: &mut Resources, textures: &mut Textures,
                                    keys: impl Iterator<Item = Key>) -> bool {
        if self.receiver.is_none() {
            let mut seen = HashSet::new();
            let missing: Vec<_> = keys.filter(|&key| !textures.icon_cached(key) && seen.insert(key)).collect();
            if missing.is_empty() { return false; }
            self.started = Some(Instant::now());
            let mut reader = resources.graphic_reader();
            let indexed = textures.indexed;
            let selected = match resources.animation_palette(0) {
                Ok(palette) => palette,
                Err(_) => return false,
            };
            let (tx, rx) = mpsc::sync_channel(QUEUE_BATCHES);
            let (large_done, uploaded) = mpsc::channel();
            let worker = std::thread::Builder::new().name("map-graphics".into()).spawn(move || {
                let mut read = Duration::ZERO;
                let mut decode = Duration::ZERO;
                let mut batch = Vec::new();
                let mut bytes = 0;
                let mut decoded = 0;
                let mut large_count = 0;
                let mut large_max_bytes = 0;
                let mut read_errors = 0;
                let mut decode_errors = 0;
                for &(pack, row) in &missing {
                    let start = Instant::now();
                    let source = reader.read(pack, row);
                    read += start.elapsed();
                    let Ok(graphic) = source else { read_errors += 1; continue };
                    let size = graphic.size;
                    let anchor = graphic.anchor;
                    let large = Self::large(size);
                    if !batch.is_empty() && (large || batch.len() == BATCH_IMAGES
                        || bytes + size.0 as usize * size.1 as usize * 4 > BATCH_BYTES)
                    {
                        if tx.send(std::mem::take(&mut batch)).is_err() { return; }
                        bytes = 0;
                    }
                    let start = Instant::now();
                    let palette = if indexed { Some(&cg_core::resources::Palette::INDEXED) } else { reader.palette.as_deref() };
                    let result = graphic.animation_rgba(palette, selected.as_deref());
                    decode += start.elapsed();
                    drop(graphic);
                    let Ok(rgba) = result else { decode_errors += 1; continue };
                    decoded += 1;
                    let image = Decoded { key: (pack, row), size, anchor, rgba };
                    if large {
                        large_count += 1;
                        large_max_bytes = large_max_bytes.max(image.rgba.len());
                        // Wait for upload before allocating another oversized RGBA buffer.
                        if tx.send(vec![image]).is_err() || uploaded.recv().is_err() { return; }
                        continue;
                    }
                    bytes += image.rgba.len();
                    batch.push(image);
                }
                if !batch.is_empty() && tx.send(batch).is_err() { return; }
                log::info!(target: "perf",
                    "map_decode floor={floor} requested={} decoded={decoded} fallback={} graphic_load_us={} rgba_decode_us={} queue_limit_bytes={} large_count={large_count} large_max_bytes={large_max_bytes} read_errors={read_errors} decode_errors={decode_errors}",
                    missing.len(), missing.len() - decoded, read.as_micros(), decode.as_micros(), BATCH_BYTES * QUEUE_BATCHES);
            });
            if let Err(error) = worker {
                log::warn!("Cannot start map graphics loader: {error}");
                return false;
            }
            self.receiver = Some(rx);
            self.large_done = Some(large_done);
        } else {
            for key in keys { textures.icon_cached(key); }
        }
        match self.receiver.as_ref().unwrap().try_recv() {
            Ok(batch) => {
                let large = batch.len() == 1 && Self::large(batch[0].size);
                let _timer = crate::timing::UpdateTimer::new("texture_upload");
                let start = Instant::now();
                for Decoded { key, size, anchor, rgba } in batch {
                    let Entry::Vacant(slot) = textures.entries.entry((key, 0)) else { continue };
                    let (texture, region, bytes) = textures.atlas.upload(size, &rgba);
                    textures.bytes += bytes;
                    TEXTURE_BYTES.fetch_add(bytes, Ordering::Relaxed);
                    self.uploads += 1;
                    self.bytes += rgba.len();
                    slot.insert(Some(ImageEntry {
                        texture, region, offset: vec2(anchor.0 as f32, anchor.1 as f32),
                        opaque: Vec::new(), last_used: textures.tick,
                    }));
                }
                self.upload_time += start.elapsed();
                if large {
                    if let Some(done) = &self.large_done { let _ = done.send(()); }
                }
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
