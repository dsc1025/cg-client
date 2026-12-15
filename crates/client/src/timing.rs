use std::time::{Duration, Instant};

pub struct FrameLimiter {
    interval: Duration,
    deadline: Instant,
}

impl FrameLimiter {
    pub fn new(target_fps: u32) -> Self {
        Self {
            interval: Duration::from_secs(1) / target_fps,
            deadline: Instant::now(),
        }
    }

    pub fn wait(&mut self) {
        self.deadline += self.interval;
        let now = Instant::now();
        if now < self.deadline {
            std::thread::sleep(self.deadline - now);
        } else if now - self.deadline >= self.interval {
            self.deadline = now;
        }
    }
}
