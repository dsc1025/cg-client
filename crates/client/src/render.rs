pub mod sprite;
pub mod texture;

use macroquad::prelude::*;

pub struct Renderer {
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
                self.stats = format!("{fps:.1} FPS");
                #[cfg(windows)]
                {
                    let current = process_time();
                    let usage = self.cpu_sample.zip(current).and_then(|((then, start), (now, end))| {
                        let elapsed = now.duration_since(then).as_secs_f64();
                        let cores = std::thread::available_parallelism().ok()?.get() as f64;
                        let seconds = end.checked_sub(start)? as f64 / 10_000_000.0;
                        (elapsed > 0.0).then(|| (100.0 * seconds / elapsed / cores).min(100.0))
                    });
                    self.cpu_sample = current;
                    match usage {
                        Some(percent) => self.stats.push_str(&format!("   CPU {percent:.1}%")),
                        None => self.stats.push_str("   CPU --"),
                    }
                }
                #[cfg(windows)]
                if let Some(bytes) = working_set_bytes() {
                    self.stats.push_str(&format!("   RAM {:.1} MiB", bytes as f64 / 1_048_576.0));
                }
                self.stats.push_str(&format!("   {:.0} x {:.0}", screen_width(), screen_height()));
                let header = measure_text(&self.stats, None, 20, 1.0).width;
                self.panel_width = self.memory.iter().map(|line| measure_text(line, None, 18, 1.0).width)
                    .fold(header, f32::max) + 24.0;
            }
            self.sample_time = 0.0;
            self.frames = 0;
        }

        if self.show_stats && !self.stats.is_empty() {
            draw_rectangle(8.0, 8.0, self.panel_width, 112.0, BLACK);
            crate::ui::aligned_text(&self.stats, 20.0, 34.0, 20.0, SKYBLUE);
            for (i, line) in self.memory.iter().enumerate() {
                crate::ui::aligned_text(line, 20.0, 59.0 + i as f32 * 23.0, 18.0, WHITE);
            }
        }
    }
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
fn working_set_bytes() -> Option<usize> {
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
    (ok != 0).then_some(counters.working_set)
}
