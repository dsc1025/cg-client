use macroquad::{miniquad::window, prelude::*};
use super::{Player, accept, cancel};
use crate::{input::FrameInput, network::{Connection, number}, ui::{Edit, Ui, clicked, page_step, CONTENT_TOP, PADDING}};

const PAGE: usize = 12;

struct Title {
    slot: i32,
    name: String,
    order: i32,
}

enum Change {
    Custom(String),
    Select(i32),
    Delete(i32),
}

#[derive(Default)]
pub(super) struct Titles {
    pub open: bool,
    list: Vec<Title>,
    page: usize,
    selected: Option<i32>,
    edit: Option<Edit>,
    deleting: bool,
    pending: Option<(Change,f64,bool)>,
    notice: String,
}

fn edit_box(p: Rect) -> Rect {
    Rect::new(p.x+PADDING,p.y+CONTENT_TOP+24.0,p.w-2.0*PADDING-100.0,42.0)
}

fn modify(p: Rect) -> Rect {
    Rect::new(p.x+p.w-PADDING-92.0,edit_box(p).y+4.0,92.0,34.0)
}

fn row(p: Rect, i: usize) -> Rect {
    let w = (p.w-2.0*PADDING+8.0)*0.5;
    Rect::new(p.x+PADDING+(i%2) as f32*w,p.y+CONTENT_TOP+108.0+(i/2) as f32*35.0,w-8.0,31.0)
}

fn arrow(p: Rect, right: bool) -> Rect {
    Rect::new(p.x+p.w-PADDING-if right { 36.0 } else { 134.0 },p.y+CONTENT_TOP+69.0,36.0,30.0)
}

fn action(p: Rect, i: usize) -> Rect {
    Rect::new(p.x+PADDING+i as f32*106.0,cancel(p).y,98.0,36.0)
}

impl Titles {
    pub fn editing(&self) -> bool { self.edit.is_some() || self.deleting }

    pub fn receive(&mut self, text: &str) -> Option<()> {
        let mut fields = text.split('|');
        let mut list = Vec::new();
        for slot in 0..48 {
            let Some(name) = fields.next() else { break };
            let order = fields.next()?;
            let id = fields.next()?;
            if name.is_empty() && order.is_empty() && id.is_empty() { continue; }
            id.parse::<i32>().ok()?;
            list.push(Title { slot, name: name.replace("\\z","|").replace("\\c",",").replace("\\y","\\"),
                order: order.parse().ok()? });
        }
        if fields.next().is_some() { return None; }
        list.sort_by_key(|t| t.order);
        self.list = list;
        if self.deleting { self.notice = "称号列表已更新，请重新选择".into(); }
        self.deleting = false;
        self.selected = None;
        self.page = self.page.min(self.list.len().saturating_sub(1)/PAGE);
        Some(())
    }

    pub fn acknowledge(&mut self, mask: i32, player: &Player) -> Option<String> {
        let (change,_,_) = self.pending.as_ref()?;
        let success = match change {
            Change::Custom(name) if mask & 0x40000000 != 0 => player.title == *name,
            Change::Select(slot) if mask & 0x10000000 != 0 => player.basic[27] == Some(*slot),
            Change::Delete(slot) if mask & 0x10000000 != 0 => !self.list.iter().any(|t| t.slot == *slot),
            _ => return None,
        };
        let (change,sent,changed) = self.pending.take()?;
        self.notice = if success { "称号已更新" } else { "称号未变更" }.into();
        if !success || !changed || get_time()-sent > 10.0 { return None; }
        Some(match change {
            Change::Custom(name) if name.is_empty() => "已清除自定称号。".into(),
            Change::Custom(name) => format!("自定称号已改为「{name}」。"),
            Change::Select(-1) => "已取消特殊称号。".into(),
            Change::Select(_) => self.active(player).map_or_else(|| "已切换特殊称号。".into(),
                |name| format!("已使用称号「{name}」。")),
            Change::Delete(_) => "已删除特殊称号。".into(),
        })
    }

    pub fn active(&self, player: &Player) -> Option<&str> {
        self.list.iter().find(|t| Some(t.slot) == player.basic[27]).map(|t| t.name.as_str())
    }

    pub fn current(&self, player: &Player) -> String {
        format!("特殊称号  {}",self.active(player).unwrap_or("无"))
    }

    pub fn show(&mut self, active: Option<i32>) {
        self.open = true;
        self.notice.clear();
        self.selected = active.filter(|&s| s >= 0);
        self.page = self.list.iter().position(|t| Some(t.slot) == self.selected).unwrap_or(0)/PAGE;
    }

    fn cancel_edit(&mut self) {
        if self.edit.take().is_some() { window::set_ime_enabled(false); }
        self.deleting = false;
    }

    pub fn close(&mut self) {
        self.cancel_edit();
        self.open = false;
    }

    fn send(&mut self, change: Change, connection: &Connection, player: &Player) {
        let line = match &change {
            Change::Custom(name) => format!("ACwB {}",name.replace('\\',"\\\\").replace(' ',"\\S")),
            Change::Select(slot) => format!("zGp {}",number(*slot)),
            Change::Delete(slot) => format!("tj {}",number(*slot)),
        };
        match connection.send(line) {
            Ok(()) => {
                self.cancel_edit();
                let changed = match &change {
                    Change::Custom(name) => player.title != *name,
                    Change::Select(slot) => player.basic[27] != Some(*slot),
                    Change::Delete(_) => true,
                };
                self.pending = Some((change,get_time(),changed));
                self.notice.clear();
            }
            Err(error) => self.notice = error,
        }
    }

    pub fn update(&mut self, p: Rect, input: &FrameInput, connection: &Connection, player: &Player) {
        if self.pending.as_ref().is_some_and(|(_,t,_)| get_time()-*t > 10.0) {
            self.pending = None;
            self.notice = "未收到称号更新，请核对当前称号".into();
        }
        if input.keys_pressed.contains(&KeyCode::Escape) || clicked(input,cancel(p)) {
            if self.editing() { self.cancel_edit(); self.notice.clear(); } else { self.close(); }
            return;
        }
        if self.pending.is_some() { return; }
        if let Some(edit) = &mut self.edit {
            edit.update(input,31);
            if clicked(input,accept(p)) || (input.keys_pressed.contains(&KeyCode::Enter) && input.text.is_empty()) {
                let name = edit.value.trim().to_owned();
                if name.len() > 31 || name.contains('|') || name.chars().any(char::is_control) {
                    self.notice = "最多 31 个 UTF-8 字节，不能含竖线或控制符".into();
                } else { self.send(Change::Custom(name),connection,player); }
            }
            return;
        }
        if self.deleting {
            if clicked(input,accept(p)) {
                if let Some(slot) = self.selected { self.send(Change::Delete(slot),connection,player); }
            }
            return;
        }
        if !p.contains(input.position.into()) { return; }
        let step = page_step(input, if clicked(input,arrow(p,true)) { 1 }
            else if clicked(input,arrow(p,false)) { -1 } else { 0 });
        let page = self.page.saturating_add_signed(step).min(self.list.len().saturating_sub(1)/PAGE);
        if self.page != page { self.page = page; self.selected = None; }
        if clicked(input,modify(p)) {
            self.edit = Some(Edit::filled(player.title.clone()));
            window::set_ime_enabled(true);
            self.notice.clear();
        } else if clicked(input,action(p,1)) && player.basic[27].is_some_and(|s| s >= 0) {
            self.send(Change::Select(-1),connection,player);
        } else if let Some(i) = (0..PAGE).find(|&i| clicked(input,row(p,i))) {
            self.selected = self.list.get(self.page*PAGE+i).map(|t| t.slot);
            self.notice.clear();
        } else if let Some(slot) = self.selected {
            if clicked(input,action(p,0)) { self.send(Change::Select(slot),connection,player); }
            if clicked(input,action(p,2)) {
                if let Some(title) = self.list.iter().find(|t| t.slot == slot) {
                    self.deleting = true;
                    self.notice = format!("确定删除「{}」？此操作无法撤销。",title.name);
                }
            }
        }
    }

    pub fn draw(&self, ui: &Ui, p: Rect, player: &Player) {
        let x = p.x+PADDING;
        let y = p.y+CONTENT_TOP;
        ui.label("自定称号",x,y+16.0,18,SKYBLUE);
        if let Some(edit) = &self.edit {
            edit.draw(ui,edit_box(p),true,false);
            ui.label(&format!("{}/31 字节",edit.value.len()),modify(p).x,y+50.0,16,WHITE);
        } else {
            ui.label(if player.title.is_empty() { "无" } else { &player.title },x,y+51.0,18,WHITE);
            ui.button_sized(modify(p),"修改",false,17);
        }
        ui.label(&self.current(player),x,y+90.0,18,SKYBLUE);
        if self.list.len() > PAGE {
            ui.button(arrow(p,false),"<",false);
            ui.button(arrow(p,true),">",false);
            ui.label(&format!("{}/{}",self.page+1,self.list.len().div_ceil(PAGE)),arrow(p,false).x+47.0,y+91.0,17,WHITE);
        }
        if self.list.is_empty() { ui.label("尚未获得特殊称号",x,y+144.0,18,LIGHTGRAY); }
        for (i,t) in self.list.iter().skip(self.page*PAGE).take(PAGE).enumerate() {
            let active = Some(t.slot) == player.basic[27];
            let label = format!("{}{}",if active { "使用中  " } else { "" },t.name);
            let rect = row(p,i);
            ui.button_sized(rect,&label.chars().take(((rect.w-10.0)/17.0) as usize).collect::<String>(),
                Some(t.slot) == self.selected,17);
        }
        let hint = if self.pending.is_some() { "等待服务器确认" }
            else if !self.notice.is_empty() { &self.notice }
            else if self.edit.is_some() { "留空保存可清除自定称号" } else { "" };
        ui.label(hint,x,y+343.0,16,GOLD);
        if self.editing() {
            ui.button_sized(accept(p),if self.deleting { "删除" } else { "保存" },true,18);
        } else if self.pending.is_none() {
            if self.selected.is_some() {
                ui.button_sized(action(p,0),"设置称号",true,17);
                ui.button_sized(action(p,2),"删除称号",false,17);
            }
            if player.basic[27].is_some_and(|s| s >= 0) { ui.button_sized(action(p,1),"取消佩戴",false,17); }
        }
        ui.button_sized(cancel(p),if self.editing() { "取消" } else { "返回" },false,18);
    }
}
