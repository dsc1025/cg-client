#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
use super::*;
#[cfg(all(windows, feature = "automation"))]
mod automatic;

#[derive(Default,Clone,Copy,PartialEq)]
enum List { #[default] Main, Skills, Items, Pets }

#[derive(Default)]
pub(super) struct Menu {
    owner: Option<Action>,
    list: List,
    page: usize,
    skill: Option<i32>,
    skill_page: usize,
    pending: Option<(String,String,u32)>,
}

impl Menu {
    pub(super) fn navigation(&self) -> (Option<usize>,Option<i32>,usize,bool) {
        (self.selected(),self.skill,self.page,self.pending.is_some())
    }

    pub(super) fn selected(&self) -> Option<usize> {
        match self.list {
            List::Skills => Some(2),
            List::Items => Some(3),
            List::Pets => Some(4),
            List::Main => self.pending.as_ref().map(|_| 0),
        }
    }
}

struct Window {
    kind: List,
    scale: f32,
    origin: Vec2,
}

impl Window {
    fn new(kind: List) -> Self {
        let scale = (screen_width()/640.0).min(screen_height()/480.0);
        let origin = match kind {
            List::Items | List::Pets => vec2(100.0,100.0),
            _ => vec2(25.0,122.0),
        }*scale;
        Self { kind,scale,origin }
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(self.origin.x+x*self.scale,self.origin.y+y*self.scale,w*self.scale,h*self.scale)
    }

    fn row(&self, i: usize) -> Rect {
        match self.kind {
            List::Items => self.rect(15.0+(i%5) as f32*50.0,48.0+(i/5) as f32*50.0,48.0,48.0),
            List::Pets => self.rect(15.0,28.0+i as f32*48.0,300.0,48.0),
            _ => self.rect(14.0,46.0+i as f32*16.0,207.0,16.0),
        }
    }

    fn close(&self) -> Rect {
        match self.kind {
            List::Items => self.rect(258.0,8.0,11.0,11.0),
            List::Pets => self.rect(302.0,9.0,11.0,11.0),
            _ => self.rect(222.0,9.0,11.0,11.0),
        }
    }

    fn arrow(&self, next: bool) -> Rect {
        if self.kind == List::Pets { self.rect(if next { 36.0 } else { 15.0 },173.0,18.0,18.0) }
        else { self.rect(if next { 215.0 } else { 195.0 },28.0,18.0,18.0) }
    }

    fn rows(&self) -> usize {
        match self.kind { List::Pets => 3, List::Items => 20, _ => 10 }
    }
}

struct Choice {
    name: String,
    detail: String,
    cmd: String,
    flags: Option<u32>,
    enabled: bool,
    slot: Option<i32>,
}

fn command(i: usize) -> Rect {
    let width = (screen_width()/8.0).min(88.0);
    Rect::new(screen_width()*0.5+(i as f32-4.0)*width+2.0,screen_height()-50.0,width-4.0,36.0)
}

fn entry(ui: &Ui, rect: Rect, name: &str) {
    panel::control(ui,rect,name,true,false);
}

impl Battle {
    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn command_snapshot(&self, skills: &Skills, pets: &Pets) -> Option<cg_pipe::Value> {
        use crate::automation::center;
        let action = self.action().filter(|&a| !self.blocked(a))?;
        if let Some((name,cmd,flags)) = &self.menu.pending {
            let targets = (0..20).filter(|&i| self.units[i].is_some()
                && self.target_allowed(i,action,cmd,*flags)).collect::<Vec<_>>();
            return Some(cg_pipe::json!({"pending":name,"targets":targets,"back":center(command(7))}));
        }
        let w = Window::new(self.menu.list);
        if w.kind == List::Main { return None; }
        if w.kind == List::Items {
            let cells = (0..20).map(|i|center(w.row(i))).collect::<Vec<_>>();
            return Some(cg_pipe::json!({"cells":cells,"close":center(w.close())}));
        }
        let list = self.command_list(action,skills,pets);
        let start = self.menu.page*w.rows();
        let rows = list.iter().skip(start).take(w.rows()).enumerate().map(|(i,c)|
            cg_pipe::json!({"name":c.name,"enabled":c.enabled,"slot":c.slot,"center":center(w.row(i))})
        ).collect::<Vec<_>>();
        Some(cg_pipe::json!({"rows":rows,"skill":self.menu.skill,"page":self.menu.page,
            "next":(start+w.rows()<list.len()).then(||center(w.arrow(true))),
            "previous":(start>0).then(||center(w.arrow(false))),"close":center(w.close()),
            "recall":(w.kind==List::Pets && self.has_active_pet(pets)).then(||center(w.rect(258.0,173.0,57.0,17.0)))}))
    }

    pub(super) fn main_panel_visible(&self) -> bool {
        self.action().is_some_and(|a| !self.blocked(a) && self.menu.owner == Some(a))
    }

    pub(super) fn pet_position(&self) -> usize {
        if self.flags & 0x10000 != 0 && self.mount.is_some() { self.me }
        else { self.me/10*10+(self.me+5)%10 }
    }

    fn command_list(&self, action: Action, skills: &Skills, pets: &Pets) -> Vec<Choice> {
        let available = |slot: usize, cost: i32| self.units[slot].as_ref()
            .is_none_or(|u| u.max_mp == 0 || u.mp >= cost.max(0) as u32);
        if action == Action::Pet {
            let pos = self.pet_position();
            return pets.battle_skills().iter().map(|s| {
                let guard = s.id == 7400;
                Choice {
                    name:format!("{}   MP {}",s.name,s.cost), detail:s.description.clone(),
                    cmd:if guard { format!("W|{:X}|{pos:X}",s.slot) } else { format!("W|{:X}",s.slot) },
                    flags:(!guard).then_some(s.flags), slot:None,
                    enabled:s.slot < 32 && self.masks[1] & (1 << s.slot) != 0 && available(pos,s.cost),
                }
            }).collect();
        }
        if self.menu.list == List::Pets {
            return (0..5).filter_map(|i| {
                let (name,v,state) = pets.battle_pet(i)?;
                Some(Choice {
                    name:format!("{name}   Lv.{}   {state}",v[9]),
                    detail:format!("HP {}/{}     MP {}/{}",v[3],v[4],v[5],v[6]),
                    cmd:format!("M|{i:X}"), flags:None, slot:None,
                    enabled:v[3] > 0 && v[24] == 1,
                })
            }).collect();
        }
        let allowed = |slot: i32| (0..32).contains(&slot) && self.masks[0] & (1 << slot) != 0;
        if let Some(slot) = self.menu.skill {
            return skills.battle_grades(slot).enumerate().map(|(grade,(name,desc,level,cost,enabled,flags))| Choice {
                name:format!("Lv.{level}  {name}   MP {cost}"), detail:desc.into(),
                cmd:format!("S|{slot:X}|{grade:X}"), flags:Some(flags), slot:None,
                enabled:enabled && allowed(slot) && available(self.me,cost),
            }).collect();
        }
        skills.battle_skills().map(|(slot,name,level,enabled)| Choice {
            name:format!("{name}   Lv.{level}"), detail:String::new(), cmd:String::new(),
            flags:None, slot:Some(slot), enabled:enabled && allowed(slot),
        }).collect()
    }

    fn target_allowed(&self, i: usize, action: Action, cmd: &str, flags: u32) -> bool {
        let Some(unit) = &self.units[i] else { return false };
        if cmd == "H" { return i/10 != self.me/10 && !unit.dead(); }
        if flags & 1 == 0 { return true; }
        if unit.dead() && flags & 2 == 0 { return false; }
        if flags & 0x83c == 0 { return true; }
        let pet = action == Action::Pet;
        let companion = self.me/10*10+(self.me+5)%10;
        let actor = if pet { self.pet_position() } else { self.me };
        let partner = if pet { self.me } else { companion };
        if i/10 != self.me/10 { return flags & 32 != 0; }
        if i == actor || i == partner {
            return (i == actor && flags & 8 != 0) || (i == partner && flags & 4 != 0);
        }
        flags & 16 != 0 || (flags & 0x800 != 0 && unit.status & 4 != 0)
    }

    pub(super) fn highlighted(&self, i: usize) -> bool {
        let Some(t) = self.target else { return false };
        let Some((_,_,flags)) = &self.menu.pending else { return false };
        if self.action().is_none() { return false; }
        if i == t { return true; }
        if flags & 64 != 0 || self.units[i].as_ref().is_none_or(|u| u.dead() && flags & 2 == 0) {
            return false;
        }
        if flags & 128 != 0 {
            let columns = [0i32,-1,1,-2,2];
            return i/10 == t/10 && (i%5 == t%5 ||
                (i/5 == t/5 && (columns[i%5]-columns[t%5]).abs() == 1));
        }
        if flags & 256 != 0 { return i/10 == t/10; }
        flags & 512 != 0
    }

    pub(super) fn command_input(&mut self, input: &FrameInput, connection: &Connection,
        action: Action, skills: &Skills, pets: &Pets, bag: &Bag, resources: &mut Resources,
        dt: f32) -> Result<(),String> {
        let pet = action == Action::Pet;
        let opened = self.menu.owner != Some(action);
        if opened {
            self.menu = Menu { owner: Some(action), ..Default::default() };
            if pet { self.menu.list = List::Skills; }
            self.notice.clear();
            self.target = None;
        }
        if self.main_panel_visible() {
            self.prepare_panel(action,opened,dt,skills,pets,bag);
        }
        let window = Window::new(self.menu.list);
        if input.right.pressed || input.keys_pressed.contains(&KeyCode::Escape)
            || (self.menu.pending.is_none() && self.menu.list != List::Main && clicked(input,window.close())) {
            if self.menu.pending.take().is_none() {
                if self.menu.skill.take().is_some() {
                    self.menu.page = self.menu.skill_page;
                } else {
                    self.menu.list = List::Main;
                    self.menu.page = 0;
                }
            }
            self.target = None;
            self.notice.clear();
            return Ok(());
        }
        if pet && self.panel.contains(input.position.into()) {
            self.target = None;
            if clicked(input,self.panel.pet_button()) {
                if self.menu.pending.take().is_none() {
                    self.menu.list = if self.menu.list == List::Main { List::Skills } else { List::Main };
                }
                self.notice.clear();
            }
            return Ok(());
        }
        if !pet && self.panel.contains(input.position.into()) {
            self.target = None;
            self.notice.clear();
            let Some(i) = self.panel_click(input) else { return Ok(()) };
            let selected = self.menu.selected() == Some(i);
            if selected && self.menu.pending.take().is_some() { return Ok(()); }
            self.menu = Menu { owner:Some(action), ..Default::default() };
            if selected { return Ok(()); }
            match i {
                0 => self.menu.pending = Some(("攻击".into(),"H".into(),64)),
                1 => return self.submit(connection,action,"G"),
                2 => self.menu.list = List::Skills,
                3 => {
                    self.menu.list = List::Items;
                    for i in 0..20 {
                        if let Some((_,_,Some(key),_)) = bag.battle_item(i) {
                            self.panel.textures.prepare_icon(key,resources);
                        }
                    }
                }
                4 => self.menu.list = List::Pets,
                5 => return self.submit(connection,action,"P"),
                6 => return self.submit(connection,action,"E"),
                7 => return self.submit(connection,action,if self.transformed { "R|0" } else { "R|1" }),
                _ => {}
            }
            return Ok(());
        }
        if let Some((_,cmd,flags)) = &self.menu.pending {
            if clicked(input,command(7)) {
                self.menu.pending = None;
                self.target = None;
                self.notice.clear();
                return Ok(());
            }
            let mouse = input.position.into();
            let field = Field::new(self.display_me);
            let (dx,dy) = input.movement;
            let highlighted = self.target.filter(|&i| input.left.pressed
                && dx*dx+dy*dy <= 16.0 && self.target_allowed(i,action,cmd,*flags));
            let hit = if command(7).contains(mouse) { None }
                else { highlighted.or_else(|| self.pick(&field,mouse,|_| true)) };
            self.target = hit.and_then(|i| {
                if self.target_allowed(i,action,cmd,*flags) { Some(i) }
                else { self.pick(&field,mouse,|j| self.target_allowed(j,action,cmd,*flags)) }
            });
            if hit.is_some() || input.left.pressed {
                self.notice.clear();
                if hit.is_none() {
                    self.notice.push_str("未选中目标，请点击角色或脚下");
                } else if self.target.is_none() {
                    self.notice.push_str(if cmd == "H" { "请选择存活的敌方目标" } else { "无法选择该对象" });
                }
            }
            if !input.left.pressed { return Ok(()); }
            let Some(t) = self.target else { return Ok(()) };
            let target = if flags & 64 != 0 { t } else if flags & 128 != 0 { t+20 }
                else if flags & 256 != 0 { 40+t/10 } else if flags & 512 != 0 { 42 } else { t };
            let command = format!("{cmd}|{target:X}");
            return self.submit(connection,action,&command);
        }
        if pet && clicked(input,command(7)) { return self.submit(connection,action,"W|FF"); }
        if self.menu.list == List::Main { return Ok(()); }
        if self.menu.list == List::Items {
            for i in 0..20 {
                if !clicked(input,window.row(i)) { continue; }
                if let Some((name,_,_,Some(flags))) = bag.battle_item(i) {
                    let cmd = format!("I|{:X}",i+8);
                    if flags & 0x3c0 == 0x200 {
                        return self.submit(connection,action,&format!("{cmd}|2A"));
                    }
                    self.menu.pending = Some((name.into(),cmd,flags));
                }
                break;
            }
            return Ok(());
        }
        if self.menu.list == List::Pets && clicked(input,window.rect(258.0,173.0,57.0,17.0))
            && self.has_active_pet(pets) {
            return self.submit(connection,action,"M|FF");
        }
        if self.menu.skill.is_some() && clicked(input,window.rect(16.0,28.0,50.0,17.0)) {
            self.menu.skill = None;
            self.menu.page = self.menu.skill_page;
            return Ok(());
        }
        let list = self.command_list(action,skills,pets);
        let rows = window.rows();
        let last = list.len().saturating_sub(1)/rows;
        if clicked(input,window.arrow(false)) || input.wheel.1 > 0.0 {
            self.menu.page = self.menu.page.saturating_sub(1);
        } else if clicked(input,window.arrow(true)) || input.wheel.1 < 0.0 {
            self.menu.page += 1;
        }
        self.menu.page = self.menu.page.min(last);
        for (i,item) in list.into_iter().skip(self.menu.page*rows).take(rows).enumerate() {
            if !item.enabled || !clicked(input,window.row(i)) { continue; }
            if let Some(slot) = item.slot {
                self.menu.skill = Some(slot);
                self.menu.skill_page = self.menu.page;
                self.menu.page = 0;
                break;
            }
            let Some(flags) = item.flags else { return self.submit(connection,action,&item.cmd) };
            if flags & 0x3c0 == 0x200 {
                return self.submit(connection,action,&format!("{}|2A",item.cmd));
            }
            if flags & 1 == 0 {
                let pos = if pet { self.pet_position() } else { self.me };
                return self.submit(connection,action,&format!("{}|{pos:X}",item.cmd));
            }
            self.menu.pending = Some((item.name,item.cmd,flags));
            break;
        }
        Ok(())
    }

    fn has_active_pet(&self, pets: &Pets) -> bool {
        (0..5).any(|i| pets.battle_pet(i).is_some_and(|(_,v,_)| v[24] & 3 == 2))
    }

    pub(super) fn draw_commands(&self, ui: &Ui, action: Action, skills: &Skills, pets: &Pets, bag: &Bag) {
        let pet = action == Action::Pet;
        let y = screen_height()-69.0;
        if let Some((name,_,_)) = &self.menu.pending {
            let prompt = if self.notice.is_empty() { "请选择对象" } else { &self.notice };
            panel::message(ui,&format!("{name}　{prompt}"),y);
            entry(ui,command(7),"返回");
        } else {
            if pet { entry(ui,command(7),"跳过"); }
            if self.menu.list != List::Main {
                ui.flush_text();
                let w = Window::new(self.menu.list);
                let (width,height,title) = match w.kind {
                    List::Items => (276.0,253.0,"战斗物品"),
                    List::Pets => (320.0,203.0,"召唤宠物"),
                    _ if pet => (241.0,258.0,"宠物技能"),
                    _ if self.menu.skill.is_some() => (241.0,258.0,"选择招式"),
                    _ => (241.0,258.0,"人物技能"),
                };
                panel::frame(ui,w.rect(0.0,0.0,width,height),title,24.0*w.scale);
                entry(ui,w.close(),"×");
                if w.kind == List::Items { self.draw_items(ui,&w,bag); }
                else { self.draw_list(ui,&w,action,skills,pets); }
            }
        }
        if self.menu.owner == Some(action) { self.draw_panel(ui); }
    }

    fn draw_items(&self, ui: &Ui, w: &Window, bag: &Bag) {
        let mouse = mouse_position().into();
        let mut hover = None;
        let size = (12.0*w.scale) as u16;
        let occupied = (0..20).filter(|&i| bag.battle_item(i).is_some()).count();
        panel::center(ui,w.rect(15.0,26.0,248.0,19.0),&format!("背包   {occupied} / 20"),panel::MUTED);
        for i in 0..20 {
            let r = w.row(i);
            panel::inset(r);
            let Some((name,count,key,flags)) = bag.battle_item(i) else { continue };
            let color = if flags.is_some() { WHITE } else { GRAY };
            if let Some(icon) = key.and_then(|key| self.panel.textures.get(key)) {
                let tex = &icon.texture;
                let scale = w.scale.min(r.w/tex.width()).min(r.h/tex.height());
                let dest = vec2(tex.width(),tex.height())*scale;
                draw_texture_ex(tex,r.x+(r.w-dest.x)*0.5,r.y+(r.h-dest.y)*0.5,color,
                    DrawTextureParams { dest_size:Some(dest), ..Default::default() });
            } else {
                panel::center(ui,r,&format!("{name:.4}"),if flags.is_some() { panel::INK } else { panel::MUTED });
            }
            if count > 1 {
                let text = count.to_string();
                let width = ui.width(&text,size)+5.0;
                draw_rectangle(r.x+r.w-width-1.0,r.y+r.h-size as f32-5.0,width,size as f32+4.0,panel::INK);
                ui.label(&text,r.x+r.w-width+1.0,r.y+r.h-4.0,size,WHITE);
            }
            if r.contains(mouse) {
                hover = Some(i);
                draw_rectangle_lines(r.x,r.y,r.w,r.h,2.0,if flags.is_some() { GOLD } else { GRAY });
            }
        }
        if let Some(i) = hover { bag.battle_tooltip(ui,i); }
    }

    fn draw_list(&self, ui: &Ui, w: &Window, action: Action, skills: &Skills, pets: &Pets) {
        let list = self.command_list(action,skills,pets);
        let rows = w.rows();
        let pages = list.len().div_ceil(rows).max(1);
        let mouse = mouse_position().into();
        let size = (12.0*w.scale) as u16;
        let label = |text: &str,x: f32,y: f32,color: Color| {
            ui.label(text,w.origin.x+x*w.scale,w.origin.y+y*w.scale,size,color);
        };
        if w.kind == List::Pets {
            panel::control(ui,w.rect(258.0,173.0,57.0,17.0),"收回",self.has_active_pet(pets),false);
            for i in 0..rows { panel::inset(w.row(i)); }
        } else {
            panel::inset(w.rect(12.0,45.0,211.0,162.0));
            panel::inset(w.rect(12.0,210.0,217.0,39.0));
            for i in (1..rows).step_by(2) {
                let r = w.row(i);
                draw_rectangle(r.x.round(),r.y.round(),r.w.round(),r.h.round(),Color::from_hex(0xefe7cf));
            }
            if self.menu.skill.is_some() { entry(ui,w.rect(16.0,28.0,50.0,17.0),"返回"); }
        }
        if pages > 1 {
            for next in [false,true] {
                let r = w.arrow(next);
                let enabled = if next { self.menu.page+1 < pages } else { self.menu.page > 0 };
                panel::control(ui,r,if next { ">" } else { "<" },enabled,false);
            }
            label(&format!("{} / {pages}",self.menu.page+1),104.0,if w.kind == List::Pets { 186.0 } else { 41.0 },panel::INK);
        }
        if list.is_empty() { label("暂无可用选项",65.0,100.0,panel::MUTED); }
        for (i,item) in list.iter().skip(self.menu.page*rows).take(rows).enumerate() {
            let r = w.row(i);
            let hover = r.contains(mouse);
            let color = if !item.enabled { Color::from_hex(0x898579) } else { panel::INK };
            if hover && item.enabled {
                draw_rectangle(r.x.round(),r.y.round(),r.w.round(),r.h.round(),Color::from_hex(0xcee0bc));
            }
            let mut font = size;
            while font > 10 && ui.width(&item.name,font) > r.w-8.0 { font -= 1; }
            let line = ui.wrapped_lines(&item.name,r.w-8.0,font).next().unwrap_or_default();
            ui.label(line,r.x+4.0,r.y+13.0*w.scale,font,color);
            if w.kind == List::Pets {
                ui.label(&item.detail,r.x+4.0,r.y+34.0*w.scale,size,color);
            } else if hover {
                for (j,line) in ui.wrapped_lines(&item.detail,211.0*w.scale,size).take(2).enumerate() {
                    label(line,16.0,224.0+j as f32*15.0,panel::INK);
                }
            }
        }
    }
}
