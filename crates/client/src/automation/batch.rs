use super::Answer;
use crate::scene::SceneManager;
use cg_pipe::json;
use std::time::{Duration, Instant};

struct Check {
    line: String,
    field: &'static str,
    slot: Option<i32>,
    expected: i32,
}

impl Check {
    fn parse(line: String) -> Option<Self> {
        let name = cg_pipe::gm::validated(&line)?;
        let mut args = line[1..line.len()-1].split_whitespace().skip(1);
        let (field,slot) = match name {
            "level" => ("level",None),
            "hp" => ("hp",None),
            "fp" => ("mp",None),
            "gold" => ("gold",None),
            "lvup" => ("points",None),
            "setskill" => ("id",Some(args.next()?.parse().ok()?)),
            "setskilllv" => ("level",Some(args.next()?.parse().ok()?)),
            "setskillexp" => ("exp",Some(args.next()?.parse().ok()?)),
            _ => return None,
        };
        let expected = args.next()?.parse().ok()?;
        Some(Self { line, field, slot, expected })
    }

    fn matches(&self, scenes:&SceneManager, character:&str, before:bool) -> Result<bool,&'static str> {
        let Some(value) = scenes.gm_value(character,self.slot,self.field)? else {
            return if self.field == "id" { Ok(false) } else { Err("missing state") };
        };
        if before && self.field=="id" && value!=self.expected { return Err("occupied skill slot"); }
        Ok(value == self.expected)
    }
}

pub(super) struct Batch {
    answer: Answer,
    character: String,
    checks: Vec<Check>,
    index: usize,
    skipped: Vec<usize>,
    start: Instant,
    sent: Option<Instant>,
    next: Instant,
    failure: u64,
}

impl Batch {
    pub(super) fn begin(lines: Vec<String>, character: String, answer: Answer) -> Option<Self> {
        let checks = lines.into_iter().map(Check::parse).collect::<Option<Vec<_>>>();
        let Some(checks) = checks.filter(|v| (1..=20).contains(&v.len())) else {
            let _ = answer.send(Err("invalid batch size or unsupported batch command"));
            return None;
        };
        let start = Instant::now();
        Some(Self { answer, character, checks, index:0, skipped:Vec::new(), start,
            sent:None, next:start, failure:super::failure_id() })
    }

    pub(super) fn stop(self, reason: &str) {
        let _ = self.answer.send(Ok(super::Output::State(json!({
            "completed":false,"stopped_at":self.index+1,"reason":reason,
            "queued_current":self.sent.is_some(),"skipped":self.skipped,"elapsed_ms":self.start.elapsed().as_millis()
        }))));
    }

    pub(super) fn tick(mut self, scenes: &SceneManager) -> Option<Self> {
        if self.answer.is_closed() { return None; }
        match self.advance(scenes) {
            Err(reason) => self.stop(reason),
            Ok(false) => return Some(self),
            Ok(true) => {
                let _ = self.answer.send(Ok(super::Output::State(json!({
                    "completed":true,"verified":self.index,"skipped":self.skipped,"elapsed_ms":self.start.elapsed().as_millis()
                }))));
            }
        }
        None
    }

    fn advance(&mut self, scenes: &SceneManager) -> Result<bool,&'static str> {
        let now = Instant::now();
        if now < self.next { return Ok(false); }
        if self.start.elapsed() > Duration::from_secs(10) { return Err("batch deadline"); }
        if self.failure != super::failure_id() { return Err("server rejected GM command"); }
        let check = &self.checks[self.index];
        if check.matches(scenes,&self.character,self.sent.is_none())? {
            if self.sent.is_none() { self.skipped.push(self.index+1); }
            self.index += 1;
            self.sent = None;
            self.next = now;
            return Ok(self.index == self.checks.len());
        }
        if let Some(sent) = self.sent {
            if sent.elapsed() >= Duration::from_secs(2) { return Err("unconfirmed result"); }
        } else {
            scenes.gm(&self.character,&check.line)?;
            self.sent = Some(now);
        }
        self.next = now + Duration::from_millis(16);
        Ok(false)
    }
}
