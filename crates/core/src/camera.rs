use crate::coords::{ScreenPoint, WorldPoint};

pub struct Camera {
    center: WorldPoint,
    zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: WorldPoint { x: 0.0, y: 0.0 },
            zoom: 1.0,
        }
    }
}

impl Camera {
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn focus(&mut self, target: WorldPoint) {
        self.center = target;
    }

    pub fn pan_pixels(&mut self, dx: f32, dy: f32) {
        self.center.x += dx / self.zoom;
        self.center.y += dy / self.zoom;
    }

    pub fn project(&self, point: WorldPoint, viewport_center: ScreenPoint) -> ScreenPoint {
        WorldPoint {
            x: (point.x - self.center.x) * self.zoom,
            y: (point.y - self.center.y) * self.zoom,
        }
        .to_screen(viewport_center)
    }

    pub fn unproject(&self, point: ScreenPoint, viewport_center: ScreenPoint) -> WorldPoint {
        let offset = point.to_world(viewport_center);
        WorldPoint {
            x: self.center.x + offset.x / self.zoom,
            y: self.center.y + offset.y / self.zoom,
        }
    }

    pub fn zoom_at(&mut self, cursor: ScreenPoint, viewport_center: ScreenPoint, factor: f32) {
        let zoom = (self.zoom * factor).clamp(0.5, 4.0);
        if zoom == self.zoom {
            return;
        }
        let anchor = self.unproject(cursor, viewport_center);
        self.zoom = zoom;
        let offset = cursor.to_world(viewport_center);
        self.center.x = anchor.x - offset.x / zoom;
        self.center.y = anchor.y - offset.y / zoom;
    }
}
