use super::{Messages, operations::Operations};
use crate::network::integer;
use macroquad::prelude::*;

#[derive(Default)]
pub(super) struct Social {
    party: [Option<(i32,String)>;5],
    joined: bool,
    contacts: Vec<Option<(String,bool)>>,
    request: Option<String>,
    trade: Option<i32>,
    pub(super) bank: Option<Bank>,
}

fn decode(value: &str) -> String {
    let mut name = String::new();
    super::super::bag::append_field(&mut name,value);
    name
}

impl Messages {
    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn social_snapshot(&self) -> cg_pipe::Value {
        let s = &self.social;
        let bank = s.bank.as_ref().map(|b|cg_pipe::json!({"gold":b.gold,"slots":b.slots}));
        cg_pipe::json!({"joined":s.joined,"party":s.party,"trade":s.trade,"bank":bank})
    }

    pub(in crate::scene) fn social_packet(&mut self, op: &str, rest: &str, player: i32) -> Option<()> {
        let state = &mut self.social;
        let (code,body) = rest.split_once(' ').unwrap_or((rest,""));
        match op {
            "JJQj" => {
                let i = usize::try_from(integer(code)?).ok()?;
                let leader = state.party[0].as_ref().is_some_and(|m| m.0 == player);
                let slot = state.party.get_mut(i)?;
                if body == "0|" {
                    let (id,name) = slot.take()?;
                    if id != player && (leader || state.joined) {
                        self.ops.action(format!("「{name}」离开了队伍。"),SKYBLUE);
                    }
                } else {
                    let mut fields = body.strip_prefix("1|")?.splitn(6,'|');
                    let id = fields.next()?.parse::<i32>().ok()?;
                    let name = fields.nth(4)?.trim_end_matches('|');
                    if name.is_empty() { return None; }
                    let old = slot.replace((id,name.to_owned()));
                    if i != 0 && id != player && (leader || state.joined) && old.is_none_or(|m| m.0 != id) {
                        self.ops.action(format!("「{name}」加入了队伍。"),SKYBLUE);
                    }
                }
            }
            "bNY" => match (integer(code)?,integer(body)?) {
                (1,1) if !state.joined => {
                    state.joined = true;
                    let text = state.party[0].as_ref().map_or_else(|| "已加入队伍。".into(),
                        |(_,name)| format!("已加入「{name}」的队伍。"));
                    self.ops.action(text,SKYBLUE);
                }
                (0,1) => {
                    if state.joined || state.party.iter().skip(1).any(Option::is_some) {
                        self.ops.action("已离开队伍。".into(),SKYBLUE);
                    }
                    state.party = Default::default();
                    state.joined = false;
                }
                _ => {}
            },
            "gnxd" => {
                let fields: Vec<_> = rest.split('|').collect();
                if fields.len() % 7 != 0 || fields.len() > 60*7 { return None; }
                let mut contacts = Vec::new();
                for row in fields.chunks_exact(7) {
                    contacts.push(match row[0] {
                        "" => None,
                        "1" => Some((decode(row[1]),row[5].parse::<i32>().ok()? > 0)),
                        _ => return None,
                    });
                }
                for (old,new) in state.contacts.iter().zip(&contacts) {
                    if let (Some((name,_)),None) = (old,new) {
                        self.ops.action(format!("已删除「{name}」的名片。"),SKYBLUE);
                    }
                }
                state.contacts = contacts;
            }
            "vI" => {
                let i = usize::try_from(integer(code)?).ok()?;
                if i >= 60 { return None; }
                let fields: Vec<_> = body.split('|').collect();
                if fields.len() < 8 || fields[0] != "1" || fields[1].is_empty() { return None; }
                let name = decode(fields[1]);
                let online = fields[5].parse::<i32>().ok()? > 0;
                if state.contacts.len() <= i { state.contacts.resize(i+1,None); }
                let old = state.contacts[i].replace((name.clone(),online));
                if fields[7] == "1" && old.as_ref().is_none_or(|c| c.0 != name) {
                    self.ops.action(format!("已收录「{name}」的名片。"),GREEN);
                } else if fields[7] == "0" && old.is_some_and(|c| c.0 == name && c.1 != online) {
                    let status = if online { "上线" } else { "下线" };
                    self.ops.action(format!("好友「{name}」已{status}。"),SKYBLUE);
                }
            }
            "ms" => {
                let (name,level) = rest.rsplit_once(' ')?;
                integer(level)?;
                let name = decode(name);
                if !name.is_empty() && state.request.as_ref() != Some(&name) {
                    self.ops.action(format!("「{name}」请求与你交易。"),SKYBLUE);
                    state.request = Some(name);
                    state.trade = None;
                }
            }
            "Cxo" | "NdM" => state.trade = None,
            "We" => {
                let result = integer(code)?;
                if state.trade == Some(result) { return Some(()); }
                let (text,color) = match result {
                    0 => ("玩家交易未完成。",ORANGE),
                    1 => ("对方已确认交易。",SKYBLUE),
                    2 => ("玩家交易成功。",GREEN),
                    _ => return None,
                };
                state.trade = Some(result);
                if result != 1 { state.request = None; }
                self.ops.action(text.into(),color);
            }
            "BZ" => {
                let mut header = rest.splitn(5,' ');
                if integer(header.next()?)? != 23 || integer(header.next()?)? != 0
                    || integer(header.next()?)? != 339 || integer(header.next()?)? != player { return None; }
                state.bank_packet(header.next()?,&mut self.ops)?;
            }
            _ => return None,
        }
        Some(())
    }
}

#[derive(Default)]
pub(super) struct Bank {
    slots: [(String,i32);25],
    gold: i64,
}

fn bank_slot(fields: &mut &[&str], pet: bool, batch: bool) -> Option<(String,i32)> {
    let (width,name,count) = if pet {
        let (width,index) = if batch { (28,17) } else { (35,0) };
        (width,*fields.get(index)?,1)
    } else if fields.get(1)?.is_empty() {
        if !fields.get(..7)?.iter().all(|v| v.is_empty()) { return None; }
        (7,"",0)
    } else {
        (6,*fields.get(3)?,fields[1].parse::<i32>().ok()?.max(1))
    };
    *fields = fields.get(width..)?;
    Some((name.to_owned(),if name.is_empty() { 0 } else { count }))
}

impl Social {
    fn bank_packet(&mut self, body: &str, ops: &mut Operations) -> Option<()> {
        if let Some(value) = body.strip_prefix("G|") {
            let bank = self.bank.as_mut()?;
            let gold = value.parse::<u32>().ok()? as i64;
            ops.bank_gold(gold-bank.gold);
            bank.gold = gold;
        } else if body.starts_with("I|") || body.starts_with("P|") {
            let bank = self.bank.as_mut()?;
            let pet = body.starts_with("P|");
            let data: Vec<_> = body[2..].split('|').collect();
            let mut fields = data.as_slice();
            let mut changes = Vec::new();
            while let Some((index,rest)) = fields.split_first() {
                let slot = index.parse::<usize>().ok()?;
                if slot >= (if pet { 5 } else { 20 }) || changes.len() >= 2 { return None; }
                fields = rest;
                let next = bank_slot(&mut fields,pet,false)?;
                changes.push((if pet { slot+20 } else { slot },next));
            }
            let transfer = changes.len() == 1;
            for (slot,next) in changes {
                let old = std::mem::replace(&mut bank.slots[slot],next);
                let new = &bank.slots[slot];
                if !transfer || old == *new { continue; }
                if old.0 == new.0 {
                    ops.bank_asset(pet,&new.0,new.1-old.1);
                } else {
                    ops.bank_asset(pet,&old.0,-old.1);
                    ops.bank_asset(pet,&new.0,new.1);
                }
            }
        } else {
            let batch = !body.starts_with("A|");
            let data: Vec<_> = body.strip_prefix("A|").unwrap_or(body).split('|').collect();
            let mut fields = data.as_slice();
            let mut page = Bank::default();
            for (i,slot) in page.slots.iter_mut().enumerate() {
                *slot = bank_slot(&mut fields,i >= 20,batch)?;
            }
            if fields.len() != 1 { return None; }
            page.gold = fields[0].parse::<u32>().ok()? as i64;
            if let Some(old) = &self.bank { ops.bank_gold(page.gold-old.gold); }
            self.bank = Some(page);
        }
        Some(())
    }
}
