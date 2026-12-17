use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

#[cfg(target_arch = "wasm32")]
pub(super) use macroquad::audio::{PlaySoundParams, Sound, play_sound, set_sound_volume, stop_sound};

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::sync::{Arc, mpsc::Sender};
    pub(crate) use quad_snd::PlaySoundParams;

    pub(super) enum Command {
        Load(super::Job),
        Play(Arc<quad_snd::Sound>, PlaySoundParams),
        Stop(Arc<quad_snd::Sound>),
        Volume(Arc<quad_snd::Sound>, f32),
        Delete(Arc<quad_snd::Sound>),
    }

    pub(crate) struct Sound(pub(super) Arc<quad_snd::Sound>, pub(super) Sender<Command>);

    impl Drop for Sound {
        fn drop(&mut self) {
            let _ = self.1.send(Command::Delete(self.0.clone()));
        }
    }

    pub(crate) fn play_sound(sound: &Sound, params: PlaySoundParams) {
        let _ = sound.1.send(Command::Play(sound.0.clone(), params));
    }

    pub(crate) fn stop_sound(sound: &Sound) {
        let _ = sound.1.send(Command::Stop(sound.0.clone()));
    }

    pub(crate) fn set_sound_volume(sound: &Sound, volume: f32) {
        let _ = sound.1.send(Command::Volume(sound.0.clone(), volume));
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) use native::{PlaySoundParams, Sound, play_sound, set_sound_volume, stop_sound};
#[cfg(not(target_arch = "wasm32"))]
use native::Command;

#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Weak, mpsc};

#[cfg(not(target_arch = "wasm32"))]
struct Job {
    tx: mpsc::Sender<Command>,
    path: PathBuf,
    queued: Instant,
    active: Weak<()>,
    reply: mpsc::Sender<Result<Decoded, String>>,
}

#[cfg(not(target_arch = "wasm32"))]
struct Decoded {
    sound: Sound,
    bytes: u64,
    queue_us: u128,
    read_us: u128,
    decode_us: u128,
}

pub(super) struct Loader {
    #[cfg(not(target_arch = "wasm32"))]
    tx: mpsc::Sender<Command>,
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
            let (tx, rx) = mpsc::channel();
            if let Err(error) = std::thread::Builder::new().name(name.into()).spawn(move || {
                let ctx = quad_snd::AudioContext::new();
                for command in rx {
                    match command {
                        Command::Load(job) => {
                            if job.active.strong_count() == 0 { continue; }
                            let result = decode(&job, &ctx);
                            let _ = job.reply.send(result);
                        }
                        Command::Play(sound, params) => { sound.play(&ctx, params); }
                        Command::Stop(sound) => sound.stop(&ctx),
                        Command::Volume(sound, volume) => sound.set_volume(&ctx, volume),
                        Command::Delete(sound) => sound.delete(&ctx),
                    }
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
            let _ = self.tx.send(Command::Load(Job {
                tx: self.tx.clone(),
                path: path.to_owned(), queued: Instant::now(), active: Arc::downgrade(&active), reply,
            }));
            Load { rx, _active: active }
        }
        #[cfg(target_arch = "wasm32")]
        Load { path: path.to_owned() }
    }
}

fn read_wav(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() >= 44 && &bytes[..4] == b"RIFF" && &bytes[8..16] == b"WAVEfmt "
        && bytes[16..24] == [16, 0, 0, 0, 1, 0, 2, 0]
        && bytes[32..36] == [2, 0, 8, 0] && &bytes[36..40] == b"data"
    {
        let len = u32::from_le_bytes(bytes[40..44].try_into().unwrap());
        let riff = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        // Legacy stereo PCM may end on a left sample. Use the RIFF pad as a silent right sample.
        if len % 2 == 1 && u64::from(len) + 45 <= u64::from(riff) + 8
            && u64::from(len) + 45 <= bytes.len() as u64
        {
            let actual = (bytes.len() - 8).min(riff as usize) as u32;
            bytes[4..8].copy_from_slice(&actual.to_le_bytes());
            bytes[44 + len as usize] = 128;
            bytes[40..44].copy_from_slice(&(len + 1).to_le_bytes());
            log::info!(target: "perf", "wav_repair=stereo8_pad data_bytes={len} file={}", path.display());
        }
    }
    Ok(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn decode(job: &Job, ctx: &quad_snd::AudioContext) -> Result<Decoded, String> {
    let start = Instant::now();
    let bytes = read_wav(&job.path)?;
    let read = Instant::now();
    let size = super::validate_wav(&bytes)?;
    let sound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| quad_snd::Sound::load(ctx, &bytes)))
        .map_err(|_| "Cannot decode WAV".to_owned())?;
    Ok(Decoded {
        sound: Sound(Arc::new(sound), job.tx.clone()), bytes: size,
        queue_us: (start - job.queued).as_micros(),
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
        log::info!(target: "perf", "audio_load={kind} id={id} queue_us={} read_us={} decode_us={} decoded_bytes={}",
            data.queue_us, data.read_us, data.decode_us, data.bytes);
        Some(Ok((data.sound, data.bytes)))
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn poll(&mut self, _: &str, _: usize) -> Option<Result<(Sound, u64), String>> {
        Some(async {
            let bytes = read_wav(&self.path)?;
            let size = super::validate_wav(&bytes)?;
            let sound = macroquad::audio::load_sound_from_bytes(&bytes).await.map_err(|e| e.to_string())?;
            Ok((sound, size))
        }.await)
    }
}
