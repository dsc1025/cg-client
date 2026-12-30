use super::{Answer, Output};
use cg_pipe::{Combat, Order, Value, json};
use std::time::{Duration,Instant};

pub(crate) struct Run {
    answer: Option<Answer>,
    pub plan: Combat,
    pub turn: Option<u32>,
    pub rounds: usize,
    pub clicks: u32,
    pub target: Option<usize>,
    pub pressed: bool,
    pub last_action: Option<&'static str>,
    pub in_progress: bool,
    pub action_started: Instant,
    pub return_to_map: bool,
    start: Instant,
    first_input: Option<Duration>,
    submissions: u32,
    samples: Vec<Value>,
}

impl Run {
    pub(super) fn start(plan:Combat, answer:Answer) -> Option<Self> {
        let valid = match &plan.order {
            Order::Skill {id,levels,..} => *id >= 0 && !levels.is_empty() &&
                (levels.len()==1 || levels.len()==plan.rounds as usize) &&
                levels.iter().all(|n|(1..=10).contains(n)),
            Order::Pet(id) => *id >= 0 && plan.rounds == 0,
            Order::Escape => plan.rounds == 0,
            _ => true,
        };
        if !valid || plan.target.is_some_and(|i|i>=20) || plan.rounds>20 {
            let _ = answer.send(Err("invalid battle plan"));
            return None;
        }
        Some(Self { answer:Some(answer),plan,turn:None,rounds:0,clicks:0,target:None,
            in_progress:false,action_started:Instant::now(),return_to_map:false,
            pressed:false,last_action:None,start:Instant::now(),first_input:None,
            submissions:0,samples:Vec::new() })
    }

    pub(crate) fn expired(&self) -> bool {
        self.answer.as_ref().is_none_or(|a|a.is_closed()) ||
            self.start.elapsed() >= Duration::from_millis(self.plan.timeout_ms.clamp(500,45000).into())
    }

    pub fn observe(&mut self, value:Value) {
        self.samples.push(json!({"ms":self.start.elapsed().as_millis(),"state":value}));
    }

    pub fn pressed(&mut self) {
        self.pressed = true;
        self.clicks += 1;
        self.first_input.get_or_insert(self.start.elapsed());
    }

    pub fn submitted(&mut self) -> bool {
        self.submissions += 1;
        self.in_progress = false;
        let level = match &self.plan.order {
            Order::Skill {levels,..} if self.last_action == Some("player") ||
                (self.last_action == Some("second") && self.plan.rounds == 0) =>
                    levels.get(if levels.len()==1 {0} else {self.rounds-1}).copied(),
            _ => None,
        };
        self.samples.push(json!({"ms":self.start.elapsed().as_millis(),"turn":self.turn,
            "submitted":self.last_action,"target":self.target,"level":level,
            "action_ms":self.action_started.elapsed().as_millis()}));
        self.target = None;
        self.plan.rounds == 0
    }

    pub fn finish(mut self, reason:&str) {
        if let Some(answer) = self.answer.take() {
            let _ = answer.send(Ok(Output::State(json!({
                "completed":matches!(reason,"submitted"|"round limit") ||
                    (reason=="battle ended" && self.plan.rounds>0 && self.rounds==self.plan.rounds as usize &&
                        !self.in_progress && self.submissions>0),"reason":reason,
                "rounds_seen":self.rounds,"submitted":self.submissions,"clicks":self.clicks,
                "first_input_ms":self.first_input.map(|v|v.as_millis()),
                "elapsed_ms":self.start.elapsed().as_millis(),"samples":self.samples
            }))));
        }
    }
}
