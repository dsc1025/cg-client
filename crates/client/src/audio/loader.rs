use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use macroquad::audio::Sound;

#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Weak, mpsc};

#[cfg(not(target_arch = "wasm32"))]
struct Job {
    path: PathBuf,
    queued: Instant,
    active: Weak<()>,
    reply: mpsc::Sender<Result<Decoded, String>>,
}

#[cfg(not(target_arch = "wasm32"))]
struct Decoded {
    samples: Vec<f32>,
    queue_us: u128,
    read_us: u128,
    decode_us: u128,
}

pub(super) struct Loader {
    #[cfg(not(target_arch = "wasm32"))]
    tx: mpsc::Sender<Job>,
}

pub(super) struct Load {
    #[cfg(not(target_arch = "wasm32"))]
    rx: mpsc::Receiver<Result<Decoded, String>>,
    #[cfg(not(target_arch = "wasm32"))]
    _active: Arc<()>,
    #[cfg(target_arch = "wasm32")]
    path: PathBuf,
}

impl Loader {
    pub fn new(name: &str) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tx, rx) = mpsc::channel::<Job>();
            if let Err(error) = std::thread::Builder::new().name(name.into()).spawn(move || {
                for job in rx {
                    if job.active.strong_count() == 0 { continue; }
                    let result = decode(&job);
                    let _ = job.reply.send(result);
                }
            }) {
                log::error!("Cannot start {name}: {error}");
            }
            Self { tx }
        }
        #[cfg(target_arch = "wasm32")]
        Self {}
    }

    pub fn request(&self, path: &Path) -> Load {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (reply, rx) = mpsc::channel();
            let active = Arc::new(());
            let _ = self.tx.send(Job {
                path: path.to_owned(), queued: Instant::now(), active: Arc::downgrade(&active), reply,
            });
            Load { rx, _active: active }
        }
        #[cfg(target_arch = "wasm32")]
        Load { path: path.to_owned() }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn decode(job: &Job) -> Result<Decoded, String> {
    let start = Instant::now();
    let bytes = std::fs::read(&job.path).map_err(|e| e.to_string())?;
    let read = Instant::now();
    super::validate_wav(&bytes)?;
    let samples = macroquad::audio::decode_sound(&bytes).map_err(|_| "Cannot decode WAV".to_owned())?;
    Ok(Decoded {
        samples, queue_us: (start - job.queued).as_micros(),
        read_us: (read - start).as_micros(), decode_us: read.elapsed().as_micros(),
    })
}

impl Load {
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn poll(&mut self, kind: &str, id: usize) -> Option<Result<(Sound, u64), String>> {
        let data = match self.rx.try_recv() {
            Ok(Ok(data)) => data,
            Ok(Err(error)) => return Some(Err(error)),
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => return Some(Err("Audio loader stopped".into())),
        };
        let bytes = std::mem::size_of_val(data.samples.as_slice()) as u64;
        let start = Instant::now();
        let sound = macroquad::audio::sound_from_samples(data.samples);
        let submit_us = start.elapsed().as_micros();
        log::info!(target: "perf", "audio_load={kind} id={id} queue_us={} read_us={} decode_us={} submit_us={submit_us} decoded_bytes={bytes}",
            data.queue_us, data.read_us, data.decode_us);
        Some(Ok((sound, bytes)))
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn poll(&mut self, _: &str, _: usize) -> Option<Result<(Sound, u64), String>> {
        Some(async {
            let bytes = std::fs::read(&self.path).map_err(|e| e.to_string())?;
            let size = super::validate_wav(&bytes)?;
            let sound = macroquad::audio::load_sound_from_bytes(&bytes).await.map_err(|e| e.to_string())?;
            Ok((sound, size))
        }.await)
    }
}
