use super::Answer;
use crate::input::{ButtonState, FrameInput};
use cg_pipe::{Button, Step};
use macroquad::prelude::{KeyCode, MouseButton, screen_height, screen_width};
use std::cell::Cell;
use std::collections::VecDeque;
use std::time::Instant;

type Point = (f32, f32);

thread_local! {
    static POINTER: Cell<Option<(Point, bool)>> = const { Cell::new(None) };
}

pub(crate) fn mouse_position() -> Point {
    POINTER.get().map(|p| p.0).unwrap_or_else(macroquad::input::mouse_position)
}

pub(crate) fn is_mouse_button_down(button: MouseButton) -> bool {
    if button == MouseButton::Left {
        if let Some((_, left)) = POINTER.get() { return left; }
    }
    macroquad::input::is_mouse_button_down(button)
}

fn key(name: &str) -> Option<KeyCode> {
    use KeyCode::*;
    const KEYS: &[KeyCode] = &[
        A,B,C,D,E,F,G,H,I,J,K,L,M,N,O,P,Q,R,S,T,U,V,W,X,Y,Z,
        Key0,Key1,Key2,Key3,Key4,Key5,Key6,Key7,Key8,Key9,
        F1,F2,F3,F4,F5,F6,F7,F8,F9,F10,F11,F12,
        LeftControl,RightControl,LeftShift,RightShift,LeftAlt,RightAlt,
        Enter,Space,Tab,Escape,Backspace,Delete,Insert,Home,End,PageUp,PageDown,
        Left,Right,Up,Down,Comma,Period,Minus,Equal,Slash,
    ];
    KEYS.iter().copied().find(|k| format!("{k:?}").eq_ignore_ascii_case(name))
}

enum Action {
    Pointer(Point, Point, Button),
    Move(Point),
    Scroll(Point, i32),
    Keys(Vec<KeyCode>),
    Text(String),
    Wait,
}

struct Timed {
    action: Action,
    ms: u32,
}

fn validate(steps: Vec<Step>) -> Result<VecDeque<Timed>, &'static str> {
    if steps.is_empty() || steps.len() > 32 { return Err("expected 1 to 32 steps"); }
    let point = |x: u32, y: u32| {
        let p = (x as f32, y as f32);
        (p.0 < screen_width() && p.1 < screen_height()).then_some(p).ok_or("outside window")
    };
    let mut total = 0u32;
    let mut actions = VecDeque::new();
    for step in steps {
        let (action, ms) = match step {
            Step::Move { x, y } => (Action::Move(point(x,y)?), 0),
            Step::Click { x, y, button, hold_ms } => {
                let pos = point(x,y)?;
                (Action::Pointer(pos,pos,button), hold_ms.unwrap_or(0))
            }
            Step::Drag { x, y, to_x, to_y, button, duration_ms } => {
                (Action::Pointer(point(x,y)?,point(to_x,to_y)?,button), duration_ms.max(1))
            }
            Step::Scroll { x, y, delta } => {
                if !(-1200..=1200).contains(&delta) { return Err("invalid wheel delta"); }
                (Action::Scroll(point(x,y)?, delta), 0)
            }
            Step::Keys { keys, hold_ms } => {
                if keys.is_empty() || keys.len() > 6 { return Err("expected 1 to 6 keys"); }
                let codes = keys.iter().map(|k| key(k).ok_or("unknown key")).collect::<Result<Vec<_>, _>>()?;
                (Action::Keys(codes), hold_ms.unwrap_or(0))
            }
            Step::Text { text } => {
                if text.chars().count() > 256 || text.chars().any(char::is_control) {
                    return Err("invalid input text");
                }
                (Action::Text(text), 0)
            }
            Step::Wait { duration_ms } => (Action::Wait, duration_ms),
        };
        total = total.saturating_add(ms);
        if total > 8000 { return Err("sequence exceeds 8000 ms"); }
        actions.push_back(Timed { action, ms });
    }
    Ok(actions)
}

struct Sequence {
    answer: Answer,
    steps: VecDeque<Timed>,
    started: Option<Instant>,
    size: Point,
}

#[derive(Default)]
pub(super) struct Controls {
    active: Option<Sequence>,
    physical: Option<Point>,
}

impl Controls {
    pub(super) fn busy(&self) -> bool { self.active.is_some() }

    pub(super) fn manual(&self, input: &FrameInput) -> bool {
        self.physical.is_some_and(|p|p != input.position) ||
            input.left.down || input.right.down || input.middle.down ||
            input.left.pressed || input.right.pressed || input.middle.pressed ||
            !input.keys_down.is_empty() || !input.keys_pressed.is_empty() ||
            !input.text.is_empty() || input.wheel != (0.0,0.0)
    }

    pub(super) fn begin(&mut self, steps: Vec<Step>, answer: Answer) {
        if self.active.is_some() {
            let _ = answer.send(Err("input busy"));
            return;
        }
        match validate(steps) {
            Ok(steps) => self.active = Some(Sequence {
                answer, steps, started: None, size: (screen_width(), screen_height()),
            }),
            Err(msg) => { let _ = answer.send(Err(msg)); }
        }
    }

    pub(super) fn stop(&mut self) {
        POINTER.set(None);
        if let Some(sequence) = self.active.take() {
            let _ = sequence.answer.send(Err("input interrupted; check current state"));
        }
    }

    pub(super) fn apply(&mut self, input: &mut FrameInput, modal: bool) {
        let physical = input.position;
        let manual = self.manual(input);
        let previous = self.physical.replace(physical).unwrap_or(physical);
        input.movement = (physical.0 - previous.0, physical.1 - previous.1);
        if manual {
            self.stop();
            return;
        }
        let old = mouse_position();
        if let Some(seq) = &mut self.active {
            if seq.answer.is_closed() || seq.size != (screen_width(),screen_height()) {
                self.stop();
                return;
            }
            let Some(step) = seq.steps.front() else { return };
            if seq.started.is_none() && !modal &&
                matches!(&step.action, Action::Keys(keys) if keys.contains(&KeyCode::Escape)) {
                self.stop();
                return;
            }
            let first = seq.started.is_none();
            let elapsed = seq.started.get_or_insert_with(Instant::now).elapsed().as_millis();
            let release = !first && elapsed >= step.ms as u128;
            let mut done = true;
            let mut position = None;
            match &step.action {
                Action::Move(p) => position = Some(*p),
                Action::Scroll(p,delta) => {
                    position = Some(*p);
                    input.wheel.1 = *delta as f32;
                }
                Action::Pointer(from,to,button) => {
                    let t = if first { 0.0 } else if release { 1.0 } else { elapsed as f32 / step.ms as f32 };
                    position = Some((from.0+(to.0-from.0)*t, from.1+(to.1-from.1)*t));
                    let state = ButtonState { pressed: first, down: !release, released: release };
                    match button {
                        Button::Left => input.left = state,
                        Button::Middle => input.middle = state,
                        Button::Right => input.right = state,
                    }
                    done = release;
                }
                Action::Keys(keys) => {
                    if first { input.keys_pressed.extend(keys.iter().copied()); }
                    if release { input.keys_released.extend(keys.iter().copied()); }
                    else { input.keys_down.extend(keys.iter().copied()); }
                    done = release;
                }
                Action::Text(text) => input.text.clone_from(text),
                Action::Wait => done = elapsed >= step.ms as u128,
            }
            if let Some(pos) = position { POINTER.set(Some((pos,input.left.down))); }
            if done {
                seq.steps.pop_front();
                seq.started = None;
            }
        }
        input.position = mouse_position();
        input.movement = (input.position.0-old.0,input.position.1-old.1);
    }

    pub(super) fn finish_frame(&mut self) {
        if self.active.as_ref().is_some_and(|seq| seq.steps.is_empty()) {
            if let Some(seq) = self.active.take() { let _ = seq.answer.send(Ok(super::Output::Done)); }
        }
    }
}
