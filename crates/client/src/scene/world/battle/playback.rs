use super::{Battle,Effects,Event,Operations,Resources,Snapshot,Step,Unit,online,GOLD};
use super::protocol::ResultEntry;

use macroquad::prelude::{Color,Vec2,WHITE,ORANGE,SKYBLUE,LIME,VIOLET};

#[derive(Clone,Copy,PartialEq)]
enum Change { Damage, Heal, SpendMp, RestoreMp, Miss, Block, Gold, Experience }

pub(super) struct Number {
    pub pos: Vec2,
    pub age: f32,
    pub text: String,
    pub color: Color,
    pub critical: bool,
    target: usize,
}

impl ResultEntry {
    pub(super) fn victim(&self) -> usize {
        if self.flags & 0x12000 != 0 { self.actor.unwrap_or(self.target) } else { self.cover.unwrap_or(self.target) }
    }
}

fn companion(i: usize) -> usize { i/10*10+(i+5)%10 }

impl Snapshot {
    fn unit(self, resources: &Resources) -> Unit {
        Unit {
            guarding:false, spirit:None, spirit_layers:Vec::new(),
            name:self.name, level:self.level, hp:self.hp, max_hp:self.max_hp,
            mp:self.mp, max_mp:self.max_mp, status:self.status, _image:self.image,
            _weapon:0, _extra:0, _head:[0;6], actor:online::actor(resources,self.image),
        }
    }
}

impl Event {
    fn multi_strike(&self) -> bool {
        matches!(self,Self::Skill { id,visual,results,.. } if !matches!(*id,400..=499|9500..=9599|200200..=200210|200500..=200509)
            && !(matches!(id/100,73|266) && matches!(visual.weapon,Some(1|2)) && results.iter().all(|h| h.flags & 0x10 == 0))
            && results.first().is_some_and(|hit| hit.physical))
    }

    fn has_pierce_pair(&self) -> bool {
        let Self::Skill { id:26000..=26099,results,caster,.. } = self else { return false };
        let [front,rear,..] = results.as_slice() else { return false };
        front.flags & 0x80010 == 0x80000 && rear.flags & 0x10 == 0
            && front.actor == Some(*caster) && rear.actor == front.actor
            && front.physical && rear.physical && front.target%10 >= 5 && rear.target == front.target-5
    }

    pub(super) fn piercing(&self) -> bool {
        matches!(self,Self::Skill { index:0,.. }) && self.has_pierce_pair()
    }

    pub(super) fn results(&self) -> &[ResultEntry] {
        match self {
            Self::Skill { results,.. } if self.piercing() => &results[..2],
            Self::Skill { results,index,.. } if self.multi_strike() => &results[*index..=*index],
            Self::Combination { results,index } => &results[*index..=*index],
            Self::Skill { results,.. } | Self::Item(_,_,results,_) => results,
            _ => &[],
        }
    }

    pub(super) fn connected_strike(&self, i: usize, next: bool) -> bool {
        if let Self::Combination { results,index } = self {
            return if next { *index+1 < results.len() } else { *index > 0 };
        }
        if !self.multi_strike() { return false; }
        let Self::Skill { results,index,.. } = self else { return false };
        let Some(current) = results.get(*index) else { return false };
        let Some(other) = (if next { index.checked_add(1) } else { index.checked_sub(1) })
            .and_then(|n| results.get(n)) else { return false };
        let combo = matches!(self,Self::Skill { id:0..=99,.. })
            && (current.flags | other.flags) & 0x10 == 0;
        current.physical && other.physical && current.actor == Some(i) && other.actor == Some(i)
            && (combo || (current.target == other.target && (if next { current } else { other }).flags & 0x20 == 0))
    }

    pub(super) fn counter_exchange(&self) -> Option<(usize,usize,bool,bool)> {
        let Self::Skill { results,index,.. } = self else { return None };
        if !self.multi_strike() || self.ranged() { return None; }
        let follows = |n: usize| {
            let Some(pair) = results.get(n..n+2) else { return false };
            let (a,b) = (&pair[0],&pair[1]);
            a.physical && b.physical && a.flags & 0x20 == 0 && b.flags & 0x10 != 0
                && a.actor == Some(b.target) && b.actor == Some(a.target)
                && a.target < 20 && b.target < 20 && a.target != b.target
                && a.cover.is_none() && b.cover.is_none()
        };
        let mut first = *index;
        while first > 0 && follows(first-1) { first -= 1; }
        let paired = self.has_pierce_pair();
        let more = follows(if paired && *index == 0 { 1 } else { *index });
        if first == *index && !more { return None; }
        let opener = &results[if paired && first == 1 { 0 } else { first }];
        Some((opener.actor?,opener.target,first != *index,more))
    }

    pub(super) fn approach_target(&self, i: usize) -> Option<usize> {
        if let Some((attacker,defender,..)) = self.counter_exchange() {
            return (attacker == i).then_some(defender);
        }
        self.destination(i)
    }

    fn next_strike(&mut self, units: &[Option<Unit>;20]) -> bool {
        if let Self::Combination { results,index } = self {
            if *index+1 >= results.len() { return false; }
            *index += 1;
            return true;
        }
        if !self.multi_strike() { return false; }
        let consumed = self.results().len();
        if let Self::Skill { results,index,.. } = self {
            for next in *index+consumed..results.len() {
                let hit = &results[next];
                let absent = |i: usize| i < 20 && units[i].as_ref().is_none_or(Unit::dead);
                if absent(hit.target) || hit.actor.is_some_and(absent) { continue; }
                *index = next;
                return true;
            }
        }
        false
    }

    pub(super) fn acts(&self, i: usize) -> bool {
        match self {
            Self::Skill { caster,results,.. } if results.is_empty() => *caster == i,
            Self::Item(_,actor,_,_) | Self::Pet(actor,_) => *actor == i,
            _ => self.results().iter().any(|hit| hit.actor == Some(i)),
        }
    }

    pub(super) fn missed(&self, i: usize) -> bool {
        self.results().iter().any(|hit| hit.actor == Some(i) && hit.physical && hit.flags & 8 != 0)
    }

    pub(super) fn guarded(&self, i: usize) -> bool {
        self.results().iter().any(|hit| hit.cover.unwrap_or(hit.target) == i && hit.physical && hit.flags & 4 != 0)
    }

    pub(super) fn hit(&self, i: usize) -> bool {
        if matches!(self,Self::Skill { id,.. } if id/100 == 83) { return false; }
        self.results().iter().any(|hit| hit.victim() == i && (hit.physical || hit.flags & 3 != 0)
            && hit.flags & 0x3006c108 == 0
            && hit.amount.is_some_and(|amount| amount > 0))
    }

    pub(super) fn ranged(&self) -> bool {
        if self.results().first().is_some_and(|h| h.physical && h.flags & 0x10 != 0) { return false; }
        match self {
            Self::Skill { id,visual,.. } => matches!(visual.weapon,Some(1..=3)) ||
                matches!(id/100,4|95|267|2005) || matches!(*id,0x30e08..=0x30e12),
            Self::Item(6,..) => true,
            _ => false,
        }
    }

    pub(super) fn destination(&self, i: usize) -> Option<usize> {
        if self.ranged() { return None; }
        let hits = match self {
            Self::Combination { results,.. } => results.as_slice(),
            _ => self.results(),
        };
        hits.iter().find(|hit| hit.physical && hit.actor == Some(i) && hit.target < 20)
            .map(|hit| hit.target)
    }

    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Skill { .. } if self.results().iter().any(|hit| hit.physical && hit.flags & 0x10 != 0) => "反击",
            Self::Skill { .. } if self.results().iter().any(|hit| hit.physical && hit.flags & 0x200 != 0) => "护卫",
            Self::Skill { id,.. } => match id/100 {
                2005 => "追月", 400 => "突风", 401 => "アシッド", 402 => "バリア",
                2002 => "投掷炸弹", 73 => "攻击", 1 => "诸刃", 3 => "乾坤一掷", 4 => "气功弹",
                50 => "大地的祈祷", 51 => "海洋的祈祷", 52 => "火焰的祈祷", 53 => "云群的祈祷",
                64 => "恢复魔法", 65 => "强力恢复魔法", 66 => "超强恢复魔法", 67 => "洁净魔法",
                0 => "连击", 5 => "崩击", 6 => "战栗袭心", 12 => "明镜止水",
                19 => "陨石魔法", 20 => "冰冻魔法", 21 => "火焰魔法", 22 => "风刃魔法",
                23 => "强力陨石魔法", 24 => "强力冰冻魔法", 25 => "强力火焰魔法", 26 => "强力风刃魔法",
                27 => "超强陨石魔法", 28 => "超强冰冻魔法", 29 => "超强火焰魔法", 30 => "超强风刃魔法",
                31 => "吸血魔法", 61 => "补血魔法", 62 => "强力补血魔法", 63 => "超强补血魔法",
                7 => "护卫", 8 => "圣盾", 9 => "阳炎", 10 => "攻击魔法防御", 11 => "反击",
                32..=49 => [
                    "中毒魔法","昏睡魔法","石化魔法","酒醉魔法","混乱魔法","遗忘魔法",
                    "强力中毒魔法","强力昏睡魔法","强力石化魔法","强力酒醉魔法","强力混乱魔法","强力遗忘魔法",
                    "超强中毒魔法","超强昏睡魔法","超强石化魔法","超强酒醉魔法","超强混乱魔法","超强遗忘魔法",
                ][(id/100-32) as usize],
                54 => "属性反转", 55 => "攻击反弹", 56 => "魔法反弹", 57 => "攻击吸收",
                58 => "魔法吸收", 59 => "攻击无效", 60 => "魔法无效", 68 => "气绝回复",
                75..=80 => ["毒性攻击","昏睡攻击","石化攻击","酒醉攻击","混乱攻击","遗忘攻击"][(id/100-75) as usize],
                81 => "吸血攻击", 82 => "舍命的一击", 83 => "献祭", 84 => "掠夺经验值",
                85 => "破坏装备", 86 => "单体即死", 87 => "金钱攻击", 88 => "魔法封印",
                93 => "召唤", 94 => "混乱攻击", 95 => "乱射",
                257 => "戒骄戒躁", 258 => "一击必中", 259 => "毒击", 260 => "一石二鸟",
                261 => "骑士之誉", 262 => "迅速果断", 264 => "虚死为上", 265 => "骑乘",
                98 => "华尔滋", 99 => "捷舞", 100 => "霹雳舞", 101 => "黏巴达舞",
                102 => "灵魂舞", 103 => "啪啦啪啦舞", 104 => "浩室舞", 105 if *id == 10500 => "挑衅",
                105 => "飞燕乱舞", 106 => "分身", 107 => "看穿", 112 => "狮子吼",
                72 => "窃盗", 74 => "防御", 160 => "定点移动", 221 => "变装", 222 => "变身",
                403 => "座骑", 404 => "人宠合击ATK", 406 => "人宠合击MND",
                266 => "因果报应", 267 => "精神冲击波",
                96 => "暗杀", 97 => "大地之怒", 263 => "羊头狗肉", _ => "使用技能",
            },
            Self::Combination { .. } => "合击",
            Self::Escape(_,0) => "逃跑失败",
            Self::Escape(_,_) => "逃跑成功",
            Self::Guard(i) if *i < 20 => "防御",
            Self::Swap(_) => "变更队形",
            Self::Pet(_,Some(_)) => "召唤宠物",
            Self::Pet(_,None) => "收回宠物",
            Self::Equipment(..) => "更换装备",
            Self::Item(6,_,hits,_) => if hits.first().is_some_and(|h| h.flags != 0) { "捕捉成功" } else { "捕捉失败" },
            Self::Item(7,..) => "召唤守护",
            Self::Item(0,_,_,true) => "恢复魔力",
            Self::Item(0,..) => "恢复生命",
            Self::Item(..) => "使用物品",
            Self::Status(_,0,_) => "中毒",
            Self::Status(_,1,_) => "生命恢复",
            Self::Status(_,2,_) => "魔力减少",
            Self::Status(..) => "状态变化",
            Self::Recovery(_) => "状态恢复",
            Self::Appearance(..) => "形象变化",
            Self::Transform(_,_,true,_) => "精灵变身",
            Self::Transform(_,_,false,_) => "解除精灵变身",
            Self::Ride(..) => "骑乘变化",
            Self::Guardian(..) => "守护变化",
            Self::PetLeave(_) => "宠物离场",
            Self::Support(positions) if !positions.is_empty() => "增援",
            Self::Marker(kind,_) if kind == "PNO" => "宠物不听指令",
            _ => "",
        }
    }
}

impl Battle {
    fn slot(&mut self, i: usize) -> Option<&mut Option<Unit>> {
        match i {
            0..=19 => self.units.get_mut(i),
            50..=51 => self.guardians.get_mut(i-50),
            _ => None,
        }
    }

    fn unit(&mut self, i: usize) -> Option<&mut Unit> { self.slot(i)?.as_mut() }

    fn apply(&mut self, event: Event, resources: &Resources, ops: &mut Operations) {
        match event {
            Event::Skill { id,caster,visual,results,.. } => {
                if matches!(id/100,400|402) {
                    for hit in results {
                        if hit.target >= 20 || hit.flags != 0x80001 { continue; }
                        self.units[hit.target] = None;
                        if self.target == Some(hit.target) { self.target = None; }
                    }
                }
                if let Some(image) = visual.appearance && let Some(unit) = self.unit(caster) {
                    unit._image = image;
                    unit.actor = online::actor(resources,image);
                }
            }
            Event::Guard(i) => if let Some(unit) = self.unit(i) { unit.guarding = true; },
            Event::Mp(i,cost) => {
                if let Some(unit) = self.unit(i) { unit.mp = unit.mp.saturating_sub(cost); }
            }
            Event::Escape(i,code) if code != 0 => {
                if i == self.display_me { self.escaped = true; self.finished = true; }
                if let Some(slot) = self.slot(i) { *slot = None; }
            }
            Event::Swap(i) if i < 20 => {
                let other = companion(i);
                self.units.swap(i,other);
                if self.display_me == i { self.display_me = other; }
                else if self.display_me == other { self.display_me = i; }
            }
            Event::Clear(positions) => for i in positions {
                if let Some(slot) = self.slot(i) { *slot = None; }
            },
            Event::Pet(i,None) if i < 20 => self.units[companion(i)] = None,
            Event::PetLeave(i) if i < 20 => self.units[i] = None,

            Event::Recovery(i) => if let Some(unit) = self.unit(i) { unit.status &= !0x3f0; },
            Event::Message(text) => if !text.is_empty() { ops.action(text,GOLD); },
            Event::Fever(i,cost) if i == self.display_me => self.fever = self.fever.saturating_sub(cost),
            Event::Transform(i,image,active,element) => {
                if i == self.display_me { self.transformed = active; }
                if let Some(unit) = self.unit(i) {
                    unit.spirit = if active { element } else { None };
                    unit.spirit_layers.clear();
                    if let Some(element) = unit.spirit {
                        for (n,offset) in [2.0,1.0,-1.0,-2.0].into_iter().enumerate() {
                            let id = 0x1af5a+element*12+n as u32;
                            if let Some(layer) = online::actor(resources,id) {
                                unit.spirit_layers.push((offset,layer));
                            }
                        }
                    }
                    unit._image = image;
                    unit.actor = online::actor(resources,image);
                }
            }
            Event::Appearance(i,image) | Event::Equipment(i,image) => if let Some(unit) = self.unit(i) {
                unit._image = image;
                unit.actor = online::actor(resources,image);
            },
            Event::Update(i,[image,hp,max_hp,mp,max_mp]) => if let Some(unit) = self.unit(i) {
                if hp > 0 { unit.status &= !2; }
                if unit._image != image || unit.actor.is_none() {
                    unit._image = image;
                    unit.actor = online::actor(resources,image);
                }
                unit.hp = hp;
                unit.max_hp = max_hp;
                unit.mp = mp;
                unit.max_mp = max_mp;
            },
            Event::Ride(i,j,Some(rider),pet) if i < 20 && j < 20 => {
                self.units[i] = Some(rider.unit(resources));
                self.units[j] = pet.map(|s| s.unit(resources));
            }
            Event::Guardian(i,unit) if matches!(i,50|51) => self.guardians[i-50] = unit.map(|s| s.unit(resources)),
            Event::Marker(kind,i) if kind == "PDN" => if let Some(unit) = self.unit(i) { unit.status &= !0x1000; },
            _ => {}
        }
    }

    fn resolve_impact(&mut self, resources: &Resources) {
        if self.motion.resolved { return; }
        let Some(record) = &self.playing else { return };
        let first = (0..record.event.results().len()).map(|n| self.motion.result_time(n)).fold(self.motion.impact,f32::min);
        if self.elapsed < first { return; }
        let previous = self.motion.processed.replace(self.elapsed);
        self.motion.resolved = self.elapsed >= self.motion.impact;
        let event = &record.event;
        let field = super::Field::new(self.display_me);
        let mut changes = Vec::new();
        match event {
            Event::Pet(owner,Some((_,pet))) if *owner < 20 && previous.is_none() => {
                self.units[companion(*owner)] = Some(pet.clone().unit(resources));
            }
            Event::Skill { caster,cost,visual,index:0,.. } if previous.is_none() => {
                for (slot,snapshot) in &visual.summons {
                    self.units[*slot] = Some(snapshot.clone().unit(resources));
                }
                if let Some(unit) = self.units.get_mut(*caster).and_then(Option::as_mut) {
                    unit.mp = unit.mp.saturating_sub(*cost);
                }
            }
            Event::Item(6,_,hits,_) => {
                if let Some(hit) = hits.first() && hit.target < 20 && hit.flags != 0 {
                    self.units[hit.target] = None;
                }
            }
            Event::Status(i,kind,amount) => {
                let change = match kind {
                    0 => Change::Damage,
                    1 => Change::Heal,
                    2 => Change::SpendMp,
                    _ => return,
                };
                changes.push((*i,change,*amount,0));
            }
            _ => {}
        }
        for (n,hit) in event.results().iter().enumerate() {
            let mut flags = hit.flags;
            if matches!(event,Event::Item(6,..)) { continue; }
            let i = hit.victim();
            let at = self.motion.result_time(n);
            if at < self.motion.hit_time(i) { flags &= !0x60; }
            if self.elapsed < at || previous.is_some_and(|time| time >= at) { continue; }
            if let Some(state) = hit.ailment && let Some(unit) = self.units.get_mut(i).and_then(Option::as_mut) {
                unit.status &= !0x3f0;
                if state > 0 { unit.status |= 0x10 << (state-1); }
            }
            if let Event::Skill { id,visual,.. } = event && flags & 0x80000 != 0 && hit.amount.is_none()
                && let Some(unit) = self.units.get_mut(i).and_then(Option::as_mut) {
                let group = id/100;
                if group == 67 || visual.effect == Some(10) { unit.status &= !0x3f0; }
                let ailment = if (32..=49).contains(&group) { Some((group-32)%6) }
                    else { visual.effect.filter(|&effect| effect < 6) };
                if let Some(bit) = ailment { unit.status = (unit.status & !0x3f0) | (0x10 << bit); }
            }
            if hit.physical && flags & 0x108 != 0 {
                changes.push((i,Change::Miss,0,flags));
                continue;
            }
            let Some(amount) = hit.amount else { continue };
            let kind = match event {
                Event::Item(0,_,_,mp) => if *mp { Change::RestoreMp } else { Change::Heal },
                _ if flags & 0x30048000 != 0 => Change::Block,
                _ if flags & 0x24000 != 0 => Change::Heal,
                _ if hit.physical && flags & 0x10 != 0 => Change::Damage,
                Event::Skill { id,visual,.. } if (id/100 == 68 || visual.effect == Some(11))
                    && flags & 0x80000 == 0 => continue,
                Event::Skill { id,visual,.. } if matches!(id/100,12|61..=63|68|83|223)
                    || matches!(visual.effect,Some(11|13)) => Change::Heal,
                Event::Skill { id,.. } if id/100 == 84 => Change::Experience,
                Event::Skill { id,.. } if id/100 == 85 => continue,
                Event::Skill { id,.. } if id/100 == 6 => Change::SpendMp,
                Event::Skill { id,.. } if id/100 == 87 => Change::Gold,
                _ if hit.physical || flags & 3 != 0 => Change::Damage,
                _ => continue,
            };
            changes.push((i,kind,amount,flags));
            if hit.gain > 0 && let Some(actor) = hit.actor { changes.push((actor,Change::Heal,hit.gain,0)); }
        }
        for (i,kind,amount,flags) in changes {
            if i >= 20 { continue; }
            let pos = self.feet(&field,i)/field.scale;
            let Some(unit) = &mut self.units[i] else { continue };
            if flags & 0x100000 != 0 { unit.status &= !0x20; }
            let critical = kind == Change::Damage && flags & 2 != 0;
            let (text,color) = match kind {
                Change::Damage => {
                    unit.hp = unit.hp.saturating_sub(amount);
                    if flags & 0x20 != 0 { unit.hp = 0; }
                    else if let Event::Combination { results,index } = event
                        && results[*index+1..].iter().any(|hit| hit.victim() == i) {
                        unit.hp = unit.hp.max(1);
                    }
                    if matches!(event,Event::Status(..)) { (amount.to_string(),VIOLET) }
                    else if critical { (format!("{amount}!"),ORANGE) }
                    else { (amount.to_string(),GOLD) }
                }
                Change::Heal => {
                    unit.hp = unit.hp.saturating_add(amount).min(unit.max_hp);
                    if unit.hp > 0 && flags & 0x80000 != 0 { unit.status &= !2; }
                    (format!("+{amount}"),LIME)
                }
                Change::SpendMp => {
                    unit.mp = unit.mp.saturating_sub(amount);
                    (format!("-{amount} MP"),SKYBLUE)
                }
                Change::RestoreMp => {
                    unit.mp = unit.mp.saturating_add(amount).min(unit.max_mp);
                    (format!("+{amount} MP"),SKYBLUE)
                }
                Change::Miss => ("MISS".into(),WHITE),
                Change::Block => ("无效".into(),WHITE),
                Change::Gold => (format!("-{amount} G"),GOLD),
                Change::Experience => (format!("-{amount} EXP"),VIOLET),
            };
            let lane = self.numbers.iter().filter(|n| n.target == i && n.age < 0.5).count();
            self.numbers.push(Number { pos:pos-Vec2::new(0.0,17.0*(lane%4) as f32),age:0.0,text,color,critical,target:i });
        }
    }

    pub(super) fn advance(&mut self, dt: f32, resources: &Resources, ops: &mut Operations, effects: &mut Effects) {
        self.numbers.retain_mut(|n| { n.age += dt; n.age < 0.84 });
        if self.playing.is_some() {
            self.elapsed = self.motion.advance_time(self.elapsed,dt);
            self.resolve_impact(resources);
            if self.elapsed < self.motion.duration() { return; }
            self.finish_motion(dt,effects);
            self.elapsed = 0.0;
            if let Some(record) = &mut self.playing && record.event.next_strike(&self.units) {
                self.start_motion(resources);
                self.resolve_impact(resources);
                return;
            }
            if let Some(record) = self.playing.take() { self.apply(record.event,resources,ops); }
        }
        while dt > 0.0 || !matches!(self.queue.front(),Some(Step::Record(_))) {
            let Some(step) = self.queue.pop_front() else { break };
            match step {
                Step::Scene(mut units,me,flags,magic) => {
                    self.magic = magic;
                    for (old,new) in self.units.iter_mut().zip(units.iter_mut()) {
                        if let (Some(old),Some(new)) = (old,new)
                            && old.dead() == new.dead() && old.name == new.name && old._image == new._image
                            && old.actor.is_some() {
                            new.spirit = old.spirit;
                            new.spirit_layers = std::mem::take(&mut old.spirit_layers);
                            new.actor = old.actor.take();
                        }
                    }
                    self.units = *units;
                    self.display_me = me;
                    if self.units[me].as_ref().is_some_and(Unit::dead) { self.transformed = false; }
                    self.display_flags = flags;
                    self.target = self.units.iter().enumerate().position(|(i,u)|
                        i/10 != me/10 && u.as_ref().is_some_and(|unit| !unit.dead()));
                }
                Step::Round(turn) => {
                    for unit in self.units.iter_mut().flatten() { unit.guarding = false; }
                    self.display_turn = Some(turn);
                }
                Step::Record(record) => {
                    #[cfg(all(windows, feature = "automation"))]
                    if let Some(run) = &mut self.runner {
                        if let Event::Skill { id,cost,caster,results,.. } = &record.event {
                            if *caster == self.me || *caster == self.me/10*10+(self.me+5)%10 {
                                let hits = results.iter().map(|r|(r.target,r.amount,r.flags)).collect::<Vec<_>>();
                                run.observe(cg_pipe::json!({"turn":self.display_turn,"caster":caster,
                                    "event_id":id,"cost":cost,"hits":hits}));
                            }
                        }
                    }
                    if !record.event.label().is_empty() {
                        self.playing = Some(record);
                        #[cfg(all(windows, feature = "automation"))]
                        if let Some(r) = &self.playing { crate::automation::event("battle", r.event.label()); }
                        self.start_motion(resources);
                        self.resolve_impact(resources);
                        break;
                    }
                    self.apply(record.event,resources,ops);
                }
            }
        }
    }
}
