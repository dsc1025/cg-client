use macroquad::{miniquad::window, prelude::*};
use std::sync::mpsc::TryRecvError;
use crate::{input::FrameInput, network::Connection, ui::{clicked, Edit, Ui}};
use super::{LoginLayout, draw_action};

pub(super) const UNAVAILABLE: &str = "注册不可用";

#[derive(Default)]
pub(super) struct Registration {
    request: Option<Connection>,
    submitting: bool,
    deadline: f64,
    retry: Option<f64>,
    available: bool,
    form: Option<[Edit;3]>,
    focus: usize,
    error: String,
}

pub(super) enum Action {
    None,
    Back,
    Created(String),
}

impl Registration {
    pub fn query(&mut self, server: &str) {
        self.submitting = false;
        self.request = Connection::registration(server,None).ok();
        self.deadline = get_time()+8.0;
        self.available = false;
        self.retry = None;
    }

    pub fn open(&self) -> bool { self.form.is_some() }

    pub fn enter(&mut self) {
        self.form = Some(Default::default());
        self.error.clear();
        self.focus = 0;
        window::set_ime_enabled(false);
    }

    pub fn available(&self) -> bool { self.available && self.request.is_none() }

    fn unknown(&mut self, submit: bool) {
        self.available = false;
        if submit { self.error = UNAVAILABLE.into(); }
    }

    pub fn poll(&mut self, server: &str) -> Action {
        if self.retry.is_some_and(|end| get_time() >= end) { self.query(server); }
        let Some(conn) = &self.request else { return Action::None };
        let reply = match conn.incoming.try_recv() {
            Ok(Ok(line)) => line,
            Err(TryRecvError::Empty) if get_time() < self.deadline => return Action::None,
            _ => String::new(),
        };
        self.request = None;
        let submit = std::mem::take(&mut self.submitting);
        let expected = if submit { "RegisterAccountResult" } else { "RegisterInfoResult" };
        let fields: Vec<_> = reply.split_ascii_whitespace().collect();
        let [op,code,enabled,interval,limit,left,wait] = fields.as_slice() else {
            self.unknown(submit);
            return Action::None;
        };
        let (Ok(interval),Ok(limit),Ok(left),Ok(wait)) =
            (interval.parse::<u32>(),limit.parse::<u32>(),left.parse::<u32>(),wait.parse::<u32>()) else {
            self.unknown(submit);
            return Action::None;
        };
        if *op != expected || interval > 86400 || wait > 86400 || left > limit || limit > 10000 {
            self.unknown(submit);
            return Action::None;
        }
        self.available = *enabled == "1" && left > 0 && wait == 0;
        if wait > 0 { self.retry = Some(get_time()+f64::from(wait)); }
        match *code {
            "ok" if *enabled == "1" => {}
            "disabled" | "limit" | "cooldown" => self.unknown(submit),
            "duplicate" | "invalid" | "busy" if submit => {
                self.available = true;
                self.error = match *code {
                    "duplicate" => "账号已存在，请更换账号",
                    "invalid" => "账号或密码格式无效",
                    _ => UNAVAILABLE,
                }.into();
            }
            _ => {
                self.unknown(submit);
                return Action::None;
            }
        };
        if submit && *code == "ok" {
            if let Some([name,_,_]) = self.form.take() { return Action::Created(name.value); }
        }
        Action::None
    }

    pub fn update(&mut self, server: &str, input: &FrameInput) -> Action {
        let layout = LoginLayout::new();
        let key = |k| input.keys_pressed.contains(&k);
        if self.submitting { return Action::None; }
        if key(KeyCode::Escape) || key(KeyCode::F2) || clicked(input,layout.back) {
            self.form = None;
            self.error.clear();
            return Action::Back;
        }
        let Some(fields) = &mut self.form else { return Action::None };
        let rects = layout.registration_fields();
        if let Some(i) = rects.iter().position(|r| clicked(input,*r)) {
            self.focus = i;
        } else if key(KeyCode::Tab) || (key(KeyCode::Enter) && self.focus < 2) {
            self.focus = (self.focus+1)%3;
        }
        fields[self.focus].update(input,32);
        if !input.text.is_empty() || key(KeyCode::Backspace) || key(KeyCode::Delete) {
            self.error.clear();
        }
        if !clicked(input,layout.register) { return Action::None; }
        let account = &fields[0].value;
        let password = &fields[1].value;
        self.error = if !(4..=16).contains(&account.len()) ||
            !account.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            "账号需为 4–16 位英文字母、数字或下划线"
        } else if !(6..=15).contains(&password.len()) || password.chars().any(|c| c.is_whitespace() || c.is_control()) {
            "密码需为 6–15 个 UTF-8 字节且无空白"
        } else if password != &fields[2].value {
            "两次输入的密码不一致"
        } else if !self.available {
            UNAVAILABLE
        } else {
            match Connection::registration(server,Some((account,password))) {
                Ok(conn) => {
                    self.submitting = true;
                    self.request = Some(conn);
                    self.deadline = get_time()+20.0;
                    ""
                }
                Err(_) => UNAVAILABLE,
            }
        }.into();
        Action::None
    }

    pub fn draw(&self, ui: &Ui, server_name: &str) {
        let Some(fields) = &self.form else { return };
        let layout = LoginLayout::new();
        let top = layout.fields[0].y;
        ui.center("创建账号",top-66.0,36,WHITE);
        ui.center(server_name,top-32.0,18,SKYBLUE);
        for (i,r) in layout.registration_fields().into_iter().enumerate() {
            let label = ["账号","密码","确认密码"][i];
            ui.label(label,r.x-ui.width(label,18)-12.0,r.y+28.0,18,LIGHTGRAY);
            fields[i].draw(ui,r,!self.submitting && i == self.focus,i != 0);
        }
        ui.button_sized(layout.register,"确认创建",true,21);
        if !self.error.is_empty() { ui.center(&self.error,layout.register.y+71.0,17,GOLD); }
        draw_action(ui,layout.back,"返回登录  F2",false,21,self.submitting);
    }
}
