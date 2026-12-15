use macroquad::{prelude::*, miniquad::window};
use cg_core::resources::Resources;
use crate::{audio::Audio, input::FrameInput, network::{Connection, integer, number}, ui::{clicked, Edit, Ui}};
use super::{assets::Effects, bag::Bag, messages::Messages, pets::Pets, skills::Skills, status::Status, world::{Battle, Online}};

struct Role {
    label: String,
    registration: i32,
    image: u32,
}

#[derive(PartialEq, Eq)]
enum State { Form, Auth, List, Choose, Entering, Loading, Playing, Saving, Closed }

pub struct Login {
    fields: [Edit; 2],
    focus: usize,
    state: State,
    message: String,
    server: String,
    connection: Option<Connection>,
    roles: Vec<Role>,
    selected: usize,
    deadline: f64,
    ping: f64,
    pong: f64,
    last_clock: f64,
    entered_at: f64,
    player: Option<i32>,
    world: Option<Online>,
    map_revision: usize,
    messages: Messages,
    status: Status,
    bag: Bag,
    skills: Skills,
    pets: Pets,
    battle: Battle,
}

fn row(i: usize) -> Rect {
    Rect::new(screen_width() * 0.5 - 165.0, screen_height() * 0.5 - 93.0 + 67.0 * i as f32, 330.0, 42.0)
}

impl Login {
    pub fn new(server: String) -> Self {
        window::set_ime_enabled(true);
        Self {
            fields: Default::default(), focus: 0, state: State::Form, server,
            connection: None, message: String::new(), roles: Vec::new(), selected: 0,
            deadline: 0.0, ping: 0.0, pong: 0.0, player: None, world: None,
            map_revision: 0,
            last_clock: 0.0, entered_at: 0.0,
            messages: Messages::default(),
            status: Status::default(),
            bag: Bag::default(),
            skills: Skills::default(),
            pets: Pets::default(),
            battle: Battle::default(),
        }
    }

    pub fn editing(&self) -> bool { self.state == State::Form }

    pub(super) fn screen(&self) -> super::Screen {
        use super::Screen;
        if self.battle.active && self.world.is_some() { return Screen::Battle; }
        if self.world.is_some() { return Screen::Map(self.map_revision); }
        match self.state {
            State::Choose | State::Entering | State::Loading => Screen::Roles,
            _ => Screen::Scene("Login"),
        }
    }

    pub(super) fn ready(&self) -> bool {
        self.battle.active || self.world.as_ref().is_none_or(Online::ready)
    }

    pub fn modal(&self) -> bool {
        self.messages.modal() || self.status.open || self.bag.open || self.skills.open ||
            self.pets.open || self.battle.active
    }

    fn wait(&mut self, state: State, message: &str) {
        self.state = state;
        self.deadline = get_time() + 20.0;
        self.message = message.into();
    }

    fn packet(&mut self, line: &str, resources: &mut Resources, audio: &mut Audio) -> Result<(), String> {
        let connection = self.connection.as_ref().ok_or("连接已关闭")?;
        let (op, rest) = line.split_once(' ').unwrap_or((line, ""));
        let (code, text) = rest.split_once(' ').unwrap_or((rest, ""));
        match op {
            "LOh" => self.pong = get_time(),
            "HMNy" if self.state == State::Saving => {
                if code != "successful" { return Err(format!("角色保存失败  {text}")); }
                self.state = State::Closed;
            }
            _ if self.state == State::Saving => {}
            "whV" if self.state == State::Auth => {
                if code != "0" || text == "block" { return Err(format!("登录失败  {code}  {text}")); }
                connection.send("Gp".into())?;
                self.pong = get_time();
                self.ping = self.pong;
                self.wait(State::List, "正在读取角色列表");
            }
            "Daj" if self.state == State::List => {
                if code != "0" { return Err(format!("角色列表不可用  {text}")); }
                self.roles.clear();
                let mut parts = text.split_terminator('|');
                while let Some(name) = parts.next() {
                    let data = parts.next().ok_or("角色记录不完整")?;
                    let values: Vec<_> = data.split("\\z").collect();
                    if values.len() < 19 { return Err("角色字段不完整".into()); }
                    self.roles.push(Role {
                        label: format!("{}   Lv.{}   {}", name, values[2], values[15]),
                        registration: values[14].parse().map_err(|_| "角色编号无效")?,
                        image: values[17].parse().unwrap_or(0),
                    });
                }
                self.selected = 0;
                self.state = State::Choose;
                self.message = if self.roles.is_empty() { "账号下暂无角色".into() } else { String::new() };
            }
            "hPUd" if self.state == State::Entering => {
                if code != "successful" { return Err(format!("进入世界失败  {text}")); }
                connection.send("DE".into())?;
                self.entered_at = get_time();
                self.last_clock = self.entered_at;
                self.wait(State::Loading, "正在加载地图");
            }
            "PudO" => self.player = integer(code),
            "aPc" | "UU" | "jv" | "kg" => self.status.receive(op, rest),
            "IsSy" | "AU" | "OBee" => {
                if self.pets.receive(op,rest).is_none() { log::warn!("Invalid pet packet {op}"); }
            }
            "LYIm" | "Gn" if self.world.is_some() => {
                let was_active = self.battle.active;
                if self.battle.receive(op,rest,resources).is_none() { log::warn!("Invalid battle packet {op}"); }
                if self.battle.active && !was_active {
                    self.status.hide();
                    self.bag.hide();
                    self.skills.hide();
                    self.pets.open = false;
                    self.messages.change_map();
                    if let Some(world) = &mut self.world { world.interrupt_walk(); }
                }
            }
            "cNE" | "Rspn" | "JgO" => {
                if self.skills.receive(op, rest).is_none() {
                    log::warn!("Invalid skill packet {op}");
                }
            }
            "rU" | "vWpn" | "LY" => {
                if op != "LY" { self.skills.inventory_changed(); }
                if self.bag.receive(op, rest, resources).is_none() {
                    log::warn!("Invalid inventory packet {op}");
                }
            }
            "zdr" => self.messages.receive(rest),
            "BZ" => if let Some(world) = &mut self.world {
                self.pets.open = false;
                self.status.hide();
                self.bag.hide();
                self.skills.hide();
                world.open_dialog(rest, &mut self.messages);
            },
            "GmNM" if matches!(self.state, State::Loading | State::Playing) => {
                let image = self.roles[self.selected].image;
                self.pets.open = false;
                self.battle = Battle::default();
                self.messages.change_map();
                self.status.hide();
                self.bag.hide();
                self.skills.hide();
                let next = Online::new(rest, self.player.ok_or("缺少玩家编号")?, image, resources, audio, connection)?;
                self.world = Some(next);
                self.map_revision = self.map_revision.wrapping_add(1);
                self.state = State::Playing;
                self.message.clear();
            }
            _ => if let Some(world) = &mut self.world {
                if op == "QBt" { self.battle.returned(); }
                world.packet(op, rest, resources, connection)?;
            },
        }
        Ok(())
    }

    fn tick(&mut self, dt: f32, input: &FrameInput, resources: &mut Resources,
            effects: &mut Effects, audio: &mut Audio) -> Result<(), String> {
        let key = |k| input.keys_pressed.contains(&k);
        if self.editing() {
            let mut focus = self.focus;
            if key(KeyCode::Tab) { focus ^= 1; }
            for i in 0..2 {
                if clicked(input, row(i)) { focus = i; }
            }
            self.fields[focus].update(input, 51);
            let enter = key(KeyCode::Enter) && input.text.is_empty();
            if enter && focus == 0 && self.fields[1].value.is_empty() { focus = 1; }
            else if enter || clicked(input, row(2)) {
                let conn = Connection::connect(self.server.clone(), &self.fields[0].value, &self.fields[1].value)?;
                self.connection = Some(conn);
                self.fields[1] = Edit::default();
                window::set_ime_enabled(false);
                self.wait(State::Auth, "正在连接并验证账号");
                return Ok(());
            }
            if focus != self.focus { window::set_ime_enabled(focus == 0); }
            self.focus = focus;
            return Ok(());
        }
        let revision = self.map_revision;
        for _ in 0..128 {
            match self.connection.as_ref().ok_or("连接已关闭")?.incoming.try_recv() {
                Ok(line) => {
                    self.packet(&line?, resources, audio)?;
                    if self.state == State::Closed { return Ok(()); }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => return Err("网络连接已关闭".into()),
            }
        }
        let connection = self.connection.as_ref().ok_or("连接已关闭")?;
        if self.state == State::Saving {
            if get_time() > self.deadline { return Err("未收到角色保存确认".into()); }
            return Ok(());
        }
        if matches!(self.state, State::Choose | State::Playing) {
            if get_time() - self.pong > 60.0 { return Err("服务器心跳超时".into()); }
            if get_time() - self.ping > 15.0 {
                connection.send("Or ping".into())?;
                self.ping = get_time();
            }
        }
        if let Some(world) = &mut self.world {
            if get_time() - self.last_clock >= 60.0 {
                connection.send("DE".into())?;
                self.last_clock = get_time();
            }
            if self.battle.active {
                return self.battle.update(input,connection,&self.skills,&self.pets,resources,dt,effects);
            }
            let panel_input = if revision != self.map_revision || !world.ready() {
                true
            } else if self.messages.modal() {
                false
            } else {
                (!self.pets.open && !self.skills.open && !self.bag.open && self.status.update(input, connection)) ||
                (!self.status.open && !self.pets.open && !self.skills.open && self.bag.update(input, connection, resources, world.stationary_tile())) ||
                (!self.status.open && !self.bag.open && !self.pets.open && self.skills.update(input, connection, &self.bag, world.stationary_tile().is_some(), self.status.mp())) ||
                (!self.status.open && !self.bag.open && !self.skills.open && self.pets.update(input,connection))
            };
            world.update(dt, input, resources, effects, connection, &mut self.messages, panel_input)?;
        } else if self.state == State::Choose {
            let n = self.roles.len();
            if n == 0 { return Ok(()); }
            if key(KeyCode::Up) { self.selected = (self.selected + n - 1) % n; }
            if key(KeyCode::Down) { self.selected = (self.selected + 1) % n; }
            let start = self.selected / 3 * 3;
            for i in start..(start + 3).min(n) {
                if clicked(input, row(i-start)) { self.selected = i; }
            }
            if key(KeyCode::Enter) || clicked(input, row(3)) {
                connection.send(format!("emRV {} 0 0", number(self.roles[self.selected].registration)))?;
                self.wait(State::Entering, "正在进入世界");
            }
        } else if get_time() > self.deadline {
            return Err("服务器响应超时".into());
        }
        Ok(())
    }

    pub fn request_leave(&mut self) -> bool {
        match self.state {
            State::Saving => false,
            State::Playing | State::Loading => {
                if let Some(connection) = &self.connection {
                    match connection.send("WA".into()) {
                        Ok(()) => self.wait(State::Saving, "正在保存角色"),
                        Err(error) => self.message = error,
                    }
                }
                false
            }
            _ => true,
        }
    }

    pub fn update(&mut self, dt: f32, input: &FrameInput, resources: &mut Resources,
                  effects: &mut Effects, audio: &mut Audio) -> bool {
        if !self.modal() && (input.keys_pressed.contains(&KeyCode::F2) || (self.world.is_none() && clicked(input, row(4))))
            && self.request_leave() {
            return true;
        }
        if let Err(message) = self.tick(dt, input, resources, effects, audio) {
            if matches!(self.state, State::Playing | State::Loading) {
                let now = get_time();
                log::warn!("World connection ended: {message}; online {:.1}s, last echo {:.1}s ago, last clock queued {:.1}s ago",
                    now - self.entered_at, now - self.pong, now - self.last_clock);
            }
            self.connection = None;
            self.world = None;
            self.messages = Messages::default();
            self.status = Status::default();
            self.bag = Bag::default();
            self.skills = Skills::default();
            self.pets = Pets::default();
            self.battle = Battle::default();
            self.player = None;
            self.state = State::Form;
            self.message = message;
            self.focus = 1;
            window::set_ime_enabled(false);
            audio.select_scene(audio.config.title_bgm);
        }
        self.state == State::Closed
    }

    pub fn draw(&self, ui: &Ui, resources: &Resources) {
        if let Some(world) = &self.world {
            if self.battle.active && self.state == State::Playing {
                self.battle.draw(ui,&self.skills,&self.pets);
                return;
            }
            world.draw(ui, resources, &self.messages);
            if !self.messages.modal() && self.state == State::Playing {
                if !self.status.open && !self.skills.open && !self.bag.open && !self.pets.open {
                    super::draw_menu(ui);
                }
                if !self.pets.open && !self.skills.open && !self.bag.open { self.status.draw(ui); }
                if !self.pets.open && !self.skills.open && !self.status.open { self.bag.draw(ui); }
                if self.skills.open { self.skills.draw(ui, &self.bag, self.status.mp()); }
                if !self.skills.open && !self.status.open && !self.bag.open { self.pets.draw(ui); }
            }
            if !self.message.is_empty() { ui.center(&self.message, screen_height() * 0.5, 26, GOLD); }
            return;
        }
        clear_background(Color::from_rgba(17, 24, 34, 255));
        let y = row(0).y;
        ui.center(if self.state == State::Choose { "选择角色" } else { "账号登录" }, y - 71.0, 36, WHITE);
        ui.center(&self.server, y - 38.0, 18, SKYBLUE);
        if self.editing() {
            for i in 0..2 {
                let r = row(i);
                ui.label(["账号", "密码"][i], r.x - 59.0, r.y + 28.0, 21, LIGHTGRAY);
                self.fields[i].draw(ui, r, i == self.focus, i == 1);
            }
            ui.button(row(2), "登录   Enter", true);
        } else if self.state == State::Choose && !self.roles.is_empty() {
            let start = self.selected / 3 * 3;
            for (i, role) in self.roles.iter().enumerate().skip(start).take(3) {
                ui.button(row(i-start), &role.label, self.selected == i);
            }
            ui.button(row(3), &format!("进入世界   Enter   {}/{}", self.selected+1, self.roles.len()), true);
        }
        ui.center(&self.message, row(3).y + 27.0, 19, GOLD);
        ui.button(row(4), "返回标题   F2", false);
    }
}

impl Drop for Login {
    fn drop(&mut self) { window::set_ime_enabled(false); }
}
