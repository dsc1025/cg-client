use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use crate::coords::{Tile, WorldPoint};
use crate::resources::map::Map;

pub const DIRECTIONS: [(i32, i32); 8] = [
    (0, -1), (1, -1), (1, 0), (1, 1),
    (0, 1), (-1, 1), (-1, 0), (-1, -1),
];

fn distance(a: Tile, b: Tile) -> u32 {
    let dx = a.x.abs_diff(b.x);
    let dy = a.y.abs_diff(b.y);
    10 * dx.max(dy) + 4 * dx.min(dy)
}

fn route(map: &Map, start: Tile, goals: &[Tile], blocked: &[Tile]) -> Option<VecDeque<Tile>> {
    if goals.is_empty() { return None; }
    let estimate = |tile| goals.iter().map(|&goal| distance(tile, goal)).min().unwrap_or(0);
    let first = map.index(start)?;
    let mut costs = vec![u32::MAX; map.cells.len()];
    let mut previous = vec![0; map.cells.len()];
    let mut open = BinaryHeap::new();
    costs[first] = 0;
    open.push(Reverse((estimate(start), 0, first)));
    while let Some(Reverse((_, cost, index))) = open.pop() {
        if cost != costs[index] { continue; }
        let here = map.tile(index);
        if goals.contains(&here) {
            let mut path = VecDeque::new();
            let mut i = index;
            while i != first {
                path.push_front(map.tile(i));
                i = previous[i];
            }
            return Some(path);
        }
        for (dx, dy) in DIRECTIONS {
            let next = Tile { x: here.x + dx, y: here.y + dy };
            let Some(i) = map.index(next) else { continue };
            let cell = &map.cells[i];
            if !cell.walkable || (cell.exit && !goals.contains(&next)) || blocked.contains(&next) { continue; }
            let diagonal = dx != 0 && dy != 0;
            if diagonal && (!map.walkable(Tile { x: next.x, y: here.y })
                || !map.walkable(Tile { x: here.x, y: next.y })) {
                continue;
            }
            let candidate = cost + if diagonal { 14 } else { 10 };
            if candidate < costs[i] {
                costs[i] = candidate;
                previous[i] = index;
                open.push(Reverse((candidate + estimate(next), candidate, i)));
            }
        }
    }
    None
}

pub struct Walker {
    pub tile: Tile,
    pub direction: u16,
    path: VecDeque<Tile>,
    progress: f32,
}

impl Walker {
    pub fn new(tile: Tile) -> Self {
        Self { tile, direction: 4, path: VecDeque::new(), progress: 0.0 }
    }

    pub fn destination(&self) -> Option<Tile> {
        self.path.back().copied()
    }

    pub fn remaining_path(&self) -> impl Iterator<Item = Tile> + '_ {
        self.path.iter().copied()
    }

    pub fn next_tile(&self) -> Option<Tile> {
        self.path.front().copied()
    }

    pub fn sync_step(&mut self, tile: Tile) {
        let from = self.destination().unwrap_or(self.tile);
        if from == tile { return; }
        if from.x.abs_diff(tile.x).max(from.y.abs_diff(tile.y)) == 1 && self.path.len() < 8 {
            self.path.push_back(tile);
        } else {
            *self = Self::new(tile);
        }
    }

    pub fn update_remote(&mut self, dt: f32, interval: f32) {
        let catch_up = 1.0 + self.path.len().saturating_sub(2) as f32 * 0.15;
        self.advance(dt.min(0.1) * catch_up / interval, false);
    }

    pub fn go(&mut self, map: &Map, goal: Tile) -> bool {
        map.walkable(goal) && self.go_to_any(map, &[goal], &[])
    }

    pub fn go_to_any(&mut self, map: &Map, goals: &[Tile], blocked: &[Tile]) -> bool {
        let start = if self.progress > 0.0 { self.path.front().copied().unwrap_or(self.tile) } else { self.tile };
        if self.progress > 0.0 && map.cell(start).is_some_and(|c| c.exit) { return false; }
        let Some(mut path) = route(map, start, goals, blocked) else { return false };
        if self.progress > 0.0 {
            path.push_front(start);
        }
        self.path = path;
        true
    }

    pub fn stop(&mut self) {
        self.path.truncate(if self.progress > 0.0 { 1 } else { 0 });
    }

    pub fn position(&self) -> WorldPoint {
        let from = self.tile.center();
        let Some(next) = self.path.front() else { return from };
        let to = next.center();
        WorldPoint {
            x: from.x + (to.x - from.x) * self.progress,
            y: from.y + (to.y - from.y) * self.progress,
        }
    }

    pub fn update(&mut self, dt: f32) -> bool {
        self.advance(dt.min(0.1) * 5.0, false)
    }

    pub fn update_online(&mut self, dt: f32, interval: f32) -> bool {
        self.advance(dt.min(0.1) / interval, true)
    }

    fn advance(&mut self, mut remaining: f32, single_step: bool) -> bool {
        while let Some(next) = self.path.front().copied() {
            let delta = (next.x - self.tile.x, next.y - self.tile.y);
            self.direction = DIRECTIONS.iter().position(|d| *d == delta).unwrap_or(4) as u16;
            let length = if delta.0 != 0 && delta.1 != 0 { std::f32::consts::SQRT_2 } else { 1.0 };
            let left = (1.0 - self.progress) * length;
            if remaining < left {
                self.progress += remaining / length;
                return false;
            }
            remaining -= left;
            self.progress = 0.0;
            self.tile = next;
            self.path.pop_front();
            if self.path.is_empty() { return true; }
            if single_step { break; }
        }
        false
    }
}
