pub mod sprite;
pub mod texture;

use macroquad::prelude::*;
use crate::input::{ButtonState, FrameInput};

pub struct Renderer {
    show_stats: bool,
    sample_time: f32,
    frames: u32,
    stats: String,
}

impl Renderer {
    pub fn new(show_stats: bool) -> Self {
        Self {
            show_stats,
            sample_time: 0.0,
            frames: 0,
            stats: String::new(),
        }
    }

    pub fn toggle_stats(&mut self) {
        self.show_stats = !self.show_stats;
    }

    pub fn draw_overlay(&mut self, delta: f32, input: &FrameInput) {
        self.sample_time += delta;
        self.frames += 1;
        if self.sample_time >= 0.5 {
            let fps = self.frames as f32 / self.sample_time;
            self.stats = format!("{fps:.1} FPS   {:.2} ms/frame", 1000.0 / fps);
            self.sample_time = 0.0;
            self.frames = 0;
        }

        if self.show_stats {
            let size = format!("{:.0} x {:.0}", screen_width(), screen_height());
            crate::ui::aligned_text(&self.stats, 16.0, 28.0, 22.0, WHITE);
            crate::ui::aligned_text(&size, 16.0, 52.0, 22.0, LIGHTGRAY);
            draw_input(input);
        }
    }
}

fn draw_input(input: &FrameInput) {
    let keys = format!(
        "Keys: {} down   {} pressed   {} released",
        input.keys_down.len(),
        input.keys_pressed.len(),
        input.keys_released.len()
    );
    let (x, y) = input.position;
    let (dx, dy) = input.movement;
    let (wx, wy) = input.wheel;
    let mouse = format!("Mouse: {x:.0}, {y:.0}   Move: {dx:.0}, {dy:.0}   Wheel: {wx}, {wy}");
    crate::ui::aligned_text(&keys, 16.0, 76.0, 22.0, LIGHTGRAY);
    crate::ui::aligned_text(&mouse, 16.0, 100.0, 22.0, LIGHTGRAY);

    for (label, x, button) in [
        ("Left", 16.0, &input.left),
        ("Middle", 88.0, &input.middle),
        ("Right", 176.0, &input.right),
    ] {
        crate::ui::aligned_text(label, x, 124.0, 22.0, button_color(button));
    }
}

fn button_color(button: &ButtonState) -> Color {
    if button.released {
        ORANGE
    } else if button.pressed {
        WHITE
    } else if button.down {
        GREEN
    } else {
        GRAY
    }
}
