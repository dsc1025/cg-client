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
        }
    }

    pub fn draw_overlay(&mut self, delta: f32, scenes: &crate::scene::SceneManager) {
        self.sample_time += delta;
        self.frames += 1;
        if self.sample_time >= 0.5 {
            let fps = self.frames as f32 / self.sample_time;
            if self.show_stats {
                self.memory = scenes.memory_stats();
                self.stats = format!("{fps:.1} FPS");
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
