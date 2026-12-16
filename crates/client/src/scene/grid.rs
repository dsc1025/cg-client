mod preview;

use cg_core::camera::Camera;
use cg_core::coords::{ScreenPoint, TILE_HEIGHT, TILE_WIDTH, Tile};
use macroquad::prelude::*;

use crate::input::FrameInput;

const RANGE: std::ops::RangeInclusive<i32> = -4..=4;

pub(super) struct Grid {
    camera: Camera,
    cursor: ScreenPoint,
    selected: Option<Tile>,
    preview: Option<preview::Preview>,
}

fn viewport_center() -> ScreenPoint {
    ScreenPoint {
        x: screen_width() * 0.5,
        y: screen_height() * 0.5,
    }
}

fn cursor(input: &FrameInput) -> ScreenPoint {
    ScreenPoint {
        x: input.position.0,
        y: input.position.1,
    }
}

impl Grid {
    pub(super) fn new(input: &FrameInput) -> Self {
        Self {
            camera: Camera::default(),
            cursor: cursor(input),
            selected: None,
            preview: None,
        }
    }

    fn update_camera(&mut self, delta: f32, input: &FrameInput) {
        if input.keys_pressed.contains(&KeyCode::Home) {
            self.camera = Camera::default();
            return;
        }
        if input.keys_pressed.contains(&KeyCode::Space) {
            if let Some(tile) = self.selected {
                self.camera.focus(tile.center());
                return;
            }
        }

        let held = |a, b| (input.keys_down.contains(&a) || input.keys_down.contains(&b)) as u8;
        let direction = vec2(
            held(KeyCode::D, KeyCode::Right) as f32 - held(KeyCode::A, KeyCode::Left) as f32,
            held(KeyCode::S, KeyCode::Down) as f32 - held(KeyCode::W, KeyCode::Up) as f32,
        );
        let movement = direction.normalize_or_zero() * 480.0 * delta.min(0.1);
        self.camera.pan_pixels(movement.x, movement.y);
        if input.middle.down && !input.middle.pressed {
            self.camera.pan_pixels(-input.movement.0, -input.movement.1);
        }
        if input.wheel.1 != 0.0 {
            let factor = if input.wheel.1 > 0.0 { 1.25 } else { 0.8 };
            self.camera.zoom_at(self.cursor, viewport_center(), factor);
        }
    }

    pub(super) fn update(&mut self, delta: f32, input: &FrameInput) {
        self.cursor = cursor(input);
        self.update_camera(delta, input);
        if input.keys_pressed.contains(&KeyCode::F5) {
            self.preview = match self.preview {
                Some(_) => None,
                None => Some(preview::Preview::new()),
            };
        }
        if input.keys_pressed.contains(&KeyCode::F6) {
            if let Some(preview) = &mut self.preview {
                preview.translucent = !preview.translucent;
            }
        }
        if input.left.pressed {
            let tile = self.camera.unproject(self.cursor, viewport_center()).tile();
            if RANGE.contains(&tile.x) && RANGE.contains(&tile.y) {
                self.selected = Some(tile);
            }
        }
        if input.right.pressed {
            self.selected = None;
        }
    }

    pub(super) fn draw(&self) {
        clear_background(Color::from_rgba(20, 26, 36, 255));
        let viewport = viewport_center();
        let world = self.camera.unproject(self.cursor, viewport);
        let hover = world.tile();
        let zoom = self.camera.zoom();
        let w = vec2(TILE_WIDTH * 0.5 * zoom, 0.0);
        let h = vec2(0.0, TILE_HEIGHT * 0.5 * zoom);
        let size = (16.0 * zoom).clamp(10.0, 28.0) as u16;
        for y in RANGE {
            for x in RANGE {
                let tile = Tile { x, y };
                let center = self.camera.project(tile.center(), viewport);
                if center.x + w.x < 0.0 || center.x - w.x > viewport.x * 2.0
                    || center.y + h.y < 0.0 || center.y - h.y > viewport.y * 2.0
                {
                    continue;
                }
                let fill = if self.selected == Some(tile) {
                    GOLD
                } else if tile == hover {
                    SKYBLUE
                } else if x == 0 || y == 0 {
                    Color::from_rgba(49, 105, 113, 255)
                } else {
                    Color::from_rgba(41, 60, 79, 255)
                };
                let c = vec2(center.x, center.y);
                draw_triangle(c - w, c - h, c + w, fill);
                draw_triangle(c - w, c + w, c + h, fill);
                let corners = [c - w, c - h, c + w, c + h, c - w];
                for edge in corners.windows(2) {
                    draw_line(edge[0].x, edge[0].y, edge[1].x, edge[1].y, 1.0, DARKGRAY);
                }
                if x == 0 || y == 0 || tile == hover || self.selected == Some(tile) {
                    let label = format!("{x},{y}");
                    let width = measure_text(&label, None, size, 1.0).width;
                    let ink = if tile == hover || self.selected == Some(tile) { BLACK } else { WHITE };
                    crate::ui::aligned_text(&label, c.x - width * 0.5, c.y + size as f32 * 0.3, size as f32, ink);
                }
            }
        }
        if let Some(preview) = &self.preview {
            preview.draw(&self.camera, viewport, world);
        }
        let status = format!(
            "Screen ({:.0}, {:.0})    World ({:.0}, {:.0})    Tile ({}, {})    Zoom {:.0}%",
            self.cursor.x, self.cursor.y, world.x, world.y, hover.x, hover.y, zoom * 100.0
        );
        super::centered_text(&status, screen_height() - 46.0, 21, WHITE);
        super::centered_text(
            "WASD / Middle: pan    Wheel: zoom    Space: focus    Home: reset    F5: sprites    F6: alpha    F4: title",
            screen_height() - 20.0, 19, LIGHTGRAY,
        );
    }
}
