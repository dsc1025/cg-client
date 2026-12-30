use super::{Answer, Output};
use crate::scene::SceneManager;
use cg_pipe::{Topic, Value, json};
use std::time::{Duration, Instant};

pub(super) struct Wait {
    answer: Option<Answer>,
    topic: Topic,
    pointer: String,
    equals: Value,
    start: Instant,
    limit: Duration,
    checks: u32,
    revision: u64,
    next: Instant,
}

impl Wait {
    pub(super) fn new(topic:Topic, pointer:String, equals:Value, ms:u32, answer:Answer) -> Self {
        Self { answer:Some(answer), topic, pointer, equals, start:Instant::now(),
            limit:Duration::from_millis(ms.clamp(100,20000).into()), checks:0, revision:0, next:Instant::now() }
    }

    pub(super) fn pending(&mut self, scenes:&SceneManager, frame:u64) -> bool {
        if self.answer.as_ref().is_none_or(|a|a.is_closed()) { return false; }
        let elapsed = self.start.elapsed();
        let result = if elapsed >= self.limit {
            Err("condition timed out")
        } else {
            let revision = super::revision();
            if revision == self.revision && Instant::now() < self.next { return true; }
            self.revision = revision;
            self.next = Instant::now() + Duration::from_millis(40);
            self.checks += 1;
            match scenes.snapshot(self.topic) {
                Ok(value) if value.pointer(&self.pointer) == Some(&self.equals) =>
                    Ok(Output::State(json!({"frame":frame,"scene":scenes.screen_name(),"value":value,
                        "elapsed_ms":elapsed.as_millis(),"checks":self.checks}))),
                Ok(_) => return true,
                Err(error) => Err(error),
            }
        };
        if let Some(answer) = self.answer.take() { let _ = answer.send(result); }
        false
    }
}
