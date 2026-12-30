mod accounts;
#[cfg(all(windows, feature = "automation"))]
pub(crate) mod automatic;
mod creation;
mod registration;
mod roles;

use macroquad::{prelude::*, miniquad::window};
use cg_core::resources::Resources;
use crate::{audio::Audio, input::FrameInput, network::{Connection, integer, number}, ui::{clicked, Edit, Ui}};
use super::{assets::Effects, desktop::Desktop, messages::Messages, world::{Battle, Daylight, Online}};

use roles::Role;

const BATTLE_BGM: u16 = 205;

fn draw_action(ui: &Ui, rect: Rect, label: &str, active: bool, size: u16, pending: bool) {
    if !pending { return ui.button_sized(rect,label,active,size); }
    draw_rectangle(rect.x,rect.y,rect.w,rect.h,DARKGRAY);
    ui.measured_label(label,rect.x+(rect.w-ui.width(label,size))*0.5,
        rect.y+rect.h*0.5+size as f32/3.0,size,LIGHTGRAY);
}

struct LoginLayout {
    fields: [Rect; 2],
    remember: Rect,
    submit: Rect,
    register: Rect,
    back: Rect,
}

impl LoginLayout {
    fn new() -> Self {
        let w = (screen_width()-132.0).clamp(184.0,330.0);
        let x = ((screen_width()-w)*0.5).round();
        let y = (screen_height()*0.5-126.0).round().min(screen_height()-360.0).max(100.0);
        let fields = std::array::from_fn(|i| Rect::new(x,y+i as f32*62.0,w,42.0));
        let remember = Rect::new(x,y+112.0,112.0,30.0);
        let submit = Rect::new(x,y+154.0,w,42.0);
        let register = Rect::new(x,y+206.0,w,42.0);
        let back = Rect::new(x,y+310.0,w,42.0);
        Self { fields, remember, submit, register, back }
    }

    fn registration_fields(&self) -> [Rect;3] {
        let first = self.fields[0];
        let x = first.x.max(92.0);
        std::array::from_fn(|i| Rect::new(x,first.y+62.0*i as f32,first.w+first.x-x,first.h))
    }
}

#[derive(PartialEq, Eq)]
enum State {
    Form, Auth { persist: bool }, List, Choose, Checking, Creating, ConfirmDelete(i32), Deleting(i32),
    RefreshDeleted(i32), Entering, Loading, Playing, LoggingOut, Returning, Saving, Closed,
}

pub struct Login {
    fields: [Edit; 2],
    saved_account: Option<String>,
    remember: bool,
    save_warning: String,
    focus: usize,
    state: State,
    message: String,
    server: String,
    server_name: String,
    connection: Option<Connection>,
    roles: Vec<Role>,
    creation: creation::Creation,
    registration: registration::Registration,
    selected: usize,
    reconnect: bool,
    resume_role: Option<i32>,
    deadline: f64,
    ping: f64,
    pong: f64,
    last_clock: f64,
    entered_at: f64,
    player: Option<i32>,
    daylight: Option<Box<Daylight>>,
    world: Option<Online>,
    map_revision: usize,
    messages: Messages,
    desktop: Desktop,
    battle: Battle,
}

impl Login {
    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn gm_value(&self, character:&str, slot:Option<i32>, field:&str)
        -> Result<Option<i32>,&'static str> {
        if character.is_empty() || self.desktop.status.automation_name() != character ||
            self.state != State::Playing || self.battle.active || self.world.is_none() {
            return Err("character or scene changed");
        }
        match slot {
            Some(i) => self.desktop.skills.automation_value(i,field),
            None => Ok(self.desktop.status.automation_value(field)),
        }
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn combat(&mut self) -> Option<&mut Option<crate::automation::combat::Run>> {
        self.battle.active.then_some(&mut self.battle.runner)
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn walk(&mut self, group:i32, floor:u32, x:i32, y:i32) -> Result<cg_pipe::Value,&'static str> {
        if self.state != State::Playing || self.battle.active || self.messages.modal() {
            return Err("map input unavailable");
        }
        self.world.as_mut().ok_or("offline")?.walk(group,floor,x,y)
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn stop_walk(&mut self) {
        if let Some(world) = &mut self.world { world.stop_automation(); }
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn gm(&self, character: &str, line: &str) -> Result<cg_pipe::Value, &'static str> {
        let name = cg_pipe::gm::validated(line).ok_or("unsupported command")?;
        if self.state != State::Playing || self.battle.active || self.messages.modal() {
            return Err("requires idle map with chat and dialogs closed");
        }
        if character.is_empty() || self.desktop.status.automation_name() != character {
            return Err("character mismatch");
        }
        let tile = self.world.as_ref().and_then(|w|w.stationary_tile()).ok_or("not stationary")?;
        self.connection.as_ref().ok_or("offline")?.chat(tile.x,tile.y,line)
            .map_err(|_|"chat queue failed")?;
        crate::automation::event("gm_queued",name);
        Ok(cg_pipe::json!({"queued":true,"command":name,"character":character}))
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn snapshot(&self, topic: cg_pipe::Topic) -> Result<cg_pipe::Value, &'static str> {
        use cg_pipe::Topic;
        let world = self.world.as_ref().ok_or("not in online game")?;
        Ok(match topic {
            Topic::Map => world.snapshot(false),
            Topic::Entities => world.snapshot(true),
            Topic::Player => self.desktop.status.snapshot(),
            Topic::Dialog => self.messages.snapshot(),
            Topic::Skills => self.desktop.skills.snapshot(),
            Topic::Pets => self.desktop.pets.snapshot(),
            Topic::Inventory => self.desktop.bag.snapshot(),
            Topic::Battle => self.battle.snapshot(&self.desktop.skills, &self.desktop.pets),
            Topic::Social => self.messages.social_snapshot(),
            Topic::Diagnostics => crate::automation::diagnostics(),
        })
    }

    pub fn new(server: String, server_name: String) -> Self {
        let mut login = Self {
            fields: Default::default(), focus: 0, state: State::Form, server, server_name,
            saved_account: None, remember: false, save_warning: String::new(),
            connection: None, message: String::new(), roles: Vec::new(), selected: 0,
            creation: Default::default(),
            registration: Default::default(),
            reconnect: false, resume_role: None,
            deadline: 0.0, ping: 0.0, pong: 0.0, player: None, world: None,
            map_revision: 0, daylight: None,
            last_clock: 0.0, entered_at: 0.0,
            messages: Messages::default(),
            desktop: Desktop::new(),
            battle: Battle::default(),
        };
        match accounts::last(&login.server) {
            Ok(Some(name)) => {
                match accounts::password::get(&login.server,&name) {
                    Ok(Some(password)) => {
                        login.fields[1] = Edit::filled(password);
                        login.saved_account = Some(name.clone());
                        login.remember = true;
                    }
                    Ok(None) => {}
                    Err(_) => login.message = "无法读取已保存的密码，请手动输入".into(),
                }
                login.fields[0] = Edit::filled(name);
                login.focus_field(1);
            }
            Ok(None) => login.focus_field(0),
            Err(_) => {
                login.focus_field(0);
                login.message = "无法读取上次登录账号".into();
            }
        }
        login.registration.query(&login.server);
        login
    }

    pub fn editing(&self) -> bool { self.state == State::Form }

    fn login_screen(&self) -> bool {
        !self.creation.active() && matches!(self.state, State::Form | State::Auth {..} | State::List)
    }

    fn focus_field(&mut self, index: usize) {
        self.focus = index;
        window::set_ime_enabled(index == 0);
    }

    fn validate(&mut self, index: usize) -> bool {
        let name = ["账号","密码"][index];
        let value = &self.fields[index].value;
        let limit = Connection::LOGIN_LIMITS[index];
        self.message = if value.is_empty() {
            format!("请输入{name}")
        } else if value.chars().any(char::is_whitespace) {
            format!("{name}不能包含空白字符")
        } else if value.len() > limit {
            format!("{name}最多允许 {limit} 个 UTF-8 字节")
        } else {
            return true;
        };
        self.focus_field(index);
        false
    }

    pub(super) fn screen(&self) -> super::Screen {
        use super::Screen;
        if self.registration.open() { return Screen::Scene("Register"); }
        if self.creation.naming { return Screen::Scene("CreatePoints"); }
        if self.creation.active() { return Screen::Scene("Create"); }
        if self.battle.active && self.world.is_some() { return Screen::Battle; }
        if self.world.is_some() { return Screen::Map(self.map_revision); }
        match self.state {
            State::Choose | State::Entering | State::Loading | State::LoggingOut | State::Returning => Screen::Roles,
            State::ConfirmDelete(_) | State::Deleting(_) | State::RefreshDeleted(_) => Screen::Scene("DeleteRole"),
            _ => Screen::Scene("Login"),
        }
    }

    pub(super) fn ready(&self) -> bool {
        self.battle.active || self.world.as_ref().is_none_or(Online::ready)
    }


    pub fn in_world(&self) -> bool { self.world.is_some() }

    pub(super) fn icon_bytes(&self) -> usize { self.desktop.bag.icon_bytes() }

    pub(super) fn perf_panels(&self) -> [bool; 5] {
        [self.in_world(), self.desktop.bag.open, self.desktop.bag.gear.open,
            self.desktop.pets.open, self.desktop.pets.equipping()]
    }

    pub(super) fn map_bytes(&self) -> (usize, usize) {
        self.world.as_ref().map_or((0, 0), Online::map_bytes)
    }

    pub fn saving(&self) -> bool { matches!(self.state, State::Saving | State::LoggingOut) }

    pub fn modal(&self) -> bool {
        matches!(self.state, State::ConfirmDelete(_) | State::Deleting(_) | State::RefreshDeleted(_))
            || self.registration.open() || self.creation.active() || self.messages.modal() || self.desktop.modal() || self.battle.active
    }

    fn wait(&mut self, state: State, message: &str) {
        self.state = state;
        self.deadline = get_time() + 20.0;
        self.message = message.into();
    }

    fn packet(&mut self, line: &str, resources: &mut Resources, audio: &mut Audio,
              effects: &mut Effects) -> Result<(), String> {
        let connection = self.connection.as_ref().ok_or("连接已关闭")?;
        let (op, rest) = line.split_once(' ').unwrap_or((line, ""));
        #[cfg(all(windows, feature = "automation"))]
        if self.world.is_some() { crate::automation::packet("received", op); }
        #[cfg(all(windows, feature = "automation"))]
        if op == "Zd" && self.world.is_some() && (rest.starts_with("GM command") ||
            rest.starts_with("Unknown GM") || rest.starts_with("Granted ")) {
            crate::automation::event("gm_notice",rest);
        }
        let notify = self.state == State::Playing && !self.battle.active && self.world.as_ref().is_some_and(Online::ready);
        let (code, text) = rest.split_once(' ').unwrap_or((rest, ""));
        if op != "LYIm" || !rest.starts_with("P|") { self.battle.pet_details_slot = None; }
        match op {
            "LOh" => self.pong = get_time(),
            "HMNy" if self.saving() => {
                if code != "successful" {
                    return Err(match text.trim() {
                        "Not Logged in" => "服务器登录状态已失效".into(),
                        "Cannot save" | "" => "服务器未能保存角色".into(),
                        reason => format!("角色保存失败  {reason}"),
                    });
                }
                if self.state == State::Saving {
                    self.state = State::Closed;
                    return Ok(());
                }
                self.resume_role = self.roles.get(self.selected).map(|role| role.registration);
                self.world = None;
                resources.select_world_palette(0);
                self.player = None;
                self.daylight = None;
                self.messages = Messages::default();
                self.desktop = Desktop::new();
                self.battle = Battle::default();
                self.creation = Default::default();
                self.pong = get_time();
                self.ping = self.pong;
                audio.select_scene(audio.config.title_bgm);
                let refresh = connection.send("Gp".into());
                self.wait(State::Returning,"正在刷新角色列表");
                refresh.map_err(|_| "角色已保存，无法请求角色列表".to_owned())?;
            }
            _ if self.saving() => {}
            "whV" if matches!(self.state, State::Auth {..}) => {
                if text == "block" { return Err("账号登录受限，请联系管理员".into()); }
                match code {
                    "0" => {}
                    "1" => return Err("客户端版本与服务器不匹配".into()),
                    "3" => return Err("认证失败，请核对账号和密码".into()),
                    _ => return Err(format!("登录失败（错误码 {code}）  {}",if text == "faild" { "" } else { text })),
                }
                let password = std::mem::take(&mut self.fields[1]).value;
                let name = &self.fields[0].value;
                self.save_warning.clear();
                if matches!(self.state, State::Auth { persist:true }) {
                    match accounts::save(&self.server,name) {
                        Ok(()) => {
                            let value = self.remember.then_some(password.as_str());
                            if accounts::password::set(&self.server,name,value).is_err() {
                                self.save_warning = "无法更新系统保存的密码".into();
                            } else {
                                self.saved_account = self.remember.then(|| name.clone());
                            }
                        }
                        Err(_) => self.save_warning = "无法保存本地账号记录".into(),
                    }
                }
                connection.send("Gp".into())?;
                self.creation = Default::default();
                self.pong = get_time();
                self.ping = self.pong;
                self.wait(State::List, "正在读取角色列表");
            }
            "DZ" if self.state == State::Creating => {
                if code == "successful" {
                    self.creation.registration = text.split_whitespace().next().and_then(integer);
                    self.creation.set_trial(0);
                    connection.send("Gp".into())?;
                    self.wait(State::List,"创建成功，正在刷新角色列表");
                } else {
                    self.state = State::Choose;
                    self.creation.failed(if text.contains("DuplicateCharName") {
                        "角色名称已被使用，请换一个名字"
                    } else if text.contains("option data is invalid") {
                        "初始点数无效，请重新分配"
                    } else { "创建失败，请检查角色名称及初始点数" });
                }
            }
            "oy" => {
                let State::Deleting(id) = self.state else { return Ok(()) };
                if code == "successful" {
                    self.creation.set_trial(0);
                    connection.send("Gp".into())?;
                    self.wait(State::RefreshDeleted(id),"正在刷新角色列表");
                } else {
                    self.state = State::Choose;
                    self.message = match text.trim() {
                        "authorization required" => "认证已失效，请重新登录".into(),
                        "Already Logged in" => "账号已登录，无法删除角色".into(),
                        "delete failed guildIDNotGet" => "无法读取角色信息，请重新登录".into(),
                        "delete failed" => "角色删除失败".into(),
                        "" => "服务器未允许删除角色".into(),
                        reason => reason.to_owned(),
                    };
                }
            }
            "PfM" if matches!(self.state, State::List | State::Checking | State::RefreshDeleted(_) | State::Returning) => {
                self.creation.set_trial(integer(code).unwrap_or(0));
            }
            "Daj" if matches!(self.state, State::List | State::Checking | State::RefreshDeleted(_) | State::Returning) => {
                if code != "0" {
                    return Err(match text.trim() {
                        "Already Logged in" => "此账号已登录".into(),
                        "authorization required" => "认证已失效，请重新登录".into(),
                        _ => format!("无法读取角色列表（错误码 {code}）  {text}"),
                    });
                }
                self.roles.clear();
                let mut parts = text.split_terminator('|');
                while let Some(name) = parts.next() {
                    let data = parts.next().ok_or("角色记录不完整")?;
                    let values: Vec<_> = data.split("\\z").collect();
                    self.roles.push(Role::parse(name,&values,resources)?);
                }
                self.roles.sort_by_key(|role| role.place);
                let preferred = self.creation.registration.or(self.resume_role.take());
                self.selected = self.roles.iter().position(|r| Some(r.registration) == preferred).unwrap_or(0);
                self.reconnect = false;
                self.message.clear();
                if let State::RefreshDeleted(id) = self.state {
                    self.message = if self.roles.iter().any(|role| role.registration == id) {
                        "角色仍在列表中，请重新登录核实"
                    } else { "角色已删除" }.into();
                }
                if self.state == State::Checking {
                    if let Some(request) = self.creation.request(&self.roles) {
                        connection.send(request)?;
                        self.wait(State::Creating,"正在创建角色");
                        return Ok(());
                    }
                    self.message = "角色位置或可选形象已变化，请重新选择".into();
                }
                self.creation.finish();
                self.state = State::Choose;
            }
            "hPUd" if self.state == State::Entering => {
                if code != "successful" { return Err(format!("进入世界失败  {text}")); }
                connection.send("DE".into())?;
                self.entered_at = get_time();
                self.last_clock = self.entered_at;
                self.wait(State::Loading, "正在加载地图");
            }
            "PudO" => {
                self.player = integer(code);
                let mut fields = text.split_whitespace();
                let time = fields.next().and_then(integer).ok_or("缺少服务器时间")?;
                let offset = fields.nth(1).and_then(integer).ok_or("缺少游戏时间偏移")?;
                if self.daylight.is_none() { self.daylight = Some(Box::new(Daylight::new(resources)?)); }
                if let Some(daylight) = &mut self.daylight { daylight.sync(time, offset, resources); }
            }
            "Ilz" => {
                if integer(code).is_none() || self.desktop.album.receive(text, resources).is_none() {
                    log::warn!("Invalid album packet");
                }
            }
            "aPc" | "UU" | "jv" | "kg" | "Ov" | "Sc" => {
                let (injury,souls) = self.desktop.status.injury_and_souls();
                let level = self.desktop.status.level();
                let before = self.desktop.status.balances();
                self.desktop.status.receive(op, rest, connection, &mut self.messages.ops);
                if op == "UU" && (notify || self.battle.active) {
                    let (now,lost) = self.desktop.status.injury_and_souls();
                    if let (Some(a),Some(b)) = (injury,now) && b > a {
                        self.messages.ops.action((if a == 0 { "你受伤了。" } else { "伤势加重了。" }).into(),ORANGE);
                    }
                    if let (Some(a),Some(b)) = (souls,lost) && b > a {
                        self.messages.ops.action(format!("失去了 {} 个灵魂。",b-a),ORANGE);
                    }
                }
                if op == "aPc" && self.state == State::Playing {
                    if self.battle.active && let (Some(a),Some(b)) = (before[2],self.desktop.status.gold()) && b > a {
                        self.messages.ops.action(format!("获得 {} 金币。",b-a),GOLD);
                    }
                    if let (Some(old),Some(new)) = (level,self.desktop.status.level()) {
                        if new > old { self.messages.ops.action(format!("角色升至 Lv.{new}。"),GOLD); }
                    }
                    if notify {
                        let mut after = self.desktop.status.balances();
                        if level != self.desktop.status.level() { after[..2].copy_from_slice(&before[..2]); }
                        if let Some(amount) = self.desktop.bag.confirm_gold_drop(before[2],after[2]) {
                            self.messages.ops.action(format!("丢弃了 {amount} 金币。"),GOLD);
                            after[2] = before[2];
                        }
                        self.messages.ops.status(before,after);
                    }
                }
            }
            "IsSy" | "AU" | "OBee" => {
                let updates = (notify || self.battle.active).then_some(&mut self.messages.ops);
                if self.desktop.pets.receive(op,rest,updates,self.battle.active).is_none() { log::warn!("Invalid pet packet {op}"); }
                else if op == "IsSy" { self.desktop.bag.sync_pets(&self.desktop.pets); }
                else if op == "AU" && text.starts_with("1|") {
                    self.battle.pet_details_slot = integer(code).and_then(|n| usize::try_from(n).ok()).filter(|&i| i < 5);
                }
            }
            "MTg" => { let _ = self.battle.receive(op,rest,resources,&mut self.desktop.pets); }
            "dAgg" | "LYIm" | "Gn" if self.world.is_some() => {
                let was_active = self.battle.active;
                if self.battle.receive(op,rest,resources,&mut self.desktop.pets).is_none() { log::warn!("Invalid battle packet {op}"); }
                if self.battle.active && !was_active {
                    audio.select_scene(BATTLE_BGM);
                    self.desktop.close_all();
                    self.messages.change_map();
                    if let Some(world) = &mut self.world { world.interrupt_walk(); }
                }
            }
            "cNE" | "Rspn" | "JgO" => {
                if self.desktop.skills.receive(op, rest, &mut self.messages).is_none() {
                    log::warn!("Invalid skill packet {op}");
                }
            }
            "LY" => {
                let tile = self.world.as_ref().filter(|_| !self.battle.active).and_then(|world| world.stationary_tile());
                self.messages.flush_operations(true,false);
                self.desktop.bag.use_on_self(connection,tile,&mut self.messages.ops);
            }
            "HKSync" => {
                if self.desktop.bag.sync_shortcuts(rest,resources).is_none() {
                    log::warn!("Invalid shortcut packet");
                }
            }
            "rU" | "vWpn" | "iKe" => {
                if matches!(op,"rU" | "vWpn") { self.desktop.skills.inventory_changed(); }
                let ops = (notify || self.battle.active).then_some(&mut self.messages.ops);
                if self.desktop.bag.receive(op, rest, resources, ops, self.battle.active).is_none() {
                    log::warn!("Invalid inventory packet {op}");
                }
            }
            "zdr" => self.messages.receive(rest),
            "Zd" if notify => self.messages.server_notice(rest),
            "Zd" if self.world.is_some() => self.messages.system(rest),
            "TFCu" if self.world.is_some() => {
                if let Some(id) = integer(code).and_then(|v| u16::try_from(v).ok()) {
                    effects.trigger(id);
                }
            }
            "JJQj" | "bNY" | "gnxd" | "vI" | "ms" | "Cxo" | "NdM" | "We" => {
                if let Some(player) = self.player { let _ = self.messages.social_packet(op,rest,player); }
            }
            "BZ" => if let Some(world) = &mut self.world {
                if let Some(player) = self.player { let _ = self.messages.social_packet(op,rest,player); }
                if world.open_dialog(rest, &mut self.messages, self.desktop.status.gold(), self.desktop.pets.has_pet()) {
                    self.desktop.close_all();
                }
            },
            "GmNM" if matches!(self.state, State::Loading | State::Playing) => {
                if self.world.is_none() { resources.select_world_palette(0); }
                let image = self.roles[self.selected].image;
                self.desktop.close_all();
                self.battle.reset();
                self.messages.change_map();
                self.desktop.bag.clear_pending_notices();
                if let Some(world) = &mut self.world { world.minimap.save(); }
                let mut next = Online::new(rest, self.player.ok_or("缺少玩家编号")?, image, resources, audio,
                    connection, &self.server, &self.fields[0].value, self.roles[self.selected].registration)?;
                if let Some(world) = &mut self.world {
                    next.inherit(world);
                }
                if self.world.is_none() {
                    for role in &mut self.roles { role.release_preview(); }
                }
                self.world = Some(next);
                self.map_revision = self.map_revision.wrapping_add(1);
                self.state = State::Playing;
                self.message.clear();
            }
            _ => if let Some(world) = &mut self.world {
                let daylight = self.daylight.as_deref_mut().ok_or("缺少游戏时间")?;
                world.packet(op, rest, resources, connection, daylight)?;
                if op == "QBt" { self.battle.returned(); }
            },
        }
        Ok(())
    }

    fn tick(&mut self, dt: f32, input: &FrameInput, resources: &mut Resources,
            effects: &mut Effects, audio: &mut Audio, show_stats: &mut bool) -> Result<(), String> {
        let key = |k| input.keys_pressed.contains(&k);
        if self.editing() {
            let layout = LoginLayout::new();
            let action = self.registration.poll(&self.server);
            let action = if self.registration.open() { self.registration.update(&self.server,input) } else { action };
            match action {
                registration::Action::Created(name) => {
                    self.fields = [Edit::filled(name),Edit::default()];
                    self.remember = false;
                    self.reconnect = false;
                    self.resume_role = None;
                    self.focus_field(1);
                    self.message.clear();
                    return Ok(());
                }
                registration::Action::Back => {
                    self.focus_field(self.focus);
                    self.message.clear();
                    return Ok(());
                }
                registration::Action::None if self.registration.open() => return Ok(()),
                registration::Action::None => {}
            }
            if clicked(input,layout.register) {
                if self.registration.available() {
                    self.registration.enter();
                } else {
                    self.message = registration::UNAVAILABLE.into();
                }
                return Ok(());
            }
            if cfg!(windows) && clicked(input,layout.remember) {
                if self.remember && self.saved_account.as_ref() == Some(&self.fields[0].value) {
                    if accounts::password::set(&self.server,&self.fields[0].value,None).is_err() {
                        self.message = "无法清除已保存的密码".into();
                        return Ok(());
                    }
                    self.saved_account = None;
                    self.fields[1] = Edit::default();
                    self.focus_field(1);
                }
                self.remember = !self.remember;
                self.message.clear();
                return Ok(());
            }
            let mut focus = self.focus;
            if key(KeyCode::Tab) { focus ^= 1; }
            for i in 0..2 {
                if clicked(input, layout.fields[i]) { focus = i; }
            }
            if focus != self.focus { self.focus_field(focus); }
            if !input.text.is_empty() || key(KeyCode::Backspace) || key(KeyCode::Delete) {
                self.message.clear();
            }
            let before = (focus == 0).then(|| self.fields[0].value.clone());
            self.fields[focus].update(input, 51);
            if let Some(name) = before.filter(|name| name != &self.fields[0].value) {
                self.resume_role = None;
                self.reconnect = false;
                if self.saved_account.as_ref() == Some(&name) {
                    self.fields[1] = Edit::default();
                    self.remember = false;
                }
            }
            let enter = key(KeyCode::Enter) && input.text.is_empty();
            if enter || clicked(input, layout.submit) {
                if !self.validate(0) { return Ok(()); }
                if enter && focus == 0 && self.fields[1].value.is_empty() {
                    self.focus_field(1);
                    return Ok(());
                }
                if !self.validate(1) { return Ok(()); }
                let conn = Connection::connect(self.server.clone(), &self.fields[0].value, &self.fields[1].value)?;
                self.registration = Default::default();
                self.connection = Some(conn);
                if !self.remember { self.fields[1] = Edit::default(); }
                window::set_ime_enabled(false);
                self.wait(State::Auth { persist:true }, "正在连接并验证账号");
                return Ok(());
            }
            return Ok(());
        }
        let revision = self.map_revision;
        let choosing = self.state == State::Choose;
        let was_battling = self.battle.active;
        let mut step = crate::timing::UpdateTimer::new("network");
        for _ in 0..128 {
            match self.connection.as_ref().ok_or("连接已关闭")?.incoming.try_recv() {
                Ok(line) => {
                    let logging_out = self.state == State::LoggingOut;
                    let line = line?;
                    let started = std::time::Instant::now();
                    let result = self.packet(&line, resources, audio, effects);
                    crate::timing::UpdateTrace::packet(&line, started.elapsed());
                    result?;
                    if logging_out && self.state == State::Returning { effects.pending.clear(); }
                    if self.state == State::Closed { return Ok(()); }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => return Err("网络连接已关闭".into()),
            }
        }
        self.messages.flush_operations(false,self.desktop.skills.working());
        if let Some(daylight) = &mut self.daylight { daylight.update(resources); }
        step.next("heartbeat");
        let connection = self.connection.as_ref().ok_or("连接已关闭")?;
        if self.saving() {
            if get_time() > self.deadline { return Err("未收到角色保存确认".into()); }
            return Ok(());
        }
        if matches!(self.state, State::Choose | State::ConfirmDelete(_) | State::Playing) {
            if get_time() - self.pong > 60.0 { return Err("服务器心跳超时".into()); }
            if get_time() - self.ping > 15.0 {
                connection.send("Or ping".into())?;
                self.ping = get_time();
            }
        }
        if self.state == State::Playing { self.desktop.bag.poll_shortcuts(connection); }
        if self.world.is_none() { step.next("roles"); }
        if let Some(world) = &mut self.world {
            if get_time() - self.last_clock >= 60.0 {
                connection.send("DE".into())?;
                self.last_clock = get_time();
            }
            if self.battle.active {
                step.next("battle");
                let dt = if was_battling { dt } else { 0.0 };
                self.battle.update(input,connection,&self.desktop.skills,&self.desktop.pets,&self.desktop.bag,resources,dt,effects,&mut self.messages.ops)?;
                self.battle.prepare_sounds(resources,audio);
                if !self.battle.active { audio.select_scene(world.bgm); }
                return Ok(());
            }
            step.next("desktop");
            let panel_input = if revision != self.map_revision || !world.ready() {
                true
            } else if self.messages.modal() {
                false
            } else if !self.desktop.editing()
                && input.keys_pressed.contains(&KeyCode::M)
                && !input.keys_down.iter().any(|key| matches!(key, KeyCode::LeftControl | KeyCode::RightControl
                    | KeyCode::LeftShift | KeyCode::RightShift | KeyCode::LeftAlt | KeyCode::RightAlt)) {
                world.minimap.toggle();
                true
            } else {
                let empty_ground = self.desktop.bag.dragging() && !self.messages.covers_chat(input.position)
                    && world.empty_ground(input.position);
                self.desktop.update(input,connection,resources,world.stationary_tile(),audio,show_stats,&mut world.minimap,empty_ground)
            };
            step.next("world");
            world.update(dt, input, resources, effects, connection, &mut self.messages, panel_input,
                self.desktop.pets.follower().map(|(image,_)| image))?;
            if world.ready() {
                step.next("bag");
                self.desktop.bag.prepare(resources,self.desktop.pets.equipment_slot());
                step.next("gear");
                self.desktop.bag.gear.prepare_player(world,resources);
            }
        } else if let State::ConfirmDelete(id) = self.state {
            let layout = roles::Layout::new();
            if layout.cancel_delete(input) {
                self.state = State::Choose;
                self.message.clear();
            } else if clicked(input,layout.confirm) {
                if !input.keys_down.contains(&KeyCode::LeftControl) && !input.keys_down.contains(&KeyCode::RightControl) {
                    self.message = "请按住 Ctrl 键确认".into();
                } else if self.roles.get(self.selected).is_some_and(|role| role.registration == id && !role.guild_leader) {
                    connection.send(format!("Godf {}",number(id)))?;
                    self.wait(State::Deleting(id),"正在删除角色");
                } else {
                    self.state = State::Choose;
                    self.message = "角色信息已变化，请重新选择".into();
                }
            }
        } else if self.state == State::Choose {
            let idle = FrameInput::default();
            let input = if choosing { input } else { &idle };
            let layout = roles::Layout::new();
            let previous = self.selected;
            if self.creation.active() {
                if self.creation.update(input,resources) {
                    window::set_ime_enabled(false);
                    connection.send("Gp".into())?;
                    self.creation.set_trial(0);
                    self.wait(State::Checking,"正在核对角色位置");
                }
            } else if clicked(input,layout.delete) && !self.roles.is_empty() {
                let role = &self.roles[self.selected];
                if role.guild_leader {
                    self.message = "家族负责人无法删除，请先移交职务".into();
                } else {
                    self.message.clear();
                    self.state = State::ConfirmDelete(role.registration);
                }
            } else if let Some(place) = layout.create_slot(&self.roles,input) {
                self.creation.open(place,resources);
            } else if layout.update(&mut self.roles,&mut self.selected,input,resources,dt) {
                self.enter_role(self.selected)?;
            } else if self.selected != previous {
                self.message.clear();
            }
        } else if get_time() > self.deadline {
            return Err(match self.state {
                State::Auth {..} => "登录认证超时，请重试",
                State::Returning => "角色已保存，刷新角色列表超时，请重新登录",
                State::Checking => "核对角色位置超时，未提交创建",
                State::Creating => "未收到建角结果，请重新登录查看角色列表",
                State::Deleting(_) => "未收到删除结果，请重新登录核实",
                State::RefreshDeleted(_) => "删除后刷新列表超时，请重新登录核实",
                State::List if self.creation.active() => "角色已创建，请重新登录查看角色列表",
                State::List => "读取角色列表超时，请重新登录",
                _ => "服务器响应超时",
            }.into());
        }
        Ok(())
    }

    fn enter_role(&mut self, index: usize) -> Result<(),String> {
        let connection = self.connection.as_ref().ok_or("连接已关闭")?;
        connection.send(format!("emRV {} 0 0", number(self.roles[index].registration)))?;
        self.selected = index;
        self.creation = Default::default();
        self.wait(State::Entering, "正在进入世界");
        Ok(())
    }

    pub fn take_quit(&mut self) -> bool { std::mem::take(&mut self.desktop.quit) }

    pub fn request_leave(&mut self, quit: bool) -> bool {
        match self.state {
            State::LoggingOut => {
                if quit { self.state = State::Saving; }
                false
            }
            State::Saving => false,
            State::Playing | State::Loading => {
                if let Some(connection) = &self.connection {
                    match connection.send("WA".into()) {
                        Ok(()) => self.wait(if quit { State::Saving } else { State::LoggingOut }, "正在保存角色"),
                        Err(error) => self.message = error,
                    }
                }
                false
            }
            _ => true,
        }
    }

    pub fn update(&mut self, dt: f32, input: &FrameInput, resources: &mut Resources,
                  effects: &mut Effects, audio: &mut Audio, show_stats: &mut bool) -> bool {
        let back = if self.login_screen() {
            let layout = LoginLayout::new();
            clicked(input,layout.back)
        } else { self.world.is_none() && clicked(input,roles::Layout::new().back) };
        if !self.modal() && back {
            if self.request_leave(false) { return true; }
        }
        if let Err(message) = self.tick(dt, input, resources, effects, audio, show_stats) {
            if matches!(self.state, State::Playing | State::Loading) {
                let now = get_time();
                log::warn!("World connection ended: {message}; online {:.1}s, last echo {:.1}s ago, last clock queued {:.1}s ago",
                    now - self.entered_at, now - self.pong, now - self.last_clock);
            }
            let interrupted = self.saving() || matches!(self.state, State::Entering | State::Loading | State::Playing | State::Choose | State::Returning);
            if interrupted {
                self.reconnect = true;
                self.resume_role = self.roles.get(self.selected).map(|role| role.registration);
            }
            let saving = self.saving();
            self.connection = None;
            self.world = None;
            resources.select_world_palette(0);
            self.roles.clear();
            self.selected = 0;
            effects.pending.clear();
            self.messages = Messages::default();
            self.desktop = Desktop::new();
            self.battle = Battle::default();
            self.player = None;
            self.daylight = None;
            self.state = State::Form;
            self.registration.query(&self.server);
            self.creation = Default::default();
            self.message = if saving {
                format!("{message}。保存未确认，请重新登录核实")
            } else if interrupted {
                format!("{message}。可重新登录，若账号仍在线请稍后再试")
            } else { message };
            self.fields[1] = Edit::default();
            if interrupted && self.remember && self.saved_account.as_ref() == Some(&self.fields[0].value) {
                if let Ok(Some(password)) = accounts::password::get(&self.server,&self.fields[0].value) {
                    self.fields[1] = Edit::filled(password);
                }
            }
            self.focus_field(1);
            audio.select_scene(audio.config.title_bgm);
        }
        if std::mem::take(&mut self.desktop.logout) && self.state == State::Playing {
            self.request_leave(false);
        }
        self.state == State::Closed
    }

    pub fn draw(&self, ui: &Ui, resources: &Resources, audio: &Audio) {
        if let (Some(world), Some(daylight)) = (&self.world, &self.daylight) {
            if self.battle.active && self.state == State::Playing {
                self.battle.draw(ui,&self.desktop.skills,&self.desktop.pets,&self.desktop.bag,daylight);
                return;
            }
            let themed = self.desktop.themed(ui);
            let ui = &themed;
            let name = self.roles.get(self.selected).map_or("", |role| role.name.as_str());
            world.draw(ui, resources, &self.messages, name, self.desktop.status.map_titles(), self.desktop.show_names(),
                self.desktop.pets.follower().map(|(_,name)| name),daylight);
            if !self.messages.modal() && self.state == State::Playing {
                self.desktop.draw(ui,audio,resources,&world.minimap);
            }
            if !self.message.is_empty() { ui.center(&self.message, screen_height() * 0.5, 26, GOLD); }
            return;
        }
        clear_background(Color::from_rgba(17, 24, 34, 255));
        let _text = ui.text_layer();
        if self.registration.open() {
            self.registration.draw(ui,&self.server_name);
            return;
        }
        if self.login_screen() {
            let layout = LoginLayout::new();
            let first = layout.fields[0];
            ui.center("账号登录",first.y-66.0,36,WHITE);
            ui.center(&self.server_name,first.y-32.0,18,SKYBLUE);
            for (i,r) in layout.fields.iter().copied().enumerate() {
                ui.label(["账号","密码"][i],r.x-59.0,r.y+28.0,21,LIGHTGRAY);
                self.fields[i].draw(ui,r,self.editing() && self.focus == i,i == 1);
            }
            let pending = !self.editing();
            if cfg!(windows) {
                let r = layout.remember;
                let tint = if pending { GRAY } else { SKYBLUE };
                draw_rectangle_lines(r.x,r.y+7.0,16.0,16.0,2.0,tint);
                if self.remember { draw_rectangle(r.x+3.0,r.y+10.0,10.0,10.0,tint); }
                ui.label("记住密码",r.x+24.0,r.y+21.0,18,if pending { GRAY } else { LIGHTGRAY });
            }
            if pending {
                ui.center(&self.message,first.y+272.0,18,SKYBLUE);
                ui.progress(Rect::new(first.x,first.y+284.0,first.w,4.0),
                    (1.0-(self.deadline-get_time())/20.0) as f32,SKYBLUE);
            } else {
                for (i,line) in ui.wrap(&self.message,first.w+60.0,16).iter().take(3).enumerate() {
                    ui.center(line,first.y+266.0+i as f32*18.0,16,GOLD);
                }
            }
            draw_action(ui,layout.submit,if self.reconnect { "重新登录  Enter" } else { "登录  Enter" },true,21,pending);
            ui.button_sized(layout.register,"创建账号",false,21);
            ui.button_sized(layout.back,"返回选服",false,21);
            return;
        }
        let notice = if self.message.is_empty() { &self.save_warning } else { &self.message };
        if matches!(self.state, State::ConfirmDelete(_) | State::Deleting(_) | State::RefreshDeleted(_)) {
            let pending = !matches!(self.state, State::ConfirmDelete(_));
            roles::Layout::new().draw_delete(ui,&self.roles[self.selected],&self.message,pending);
        } else if self.creation.active() {
            self.creation.draw(ui,(self.state != State::Choose).then_some(self.message.as_str()));
        } else {
            roles::Layout::new().draw(ui,&self.roles,self.selected,&self.server_name,notice,self.state != State::Choose);
        }
    }
}

impl Drop for Login {
    fn drop(&mut self) { window::set_ime_enabled(false); }
}
