use macroquad::prelude::*;

#[derive(PartialEq, Eq)]
pub(super) enum Screen {
    Scene(&'static str),
    Roles,
    Map(usize),
    Offline(usize),
    Battle,
}

#[derive(Clone, Copy)]
enum Effect { Fall, Split }

impl Effect {
    fn frames(self) -> f32 {
        match self {
            Self::Fall => 25.0,
            Self::Split => 50.0,
        }
    }

    fn offset(self, row: i32, frame: f32, incoming: bool) -> f32 {
        let time = if incoming { self.frames() - frame } else { frame };
        let (delay, direction) = match self {
            Self::Fall if incoming => ((479 - row + 31) / 32, -1),
            Self::Fall => (row / 32, 1),
            Self::Split => (row.min(480 - row) / 8, if row <= 240 { -1 } else { 1 }),
        };
        let n = (time - delay as f32).max(0.0);
        direction as f32 * n * (n + 1.0)
    }
}

#[derive(Default)]
pub(super) struct Transition {
    target: Option<RenderTarget>,
    effect: Option<Effect>,
    incoming: bool,
    retracting: bool,
    elapsed: f32,
}

impl Transition {
    pub(super) fn active(&self) -> bool { self.effect.is_some() }

    pub(super) fn update(&mut self, from: Screen, to: Screen, dt: f32, ready: bool) {
        if from != to && self.incoming && self.active() {
            self.retracting = true;
        }
        if from != to && self.target.is_some() && !self.active() {
            self.effect = Some(match (from, to) {
                (Screen::Map(_), Screen::Map(_)) |
                (Screen::Offline(_), Screen::Offline(_)) => Effect::Fall,
                _ => Effect::Split,
            });
            self.incoming = false;
            self.elapsed = 0.0;
            return;
        }
        let Some(effect) = self.effect else { return };
        let step = dt.min(0.05) * 60.0;
        if self.retracting {
            self.elapsed = (self.elapsed - step).max(0.0);
            if self.elapsed == 0.0 && ready { self.retracting = false; }
            return;
        }
        let end = effect.frames();
        self.elapsed = (self.elapsed + step).min(end);
        if self.elapsed >= end && ready {
            if self.incoming {
                self.effect = None;
            } else {
                self.incoming = true;
                self.elapsed = 0.0;
            }
        }
    }

    pub(super) fn draw(&mut self, draw_scene: impl FnOnce()) {
        let (w, h) = (screen_width(), screen_height());
        if w < 1.0 || h < 1.0 { return; }
        if !self.active() || (self.incoming && !self.retracting) {
            if self.target.as_ref().is_none_or(|t| t.texture.width() != w || t.texture.height() != h) {
                let target = render_target(w as u32, h as u32);
                target.texture.set_filter(FilterMode::Nearest);
                self.target = Some(target);
            }
            let mut camera = Camera2D::from_display_rect(Rect::new(0.0, 0.0, w, h));
            camera.zoom.y = camera.zoom.y.abs();
            camera.render_target = self.target.clone();
            set_camera(&camera);
            draw_scene();
            set_default_camera();
        }
        let Some(target) = &self.target else { return };
        let texture = &target.texture;
        clear_background(BLACK);
        let Some(effect) = self.effect else {
            draw_texture(texture, 0.0, 0.0, WHITE);
            return;
        };
        let edge = |row: i32, height: f32| (row as f32 * height / 480.0).round();
        for i in 0..480 {
            let row = if self.incoming { i } else { 479 - i };
            let y = edge(row, h) + (effect.offset(row, self.elapsed, self.incoming) * h / 480.0).round();
            let height = edge(row + 1, h) - edge(row, h);
            if height == 0.0 || y >= h || y + height <= 0.0 { continue; }
            let top = edge(row, texture.height());
            let bottom = edge(row + 1, texture.height());
            if top == bottom { continue; }
            draw_texture_ex(texture, 0.0, y, WHITE, DrawTextureParams {
                source: Some(Rect::new(0.0, top, texture.width(), bottom - top)),
                dest_size: Some(vec2(w, height)),
                ..Default::default()
            });
        }
    }
}
