use super::Messages;
use super::super::assets::Key;
use macroquad::prelude::*;

pub(super) struct Receipt {
    pub serial: u64,
    pub name: String,
    pub buying: bool,
    pub count: i32,
    pub price: i32,
    pub icon: Option<Key>,
    pub item_seen: Option<i32>,
    pub gold_seen: bool,
    pub confirmed: bool,
    pub expires: f64,
}

#[derive(Default)]
pub struct Operations {
    pub(super) receipts: Vec<Receipt>,
    using: Option<(usize, i32, f64)>,
    batch: Changes,
    work: Option<(String,Option<i32>,String,f64)>,
}

#[derive(Default)]
struct Changes {
    started: f64,
    until: f64,
    items: Vec<(i32, String, i64, bool)>,
    used: Option<i32>,
    restored: [i64; 2],
    gold: i64,
    actions: Vec<(String, Color)>,
}

impl Operations {
    fn release_trade(&mut self, r: Receipt) {
        if let Some(id) = r.item_seen { self.record_item(true,id,&r.name,r.count); }
        if r.gold_seen { self.changes().gold += i64::from(if r.buying { -r.price } else { r.price }); }
    }

    fn changes(&mut self) -> &mut Changes {
        let now = get_time();
        if self.batch.until == 0.0 { self.batch.started = now; }
        self.batch.until = (now+0.2).min(self.batch.started+0.5);
        &mut self.batch
    }

    pub fn action(&mut self, text: String, color: Color) {
        self.changes().actions.push((text,color));
    }

    pub(super) fn bank_gold(&mut self, delta: i64) {
        if delta == 0 || self.batch.gold != -delta { return; }
        self.batch.gold = 0;
        let action = if delta > 0 { "存入" } else { "取出" };
        self.action(format!("银行{action} {} 金币。",delta.abs()),GOLD);
    }

    pub(super) fn bank_asset(&mut self, pet: bool, name: &str, delta: i32) {
        if name.is_empty() || delta == 0 { return; }
        if delta < 0 {
            if pet {
                let gain = format!("获得宠物「{name}」。");
                let Some(i) = self.batch.actions.iter().position(|a| a.0 == gain) else { return };
                self.batch.actions.remove(i);
            } else {
                let Some(item) = self.batch.items.iter_mut().find(|item| {
                    item.3 && item.1 == name && item.2 >= -i64::from(delta)
                }) else { return };
                item.2 += i64::from(delta);
            }
        }
        let action = if delta > 0 { "存入" } else { "取出" };
        let text = if pet { format!("银行{action}宠物「{name}」。") }
            else { format!("银行{action}{name} ×{}。",delta.abs()) };
        self.action(text,GREEN);
    }

    pub fn has_new_product(&self, id: i32) -> bool {
        !self.work.as_ref().is_some_and(|(_,product,_,_)| *product == Some(id))
            && self.batch.items.iter().any(|item| item.0 == id && item.2 > 0 && item.3)
    }

    pub fn work_result(&mut self, work: &str, success: bool, product: Option<i32>, gathered: &str) {
        self.finish_work(true);
        if !success {
            self.action(format!("{work}失败。"),ORANGE);
        } else if product.is_none() && gathered.is_empty() {
            self.action(format!("{work}成功。"),GREEN);
        } else {
            self.work = Some((work.to_owned(),product,gathered.to_owned(),get_time()+1.0));
            self.finish_work(false);
        }
    }

    fn finish_work(&mut self, force: bool) {
        let Some((work,product,gathered,until)) = &self.work else { return };
        let items = &mut self.batch.items;
        let found = items.iter().position(|(id,name,count,acquired)| {
            *acquired && *count > 0 && !name.is_empty() && (Some(*id) == *product || name == gathered)
        });
        let text = if let Some(i) = found {
            let (_,name,count,_) = items.remove(i);
            format!("{work}成功，获得{name} ×{count}。")
        } else if force || get_time() >= *until {
            format!("{work}成功。")
        } else { return };
        self.work = None;
        self.action(text,GREEN);
    }

    pub fn using(&mut self, slot: usize, id: i32) { self.using = Some((slot, id, get_time())); }

    pub fn item(&mut self, slot: Option<usize>, id: i32, name: &str, icon: Option<Key>, delta: i32) {
        if delta == 0 { return; }
        if slot.is_some() && delta > 0 {
            let now = get_time();
            if let Some(r) = self.receipts.iter_mut().find(|r| r.buying && r.item_seen.is_none()
                && now < r.expires && r.count == delta && r.name == name
                && r.icon.zip(icon).is_none_or(|(a,b)| a == b)) {
                r.item_seen = Some(id);
                return;
            }
        }
        if delta == -1 && self.using.is_some_and(|(i, key, at)| Some(i) == slot && key == id && get_time()-at < 3.0) {
            self.using = None;
            self.batch.used = Some(id);
        }
        self.record_item(slot.is_some(),id,name,delta);
    }

    fn record_item(&mut self, bag: bool, id: i32, name: &str, delta: i32) {
        let batch = self.changes();
        if let Some(entry) = batch.items.iter_mut().find(|e| e.0 == id) {
            entry.2 += i64::from(delta);
            entry.3 |= bag && delta > 0;
        } else {
            batch.items.push((id, name.to_owned(), i64::from(delta), bag && delta > 0));
        }
    }

    pub fn status(&mut self, before: [Option<i32>;3], after: [Option<i32>;3]) {
        for (i, (old, new)) in before.into_iter().zip(after).enumerate() {
            let (Some(old), Some(new)) = (old,new) else { continue };
            let delta = i64::from(new)-i64::from(old);
            if i < 2 && delta > 0 { self.changes().restored[i] += delta; }
            if i == 2 && delta != 0 {
                let now = get_time();
                if let Some(r) = self.receipts.iter_mut().find(|r| !r.gold_seen && now < r.expires
                    && delta == i64::from(if r.buying { -r.price } else { r.price })) {
                    r.gold_seen = true;
                } else { self.changes().gold += delta; }
            }
        }
    }
}

impl Messages {
    pub(in crate::scene) fn server_notice(&mut self, text: &str) {
        if ["使用失败","使用失敗","无法使用","無法使用"].iter().any(|s| text.contains(*s)) {
            self.ops.using = None;
        }
        self.system(text);
    }

    pub(super) fn trade_result(&mut self, serial: u64, success: bool, reason: &str) {
        let Some(index) = self.ops.receipts.iter().position(|r| r.serial == serial && !r.confirmed) else { return };
        let r = &mut self.ops.receipts[index];
        let (action, money) = if r.buying { ("购买","花费") } else { ("出售","获得") };
        if success {
            r.confirmed = true;
            r.expires = get_time()+1.0;
            let text = format!("{action}成功：{} ×{}，{money} {} 金币。",r.name,r.count,r.price);
            self.push(text, GREEN);
        } else {
            let r = self.ops.receipts.remove(index);
            self.ops.release_trade(r);
            let text = if reason.starts_with(action) || reason.starts_with("部分成交") {
                reason.to_owned()
            } else { format!("{action}失败：{reason}") };
            self.push(text, ORANGE);
        }
    }

    pub(in crate::scene) fn flush_operations(&mut self, force: bool, working: bool) {
        let now = get_time();
        for i in (0..self.ops.receipts.len()).rev() {
            let r = &self.ops.receipts[i];
            if now >= r.expires || (r.confirmed && (!r.buying || r.item_seen.is_some()) && (r.price == 0 || r.gold_seen)) {
                let r = self.ops.receipts.remove(i);
                if !r.confirmed { self.ops.release_trade(r); }
            }
        }
        self.ops.finish_work(force);
        if self.ops.batch.until == 0.0 || (!force && now < self.ops.batch.until) { return; }
        if !force && now-self.ops.batch.started < 1.0 {
            let waiting_for_work = working && self.ops.batch.items.iter().any(|item| item.3 && item.2 > 0);
            let waiting_for_use = if self.ops.batch.restored == [0,0] {
                self.ops.batch.used.is_some()
            } else { self.ops.using.is_some_and(|(_,_,at)| now-at < 1.0) };
            if waiting_for_work || waiting_for_use { return; }
        }
        let batch = std::mem::take(&mut self.ops.batch);
        for (text,color) in batch.actions { self.push(text,color); }
        let mut used = None;
        for (id, name, count, acquired) in batch.items {
            if name.is_empty() || count == 0 { continue; }
            if count > 0 && acquired {
                self.push(format!("获得物品：{name} ×{count}。"), GREEN);
            } else if batch.used == Some(id) {
                used = Some(name);
            }
        }
        let mut parts = Vec::new();
        if let Some(name) = used { parts.push(format!("使用了{name}")); }
        for (i, label) in ["HP","MP"].iter().enumerate() {
            let n = batch.restored[i];
            if n > 0 { parts.push(format!("回复 {label} {n}")); }
        }
        if !parts.is_empty() {
            let color = if batch.restored[1] > 0 && batch.restored[0] == 0 { SKYBLUE } else { GREEN };
            self.push(format!("{}。",parts.join("，")),color);
        }
        let total = batch.gold;
        if total != 0 {
            let verb = if total > 0 { "获得" } else { "消耗" };
            self.push(format!("{verb} {} 金币。",total.abs()),GOLD);
        }
    }
}
