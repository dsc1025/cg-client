use super::{Answer, Output, Response, combat::Run, failure_id};
use crate::scene::SceneManager;
use cg_pipe::{Combat, Order, Topic, Value, json};
use std::time::{Duration,Instant};
use tokio::sync::oneshot::{self, error::TryRecvError};

enum Stage {
    Ready,
    Entering,
    Fighting(oneshot::Receiver<Response>),
    Leaving,
}

pub(super) struct Series {
    character: String,
    encounters: u32,
    min_hp: u32,
    answer: Answer,
    stage: Stage,
    started: Instant,
    changed: Instant,
    failure: u64,
    location: Option<(i64,i64)>,
    results: Vec<Value>,
}

impl Series {
    pub(super) fn begin(character:String, encounters:u32, min_hp:u32, answer:Answer) -> Option<Self> {
        if character.is_empty() || !(1..=10).contains(&encounters) || min_hp==0 {
            let _ = answer.send(Err("expected character, 1-10 encounters and positive minimum HP"));
            return None;
        }
        let started = Instant::now();
        Some(Self {character,encounters,min_hp,answer,stage:Stage::Ready,started,changed:started,
            failure:failure_id(),location:None,results:Vec::new()})
    }

    pub(super) fn finish(self, reason:&str) {
        let _ = self.answer.send(Ok(Output::State(json!({
            "completed":reason=="series complete","reason":reason,"elapsed_ms":self.started.elapsed().as_millis(),
            "encounters":self.results,"requested":self.encounters
        }))));
    }

    pub(super) fn tick(mut self, scenes:&mut SceneManager, manual:bool) -> Option<Self> {
        let stop = if manual { "manual input" }
            else if self.answer.is_closed() { "disconnected" }
            else if self.started.elapsed() >= Duration::from_secs(45) { "series timeout" }
            else if failure_id()!=self.failure { "GM rejected" }
            else {
                match self.advance(scenes) {
                    Ok(()) => return Some(self),
                    Err(msg) => msg,
                }
            };
        if let Some(run) = scenes.combat().and_then(Option::take) { run.finish(stop); }
        self.finish(stop);
        None
    }

    fn advance(&mut self, scenes:&mut SceneManager) -> Result<(), &'static str> {
        let elapsed = self.changed.elapsed();
        match &mut self.stage {
            Stage::Ready => {
                if !scenes.automation_ready() { return Err("map not ready"); }
                let hp = scenes.gm_value(&self.character,None,"hp")?.ok_or("unknown HP")?;
                if hp <= 0 || (hp as u32) < self.min_hp { return Err("below minimum HP"); }
                let social = scenes.snapshot(Topic::Social)?;
                if social["joined"] != false || social["trade"].is_number() ||
                    social["party"].as_array().is_some_and(|v|v.iter().any(|member|!member.is_null())) {
                    return Err("requires solo character outside trade");
                }
                let map = scenes.snapshot(Topic::Map)?;
                let location = (map["group"].as_i64().ok_or("unknown group")?,
                    map["floor"].as_i64().ok_or("unknown floor")?);
                if self.location.is_some_and(|old|old!=location) { return Err("map changed"); }
                self.location = Some(location);
                scenes.gm(&self.character,"[battlein]")?;
                self.stage = Stage::Entering;
            }
            Stage::Entering => {
                if elapsed > Duration::from_secs(4) { return Err("encounter not confirmed"); }
                if scenes.screen_name() == "Map" { return Ok(()); }
                if scenes.screen_name() != "Battle" { return Err("scene changed"); }
                let slot = scenes.combat().ok_or("battle unavailable")?;
                let (tx,rx) = oneshot::channel();
                let mut run = Run::start(Combat { order:Order::Attack,target:None,rounds:20,
                    pet_tech:None,timeout_ms:45000 },tx).ok_or("invalid plan")?;
                run.return_to_map = true;
                *slot = Some(run);
                self.stage = Stage::Fighting(rx);
            }
            Stage::Fighting(rx) => {
                let report = match rx.try_recv() {
                    Err(TryRecvError::Empty) => return Ok(()),
                    Ok(Ok(Output::State(data))) => data,
                    _ => return Err("lost battle result"),
                };
                let ended = report["reason"]=="battle ended";
                let escaped = report["samples"].as_array().and_then(|s|s.last())
                    .is_some_and(|s|s["state"]["escaped"]==true);
                self.results.push(json!({"reason":report["reason"],"rounds":report["rounds_seen"],
                    "submitted":report["submitted"],"elapsed_ms":report["elapsed_ms"],"escaped":escaped}));
                if !ended || escaped { return Err("battle interrupted"); }
                self.stage = Stage::Leaving;
            }
            Stage::Leaving => {
                if elapsed > Duration::from_secs(5) { return Err("return to map not confirmed"); }
                if scenes.screen_name() != "Map" || !scenes.automation_ready() { return Ok(()); }
                let map = scenes.snapshot(Topic::Map)?;
                if map["stationary"] != true { return Ok(()); }
                let location = (map["group"].as_i64().ok_or("unknown group")?,
                    map["floor"].as_i64().ok_or("unknown floor")?);
                if self.location != Some(location) { return Err("map changed"); }
                let hp = scenes.gm_value(&self.character,None,"hp")?.ok_or("unknown HP")?;
                if hp<=0 { return Err("character defeated"); }
                if self.results.len()==self.encounters as usize { return Err("series complete"); }
                self.stage = Stage::Ready;
            }
        }
        self.changed = Instant::now();
        Ok(())
    }
}
