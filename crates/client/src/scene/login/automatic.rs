use super::*;
use crate::scene::{Scene, SceneManager};
use cg_pipe::{RoleTarget, Session, Value, json};
use std::time::{Duration, Instant};

enum Stage {
    Start(Session),
    List(RoleTarget),
    Returning(i32),
    Entering(i32),
}

pub(crate) struct SessionJob {
    stage: Stage,
    started: Instant,
    entered_ms: u128,
}

fn find_role(login: &Login, target: &RoleTarget) -> Result<usize,&'static str> {
    let mut found = login.roles.iter().enumerate().filter(|(_,role)| match target {
        RoleTarget::Slot(n) => n.checked_sub(1) == Some(role.place),
        RoleTarget::Name(name) => !name.is_empty() && role.name == *name,
    });
    let index = found.next().ok_or("role not found")?.0;
    if found.next().is_some() { return Err("ambiguous role"); }
    Ok(index)
}

impl SessionJob {
    pub(crate) fn new(plan: Session) -> Self {
        Self { stage:Stage::Start(plan), started:Instant::now(), entered_ms:0 }
    }

    pub(crate) fn tick(&mut self, scenes: &mut SceneManager, input: &mut FrameInput)
        -> Result<Option<Value>, &'static str> {
        if self.started.elapsed() >= Duration::from_secs(45) { return Err("session timeout; check scene"); }
        if scenes.transition.active() { return Ok(None); }
        if let Stage::Start(Session::Login {server,..}) = &self.stage {
            match &scenes.current {
                Scene::Title {..} | Scene::Servers => {
                    scenes.servers.automation_server(*server)?;
                    input.keys_pressed.insert(KeyCode::Enter);
                    return Ok(None);
                }
                Scene::Login(login) if server.is_some() => {
                    if scenes.servers.automation_server(*server)? != login.server.as_str() {
                        return Err("wrong server");
                    }
                }
                _ => {}
            }
        }
        let Scene::Login(login) = &mut scenes.current else { return Err("unexpected scene"); };
        let index = match &mut self.stage {
            Stage::Start(Session::Login {account,password,role,..}) => {
                if !login.editing() || login.modal() { return Err("requires login form"); }
                if account.is_empty() || account.len() > Connection::LOGIN_LIMITS[0] ||
                    account.chars().any(|c| c.is_whitespace() || c.is_control()) {
                    return Err("invalid account");
                }
                let secret = match password.take() {
                    Some(value) => value,
                    None => accounts::password::get(&login.server,account)
                        .map_err(|_|"credential read failed")?.ok_or("no saved password")?,
                };
                if secret.chars().any(char::is_control) { return Err("invalid password"); }
                let conn = Connection::connect(login.server.clone(),account,&secret)
                    .map_err(|_|"invalid credentials or connection failed")?;
                login.fields = [Edit::filled(std::mem::take(account)),Edit::default()];
                login.remember = false;
                login.saved_account = None;
                login.reconnect = false;
                login.resume_role = None;
                login.registration = Default::default();
                login.connection = Some(conn);
                window::set_ime_enabled(false);
                login.wait(State::Auth { persist:false }, "正在连接并验证账号");
                self.stage = Stage::List(std::mem::replace(role,RoleTarget::Slot(0)));
                return Ok(None);
            }
            Stage::Start(Session::Select(target)) => {
                if login.state != State::Choose || login.modal() { return Err("requires role selection"); }
                find_role(login,target)?
            }
            Stage::Start(plan) => {
                if login.state != State::Playing || login.modal() ||
                    login.world.as_ref().and_then(Online::stationary_tile).is_none() ||
                    login.snapshot(cg_pipe::Topic::Social)?["trade"].is_number() {
                    return Err("requires idle map outside trade, battle and dialogs");
                }
                let current = login.roles.get(login.selected).ok_or("unknown current role")?;
                if current.name != login.desktop.status.automation_name() { return Err("role mismatch"); }
                let id = match plan {
                    Session::Relogin => current.registration,
                    Session::Switch(target) => {
                        let id = login.roles[find_role(login,target)?].registration;
                        if id == current.registration { return Err("already playing this role"); }
                        id
                    }
                    _ => return Err("unexpected session"),
                };
                login.request_leave(false);
                if login.state != State::LoggingOut { return Err("save request failed"); }
                self.stage = Stage::Returning(id);
                return Ok(None);
            }
            Stage::List(target) => match login.state {
                State::Auth {..} | State::List => return Ok(None),
                State::Choose if !login.modal() => find_role(login,target)?,
                _ => return Err("login or role list failed; check client"),
            },
            Stage::Returning(id) => match login.state {
                State::LoggingOut | State::Returning => return Ok(None),
                State::Choose if !login.modal() => login.roles.iter()
                    .position(|r| r.registration == *id).ok_or("role missing after save")?,
                _ => return Err("save or role refresh failed; verify before retry"),
            },
            Stage::Entering(id) => {
                match login.state {
                    State::Entering | State::Loading => return Ok(None),
                    State::Playing if !login.battle.active => {}
                    _ => return Err("map entry interrupted"),
                }
                let role = login.roles.get(login.selected).ok_or("unknown selected role")?;
                let name = login.desktop.status.automation_name();
                if name.is_empty() || !login.world.as_ref().is_some_and(Online::ready) { return Ok(None); }
                if role.registration != *id || role.name != name { return Err("entered role mismatch"); }
                let map = login.snapshot(cg_pipe::Topic::Map)?;
                let pos = &map["player"];
                if !pos["x"].is_number() || !pos["y"].is_number() { return Ok(None); }
                return Ok(Some(json!({
                    "completed":true,"scene":"Map","character":name,"role":role.place+1,
                    "map":map["name"],"group":map["group"],"floor":map["floor"],
                    "x":pos["x"],"y":pos["y"],"enter_request_ms":self.entered_ms,
                    "elapsed_ms":self.started.elapsed().as_millis()
                })));
            }
        };
        let id = login.roles[index].registration;
        login.enter_role(index).map_err(|_|"role entry request failed")?;
        self.entered_ms = self.started.elapsed().as_millis();
        self.stage = Stage::Entering(id);
        Ok(None)
    }
}
