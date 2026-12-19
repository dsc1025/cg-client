use crate::{AudioContext, PlaySoundParams};

use std::cell::Cell;
use std::collections::HashMap;
use std::convert::{TryFrom, TryInto};
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc;

#[derive(Debug)]
struct SoundData {
    samples: Vec<f32>,
    loop_range: Range<usize>,
}

enum AudioMessage {
    AddSound(u32, SoundData),
    Play(u32, u32, bool, f32),
    Stop(u32),
    StopAll(u32),
    SetVolume(u32, f32),
    SetVolumeAll(u32, f32),
    Delete(u32),
}

#[derive(Debug)]
pub struct SoundState {
    sound_id: u32,
    play_id: u32,
    sample: usize,
    data: Arc<SoundData>,
    looped: bool,
    volume: f32,
}

pub struct Mixer {
    rx: mpsc::Receiver<AudioMessage>,
    sounds: HashMap<u32, Arc<SoundData>>,
    mixer_state: Vec<SoundState>,
}

pub struct MixerBuilder {
    rx: mpsc::Receiver<AudioMessage>,
}

pub struct MixerControl {
    tx: mpsc::Sender<AudioMessage>,
    sound_id: Cell<u32>,
    play_id: Cell<u32>,
}

pub struct Playback {
    play_id: u32,
}

impl Playback {
    pub fn stop(self, ctx: &AudioContext) {
        ctx.mixer_ctrl.send(AudioMessage::Stop(self.play_id));
    }

    pub fn set_volume(&self, ctx: &AudioContext, volume: f32) {
        ctx.mixer_ctrl
            .send(AudioMessage::SetVolume(self.play_id, volume));
    }
}

impl MixerControl {
    pub fn load(&self, data: &[u8]) -> u32 {
        let samples = load_samples_from_file(data).unwrap();
        let loop_range = wav_loop(data, samples.len()).unwrap_or(0..samples.len());
        self.add_sound(SoundData { samples, loop_range })
    }

    pub fn add_samples(&self, samples: Vec<f32>) -> u32 {
        self.add_sound(SoundData { loop_range: 0..samples.len(), samples })
    }

    fn add_sound(&self, data: SoundData) -> u32 {
        let sound_id = self.sound_id.get();

        self.tx
            .send(crate::mixer::AudioMessage::AddSound(sound_id, data))
            .unwrap_or_else(|_| println!("Audio thread died"));
        self.sound_id.set(sound_id + 1);

        sound_id
    }

    pub fn play(&self, sound_id: u32, params: PlaySoundParams) -> Playback {
        let play_id = self.play_id.get();

        self.send(AudioMessage::Play(
            sound_id,
            play_id,
            params.looped,
            params.volume,
        ));

        self.play_id.set(play_id + 1);

        Playback { play_id }
    }

    pub fn stop(&self, play_id: u32) {
        self.send(AudioMessage::Stop(play_id));
    }

    pub fn stop_all(&self, sound_id: u32) {
        self.send(AudioMessage::StopAll(sound_id));
    }

    pub fn set_volume_all(&self, sound_id: u32, volume: f32) {
        self.send(AudioMessage::SetVolumeAll(sound_id, volume));
    }

    pub fn delete(&self, sound_id: u32) {
        self.send(AudioMessage::Delete(sound_id));
    }

    fn send(&self, message: AudioMessage) {
        self.tx
            .send(message)
            .unwrap_or_else(|_| println!("Audio thread died"))
    }
}

impl MixerBuilder {
    pub fn build(self) -> Mixer {
        Mixer {
            rx: self.rx,
            sounds: HashMap::new(),
            mixer_state: vec![],
        }
    }
}

impl Mixer {
    pub fn new() -> (MixerBuilder, MixerControl) {
        let (tx, rx) = mpsc::channel();

        (
            MixerBuilder { rx },
            MixerControl {
                tx,
                sound_id: Cell::new(0),
                play_id: Cell::new(0),
            },
        )
    }

    pub fn fill_audio_buffer(&mut self, buffer: &mut [f32], frames: usize) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                AudioMessage::AddSound(id, data) => {
                    self.sounds.insert(id, Arc::new(data));
                }
                AudioMessage::Play(sound_id, play_id, looped, volume) => {
                    if let Some(data) = self.sounds.get(&sound_id) {
                        self.mixer_state.push(SoundState {
                            sound_id,
                            play_id,
                            sample: 0,
                            data: data.clone(),
                            looped,
                            volume,
                        });
                    }
                }
                AudioMessage::Stop(play_id) => {
                    if let Some(i) = self.mixer_state.iter().position(|s| s.play_id == play_id) {
                        self.mixer_state.swap_remove(i);
                    }
                }
                AudioMessage::StopAll(sound_id) => {
                    for i in (0..self.mixer_state.len()).rev() {
                        if self.mixer_state[i].sound_id == sound_id {
                            self.mixer_state.swap_remove(i);
                        }
                    }
                }
                AudioMessage::SetVolume(play_id, volume) => {
                    if let Some(sound) = self.mixer_state.iter_mut().find(|s| s.play_id == play_id)
                    {
                        sound.volume = volume;
                    }
                }
                AudioMessage::SetVolumeAll(sound_id, volume) => {
                    for sound in self
                        .mixer_state
                        .iter_mut()
                        .filter(|s| s.sound_id == sound_id)
                    {
                        sound.volume = volume;
                    }
                }
                AudioMessage::Delete(sound_id) => {
                    for i in (0..self.mixer_state.len()).rev() {
                        if self.mixer_state[i].sound_id == sound_id {
                            self.mixer_state.swap_remove(i);
                        }
                    }
                    self.sounds.remove(&sound_id);
                }
            }
        }

        // zeroize the buffer
        buffer.fill(0.0);

        // Note: Doing manual iteration so we can remove sounds that finished playing
        let mut i = 0;

        while let Some(sound) = self.mixer_state.get_mut(i) {
            let data = &sound.data;
            let end = if sound.looped { data.loop_range.end } else { data.samples.len() };
            let mut written = 0;
            while written < buffer.len() {
                let count = (end - sound.sample).min(buffer.len() - written);
                let samples = &data.samples[sound.sample..sound.sample + count];
                for (b, s) in buffer[written..].iter_mut().zip(samples) {
                    *b += s * sound.volume;
                }
                written += count;
                sound.sample += count;
                if sound.sample == end {
                    if !sound.looped { break; }
                    sound.sample = data.loop_range.start;
                }
            }

            if !sound.looped && sound.sample == end {
                self.mixer_state.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }
}

fn wav_loop(bytes: &[u8], sample_count: usize) -> Option<Range<usize>> {
    fn word(bytes: &[u8], offset: usize) -> Option<u32> {
        Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?))
    }

    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let riff_size = (word(bytes, 4)? as usize).min(bytes.len() - 8);
    let mut chunks = bytes.get(12..8 + riff_size)?;
    let mut rate = None;
    let mut points = None;
    while chunks.len() >= 8 {
        let size = word(chunks, 4)? as usize;
        let body = chunks[8..].get(..size)?;
        match &chunks[..4] {
            b"fmt " => rate = Some(word(body, 4)?),
            b"smpl" if word(body, 28)? > 0 && word(body, 40)? == 0 => {
                points = Some((word(body, 44)?, word(body, 48)?));
            }
            _ => {}
        }
        if rate.is_some() && points.is_some() { break; }
        chunks = chunks.get(8 + size + (size & 1)..)?;
    }
    let rate = u64::from(rate?);
    let (start, end) = points?;
    if rate == 0 || start > end { return None; }
    // smpl uses inclusive source frames. The mixer uses interleaved 44.1 kHz stereo samples.
    let index = |frame: u64| usize::try_from(frame * 44_100 / rate * 2).ok();
    let start = index(u64::from(start))?;
    let end = index(u64::from(end) + 1)?;
    if start < end && end <= sample_count { Some(start..end) } else { None }
}

/// Parse ogg/wav/etc and get  resampled to 44100, 2 channel data
pub fn load_samples_from_file(bytes: &[u8]) -> Result<Vec<f32>, ()> {
    let mut audio_stream = {
        let file = std::io::Cursor::new(bytes);
        audrey::Reader::new(file).map_err(|_| ())?
    };

    let description = audio_stream.description();
    let channels_count = description.channel_count();
    if !matches!(channels_count, 1 | 2) || description.sample_rate() == 0 {
        return Err(());
    }

    let capacity = match &audio_stream {
        audrey::Reader::Wav(reader) => reader.duration() as usize * 2,
        _ => 4096,
    };
    let mut frames: Vec<f32> = Vec::with_capacity(capacity);
    for sample in audio_stream.samples::<f32>() {
        let sample = sample.map_err(|_| ())?;
        frames.push(sample);
        if channels_count == 1 { frames.push(sample); }
    }
    if frames.is_empty() || frames.len() % 2 != 0 { return Err(()); }

    let sample_rate = description.sample_rate();

    // stupid nearest-neighbor resampler
    if sample_rate != 44100 {
        let mut new_length = ((44100 as f32 / sample_rate as f32) * frames.len() as f32) as usize;

        // `new_length` must be an even number
        new_length -= new_length % 2;
        if new_length == 0 { return Err(()); }

        let mut resampled = vec![0.0; new_length];

        for (n, sample) in resampled.chunks_exact_mut(2).enumerate() {
            let ix = 2 * ((n as f32 / new_length as f32) * frames.len() as f32) as usize;
            let ix = ix.min(frames.len() - 2);
            sample[0] = frames[ix];
            sample[1] = frames[ix + 1];
        }
        return Ok(resampled);
    }

    Ok(frames)
}
