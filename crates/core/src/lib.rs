pub mod camera;
pub mod coords;
pub mod movement;
pub mod resources;

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ready,
    Running,
    Stopped,
}

pub struct Client {
    state: State,
    elapsed: Duration,
}

impl Default for Client {
    fn default() -> Self {
        Self {
            state: State::Ready,
            elapsed: Duration::ZERO,
        }
    }
}

impl Client {
    pub fn state(&self) -> State {
        self.state
    }

    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    pub fn start(&mut self) {
        if self.state == State::Ready {
            self.state = State::Running;
        }
    }

    pub fn update(&mut self, delta: Duration) {
        if self.state == State::Running {
            self.elapsed = self.elapsed.saturating_add(delta);
        }
    }

    pub fn stop(&mut self) {
        self.state = State::Stopped;
    }
}
