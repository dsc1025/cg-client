pub const TILE_WIDTH: f32 = 64.0;
pub const TILE_HEIGHT: f32 = 48.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tile {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy)]
pub struct WorldPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy)]
pub struct ScreenPoint {
    pub x: f32,
    pub y: f32,
}

impl Tile {
    pub fn center(self) -> WorldPoint {
        let x = self.x as f32;
        let y = self.y as f32;
        WorldPoint {
            x: (x + y) * (TILE_WIDTH * 0.5),
            y: (y - x) * (TILE_HEIGHT * 0.5),
        }
    }
}

impl WorldPoint {
    pub fn tile(self) -> Tile {
        let u = self.x / TILE_WIDTH;
        let v = self.y / TILE_HEIGHT;
        Tile {
            x: (u - v + 0.5).floor() as i32,
            y: (u + v + 0.5).floor() as i32,
        }
    }

    pub fn to_screen(self, origin: ScreenPoint) -> ScreenPoint {
        ScreenPoint {
            x: origin.x + self.x,
            y: origin.y + self.y,
        }
    }
}

impl ScreenPoint {
    pub fn to_world(self, origin: ScreenPoint) -> WorldPoint {
        WorldPoint {
            x: self.x - origin.x,
            y: self.y - origin.y,
        }
    }
}
