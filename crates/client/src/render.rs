pub mod sprite;
pub mod texture;

use macroquad::prelude::*;
use crate::ui::font::{FontAtlasStats, SIDE as FONT_SIDE};
use std::fmt::Write;
use std::time::{Duration, Instant};

struct PerfLog {
    update_peak: crate::timing::UpdateTrace,
    fonts: [FontAtlasStats; 2],
    textures: (u64, u64),
    animations: (usize, usize),
    since: Instant,
    frames: u32,
    panels: [bool; 5],
    slow: u32,
    worst: [Duration; 6],
    #[cfg(windows)]
    ram: Option<usize>,
    #[cfg(windows)]
    cpu: Option<(Instant, u64)>,
}

fn frame_detail(stages: [Duration; 6]) -> String {
    let total = stages.iter().sum::<Duration>().as_millis();
    let [update,audio,draw,ui,limit,present] = stages.map(|d| d.as_millis());
    format!("{total} ms   Update {update}   Audio {audio}   Draw {draw}   HUD {ui}   Limit {limit}   Present {present}")
}

impl PerfLog {
    fn new() -> Self {
        log::info!(target: "perf", "equipment_panel_text=true window_text=batched atlas_update=partial");
        Self {
            update_peak: Default::default(),
            fonts: Default::default(),
            textures: (0, 0),
            animations: (0, 0),
            since: Instant::now(), frames: 0, panels: [false; 5],
            slow: 0, worst: [Duration::ZERO; 6],
            #[cfg(windows)]
            ram: working_set_bytes().map(|v| v.0),
            #[cfg(windows)]
            cpu: process_time(),
        }
    }

    fn graphics(&mut self, scenes: &crate::scene::SceneManager, line: &mut String) {
        let (hits, loads, live, bytes) = scenes.animation_stats();
        let (last_hits, last_loads) = std::mem::replace(&mut self.animations, (hits, loads));
        let _ = write!(line, " | animation_hits={} animation_loads={} animation_live={live} animation_bytes={bytes} animation_hits_total={hits} animation_loads_total={loads}",
            hits.saturating_sub(last_hits), loads.saturating_sub(last_loads));
        let (w, h) = macroquad::miniquad::window::screen_size();
        let scale = macroquad::miniquad::window::dpi_scale();
        let _ = write!(line, " | window={:.0}x{:.0} framebuffer={w:.0}x{h:.0} dpi_scale={scale:.3}",
            screen_width(), screen_height());
        #[cfg(windows)]
        let _ = write!(line, " effective_dpi={:.0}", scale * 96.0);
        for (i, stats) in scenes.font_stats().into_iter().enumerate() {
            let name = ["main", "title"][i];
            let Some(font) = stats else {
                let fallback = if i == 0 { "default" } else { "shared_main" };
                let _ = write!(line, " | font_{name}={fallback}");
                continue;
            };
            let prev = std::mem::replace(&mut self.fonts[i], font);
            let _ = write!(line, " | font_{name}={FONT_SIDE}x{FONT_SIDE} pages={} rgba_bytes={} glyphs={} growths={} growths_total={} uploads={} upload_bytes={} uploads_total={} upload_bytes_total={}",
                font.pages, font.pages * FONT_SIDE * FONT_SIDE * 4, font.glyphs, font.growths - prev.growths, font.growths,
                font.uploads - prev.uploads, font.upload_bytes - prev.upload_bytes, font.uploads, font.upload_bytes);
            let partial = font.partial_uploads - prev.partial_uploads;
            let partial_bytes = font.partial_bytes - prev.partial_bytes;
            let full = font.uploads - prev.uploads - partial;
            let full_bytes = font.upload_bytes - prev.upload_bytes - partial_bytes;
            let _ = write!(line, " full_uploads={full} full_bytes={full_bytes} partial_uploads={partial} partial_bytes={partial_bytes} partial_uploads_total={} partial_bytes_total={}",
                font.partial_uploads, font.partial_bytes);
        }
        let (count, bytes) = texture::upload_totals();
        let _ = write!(line, " | Texture2D uploads={} upload_bytes={} uploads_total={count} upload_bytes_total={bytes}",
            count - self.textures.0, bytes - self.textures.1);
        self.textures = (count, bytes);
    }

    fn record(&mut self, stages: [Duration; 6], total: Duration, scenes: &crate::scene::SceneManager) {
        self.frames += 1;
        if total.as_millis() >= 100 {
            self.slow += 1;
            if total > self.worst.iter().sum::<Duration>() { self.worst = stages; }
        }
        let panels = scenes.perf_panels();
        let now = Instant::now();
        let elapsed = (now - self.since).as_secs_f64();
        if panels == self.panels && elapsed < 1.0 { return; }

        let mut detail = String::new();
        if panels != self.panels {
            for (i, name) in ["world", "B/bag", "V/gear", "P/pets", "pet_gear"].iter().enumerate() {
                if panels[i] != self.panels[i] {
                    detail.push_str(&format!(" {name}={}", if panels[i] { "open" } else { "close" }));
                }
            }
            detail.push_str(&format!(" frame=[{}]", frame_detail(stages)));
            self.panels = panels;
        }
        if self.slow > 0 {
            detail.push_str(&format!(" slow_count={} worst=[{}]", self.slow, frame_detail(self.worst)));
        }
        #[cfg(windows)]
        {
            if let Some(cpu) = cpu_usage(&mut self.cpu) {
                detail.push_str(&format!(" CPU={cpu:.1}%"));
            }
            if let Some((ram, peak)) = working_set_bytes() {
                let mib = 1_048_576.0;
                detail.push_str(&format!(" RAM={:.1}MiB peak={:.1}MiB", ram as f64/mib, peak as f64/mib));
                if let Some(last) = self.ram.replace(ram) {
                    detail.push_str(&format!(" sample_delta={:+.1}MiB", (ram as f64-last as f64)/mib));
                }
            }
        }
        let [icons, load, upload] = crate::scene::take_icon_timings();
        let [cache, audio, map] = scenes.memory_stats();
        let mut graphics = String::new();
        self.graphics(scenes, &mut graphics);
        self.update_peak.append_peak(&mut graphics);
        let fps = self.frames as f64 / elapsed.max(f64::EPSILON);
        log::info!(target: "perf", "interval={elapsed:.3}s FPS={fps:.1}{detail} icons_loaded={icons} load_us={load} upload_us={upload} | {cache} | {audio} | {map}{graphics}");
        self.since = now;
        self.frames = 0;
        self.slow = 0;
        self.worst = [Duration::ZERO; 6];
    }
}

pub struct Renderer {
    perf: PerfLog,
    pub(crate) show_stats: bool,
    sample_time: f32,
    frames: u32,
    stats: String,
    memory: [String; 3],
    panel_width: f32,
    #[cfg(windows)]
    cpu_sample: Option<(std::time::Instant, u64)>,
}

impl Renderer {
    pub fn new(show_stats: bool) -> Self {
        Self {
            perf: PerfLog::new(),
            show_stats,
            sample_time: 0.0,
            frames: 0,
            stats: String::new(),
            memory: Default::default(),
            panel_width: 0.0,
            #[cfg(windows)]
            cpu_sample: None,
        }
    }

    pub(crate) fn record_update(&mut self, elapsed: Duration) {
        self.perf.update_peak.keep_peak(elapsed);
    }

    pub(crate) fn log_final_graphics(&mut self, scenes: &crate::scene::SceneManager) {
        let mut graphics = String::new();
        self.perf.graphics(scenes, &mut graphics);
        self.perf.update_peak.append_peak(&mut graphics);
        log::info!(target: "perf", "final_graphics{graphics}");
    }

    pub fn record_frame(&mut self, stages: [Duration;6], scenes: &crate::scene::SceneManager) {
        let duration = stages.iter().sum::<Duration>();
        self.perf.record(stages, duration, scenes);
    }

    pub fn draw_overlay(&mut self, delta: f32, scenes: &crate::scene::SceneManager) {
        #[cfg(windows)]
        if !self.show_stats {
            self.cpu_sample = None;
        } else if self.cpu_sample.is_none() && self.sample_time == 0.0 {
            self.cpu_sample = process_time();
        }
        self.sample_time += delta;
        self.frames += 1;
        if self.sample_time >= 0.5 {
            let fps = self.frames as f32 / self.sample_time;
            if self.show_stats {
                self.memory = scenes.memory_stats();
                let (_, _, live, bytes) = scenes.animation_stats();
                let _ = write!(self.memory[2], "   Anim {live} ({:.1} KiB)", bytes as f64 / 1024.0);
                self.stats = format!("{fps:.1} FPS");
                #[cfg(windows)]
                {
                    match cpu_usage(&mut self.cpu_sample) {
                        Some(percent) => self.stats.push_str(&format!("   CPU {percent:.1}%")),
                        None => self.stats.push_str("   CPU --"),
                    }
                }
                #[cfg(windows)]
                if let Some((bytes, _)) = working_set_bytes() {
                    self.stats.push_str(&format!("   RAM {:.1} MiB", bytes as f64 / 1_048_576.0));
                }
                self.stats.push_str(&format!("   {:.0} x {:.0}", screen_width(), screen_height()));
                let header = crate::ui::text_width(&self.stats, 20);
                self.panel_width = self.memory.iter().map(|line| crate::ui::text_width(line, 18))
                    .fold(header, f32::max) + 24.0;
            }
            self.sample_time = 0.0;
            self.frames = 0;
        }

        if self.show_stats && !self.stats.is_empty() {
            let y = if scenes.in_world() { 71.0 } else { 8.0 };
            draw_rectangle(8.0, y, self.panel_width, 112.0, BLACK);
            crate::ui::aligned_text(&self.stats, 20.0, y+26.0, 20.0, SKYBLUE);
            for (i, line) in self.memory.iter().enumerate() {
                crate::ui::aligned_text(line, 20.0, y+51.0 + i as f32 * 23.0, 18.0, WHITE);
            }
        }
    }
}

#[cfg(windows)]
fn cpu_usage(sample: &mut Option<(Instant, u64)>) -> Option<f64> {
    let current = process_time();
    let previous = std::mem::replace(sample, current);
    let ((then, start), (now, end)) = previous.zip(current)?;
    let elapsed = now.duration_since(then).as_secs_f64();
    let cores = std::thread::available_parallelism().ok()?.get() as f64;
    let seconds = end.checked_sub(start)? as f64 / 10_000_000.0;
    (elapsed > 0.0).then(|| (100.0 * seconds / elapsed / cores).min(100.0))
}

#[cfg(windows)]
fn process_time() -> Option<(std::time::Instant, u64)> {
    type FileTime = [u32; 2];
    #[link(name = "Kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetProcessTimes(process: *mut std::ffi::c_void, created: *mut FileTime, exited: *mut FileTime,
                           kernel: *mut FileTime, user: *mut FileTime) -> i32;
    }
    let [mut created, mut exited, mut kernel, mut user] = [[0; 2]; 4];
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    let ticks = |[lo, hi]: FileTime| (u64::from(hi) << 32) | u64::from(lo);
    (ok != 0).then(|| (std::time::Instant::now(), ticks(kernel) + ticks(user)))
}

#[cfg(windows)]
fn working_set_bytes() -> Option<(usize, usize)> {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        pool_and_pagefile: [usize; 6],
    }

    #[link(name = "Kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
    }
    #[link(name = "Psapi")]
    unsafe extern "system" {
        fn GetProcessMemoryInfo(process: *mut c_void, counters: *mut ProcessMemoryCounters, size: u32) -> i32;
    }

    let size = std::mem::size_of::<ProcessMemoryCounters>() as u32;
    let mut counters = ProcessMemoryCounters { size, ..Default::default() };
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then_some((counters.working_set, counters.peak_working_set))
}
