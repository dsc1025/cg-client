use std::time::{Duration, Instant};
use std::cell::RefCell;
use std::fmt::Write;

#[derive(Default)]
pub(crate) struct UpdateTrace {
    stages: Vec<(&'static str, Duration, u32)>,
    accounted: Duration,
    total: Duration,
    packets: u32,
    slowest_op: String,
    slowest_packet: Duration,
}

thread_local! {
    static CURRENT: RefCell<UpdateTrace> = RefCell::new(UpdateTrace::default());
    static MAP_OPENS: RefCell<String> = const { RefCell::new(String::new()) };
}

impl UpdateTrace {
    pub fn map_open(detail: std::fmt::Arguments<'_>) {
        MAP_OPENS.with_borrow_mut(|events| {
            let _ = write!(events, " | map_open_us=[{detail}]");
        });
    }

    pub fn begin() {
        CURRENT.with_borrow_mut(|trace| {
            trace.stages.clear();
            trace.accounted = Duration::ZERO;
            trace.packets = 0;
            trace.slowest_op.clear();
            trace.slowest_packet = Duration::ZERO;
        });
    }

    pub fn packet(line: &str, elapsed: Duration) {
        CURRENT.with_borrow_mut(|trace| {
            trace.packets += 1;
            if elapsed > trace.slowest_packet {
                let op = line.split(' ').next().unwrap_or_default();
                trace.slowest_op.clear();
                trace.slowest_op.push_str(if !op.is_empty() && op.len() <= 12 && op.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    op
                } else { "unknown" });
                trace.slowest_packet = elapsed;
            }
        });
    }

    pub fn keep_peak(&mut self, elapsed: Duration) {
        if elapsed <= self.total { return; }
        CURRENT.with_borrow_mut(|trace| {
            trace.total = elapsed;
            std::mem::swap(self, trace);
        });
    }

    pub fn append_peak(&mut self, line: &mut String) {
        MAP_OPENS.with_borrow_mut(|events| {
            line.push_str(events);
            events.clear();
        });
        if self.total.is_zero() { return; }
        let _ = write!(line, " | update_peak_us=[total={}", self.total.as_micros());
        for &(name, elapsed, count) in &self.stages {
            let _ = write!(line, " {name}={}", elapsed.as_micros());
            if count > 1 { let _ = write!(line, " {name}_count={count}"); }
        }
        let _ = write!(line, " other={} packets={}", self.total.saturating_sub(self.accounted).as_micros(), self.packets);
        if self.packets > 0 {
            let _ = write!(line, " slowest_op={} packet_inclusive_us={}", self.slowest_op, self.slowest_packet.as_micros());
        }
        line.push(']');
        self.total = Duration::ZERO;
    }
}

pub(crate) struct UpdateTimer {
    name: &'static str,
    start: Instant,
    before: Duration,
}

impl UpdateTimer {
    pub fn new(name: &'static str) -> Self {
        Self { name, start: Instant::now(), before: CURRENT.with_borrow(|trace| trace.accounted) }
    }

    pub fn next(&mut self, name: &'static str) {
        let now = Instant::now();
        CURRENT.with_borrow_mut(|trace| {
            // Nested timers have already recorded their part of this interval.
            let elapsed = (now - self.start).saturating_sub(trace.accounted - self.before);
            if let Some(stage) = trace.stages.iter_mut().find(|stage| stage.0 == self.name) {
                stage.1 += elapsed;
                stage.2 += 1;
            } else {
                trace.stages.push((self.name, elapsed, 1));
            }
            trace.accounted += elapsed;
            self.before = trace.accounted;
        });
        self.start = now;
        self.name = name;
    }
}

impl Drop for UpdateTimer {
    fn drop(&mut self) { self.next(""); }
}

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
