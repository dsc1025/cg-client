use super::Dialog;

pub(super) struct Selection {
    object: i32,
    skill: String,
    price: i32,
    pet: Option<(String, usize)>,
}

enum Row {
    Skill(String, i32, i32, String),
    Pet(String, i32, usize, bool),
    Slot(String, String),
}

pub(super) struct Shop {
    pub(super) prompt: String,
    poor: String,
    object: i32,
    gold: Option<i32>,
    selected: Option<Selection>,
    rows: Vec<Row>,
    confirming: Option<usize>,
}

fn decode(field: &str) -> String {
    field.replace("\\z","|").replace("\\c",",").replace("\\y","\\")
}

impl Shop {
    pub(super) fn parse(kind: i32, object: i32, body: &str, pending: Option<Selection>,
                        gold: Option<i32>, has_pet: bool, title: &mut String) -> Option<Self> {
        let mut fields = body.split('|').peekable();
        fields.next()?;
        let npc = fields.next()?;
        if !npc.is_empty() { *title = decode(npc); }
        let mut prompt = decode(fields.next()?);
        let mut poor = String::new();
        let mut rows = Vec::new();
        let mut selected = pending.filter(|s| s.object == object);
        match kind {
            24 | 42 => {
                selected = None;
                poor = decode(fields.next()?);
                let empty = decode(fields.next()?);
                while let Some(name) = fields.next() {
                    if name.is_empty() && fields.peek().is_none() { break; }
                    if name.is_empty() { return None; }
                    let mp = fields.next()?.parse().ok()?;
                    let price = fields.next()?.parse::<i32>().ok()?;
                    if price < 0 { return None; }
                    let detail = decode(fields.next()?);
                    rows.push(Row::Skill(decode(name), mp, price, detail));
                }
                if !has_pet {
                    prompt = if empty.is_empty() { "没有携带宠物。".into() } else { empty };
                    rows.clear();
                } else {
                    let balance = gold.map_or_else(|| "未知".into(), |n| n.to_string());
                    prompt = format!("持有 {balance} 金币　{prompt}");
                }
            }
            25 | 43 => {
                let selection = selected.as_mut()?;
                selection.pet = None;
                if kind == 43 { fields.next()?; fields.next()?; }
                let minimum = fields.next()?.parse::<i32>().ok()?;
                let required = if kind == 43 { fields.next()?.parse().ok()? } else { -1 };
                while let Some(name) = fields.next() {
                    if name.is_empty() && fields.peek().is_none() { break; }
                    let level = fields.next()?.parse::<i32>().ok()?;
                    let slots = fields.next()?.parse::<usize>().ok()?.min(10);
                    let mut eligible = level >= minimum && slots > 0 && !name.is_empty();
                    if kind == 43 {
                        let group = fields.next()?.parse::<i32>().ok()?;
                        let allowed = fields.next()?.parse::<i32>().ok()?;
                        eligible &= (required < 0 || group == required) && allowed != 0;
                    }
                    rows.push(Row::Pet(decode(name), level, slots, eligible));
                }
                prompt = format!("学习「{}」　{} 金币　宠物等级要求 {minimum}\n{prompt}",
                    selection.skill, selection.price);
            }
            26 | 44 => {
                let selection = selected.as_ref()?;
                let (pet, slots) = selection.pet.as_ref()?;
                for _ in 0..*slots {
                    let name = fields.next()?;
                    let mp = fields.next()?;
                    let detail = fields.next()?;
                    if name.is_empty() {
                        rows.push(Row::Slot(String::new(), String::new()));
                    } else {
                        let mp = mp.parse::<i32>().ok()?;
                        rows.push(Row::Slot(decode(name), format!("MP {mp}　{}",decode(detail))));
                    }
                }
                prompt = format!("让「{pet}」学习「{}」　{} 金币\n{prompt}",selection.skill,selection.price);
            }
            _ => return None,
        }
        Some(Self { prompt, poor, object, gold, selected, rows, confirming: None })
    }

    pub(super) fn catalog(&self) -> bool { self.selected.is_none() }

    pub(super) fn tooltip(&self, ui: &super::Ui, index: usize) {
        match &self.rows[index] {
            Row::Skill(name,mp,price,detail) => ui.tooltip(name,&format!("MP {mp}　{price} 金币\n{detail}")),
            Row::Pet(name,level,slots,_) => ui.tooltip(name,&format!("Lv.{level}　技能栏 {slots} 格")),
            Row::Slot(name,detail) if !name.is_empty() => ui.tooltip(name,detail),
            _ => {}
        }
    }

    pub(super) fn labels(&self) -> Vec<String> {
        self.rows.iter().map(|row| match row {
            Row::Skill(name,_,price,_) => format!("{name}  {price} 金币"),
            Row::Pet(name,level,_,true) => format!("{name}  Lv.{level}"),
            Row::Pet(name,_,_,false) => format!("不可学习  {name}"),
            Row::Slot(name,_) if name.is_empty() => "空栏位".into(),
            Row::Slot(name,_) => name.clone(),
        }).collect()
    }

    pub(super) fn index(&self, option: usize) -> usize {
        self.confirming.unwrap_or_else(|| option - 1)
    }

    pub(super) fn next(mut self, button: i32, option: usize) -> Option<Selection> {
        if button == 2 {
            let mut selection = self.selected?;
            selection.pet.take()?;
            return Some(selection);
        }
        let index = self.index(option);
        match self.rows.swap_remove(index) {
            Row::Skill(skill,_,price,_) => Some(Selection { object: self.object, skill, price, pet: None }),
            Row::Pet(name,_,slots,_) => {
                let mut selection = self.selected?;
                selection.pet = Some((name,slots));
                Some(selection)
            }
            Row::Slot(..) => None,
        }
    }
}

impl Dialog {
    pub(super) fn shop_local(&mut self, button: i32, option: usize) -> bool {
        let Some(shop) = &mut self.shop else { return false };
        if let Some(index) = shop.confirming {
            if button == 0 { return false; }
            shop.confirming = None;
            self.options = shop.labels();
            self.body.clone_from(&shop.prompt);
            self.buttons = vec![(2,"返回".into())];
            self.scroll = 0;
            self.page = index / self.capacity();
            return true;
        }
        if button != 0 { return false; }
        let index = option - 1;
        match &shop.rows[index] {
            Row::Skill(_,_,price,_) if shop.gold.is_none_or(|g| g < *price) => {
                let reason = if shop.gold.is_none() { "余额尚未同步。" }
                    else if shop.poor.is_empty() { "金币不足。" } else { &shop.poor };
                self.body = format!("{reason}\n{}",shop.prompt);
            }
            Row::Pet(_,_,_,false) => self.body = format!("{}\n这只宠物无法学习该技能。",shop.prompt),
            Row::Slot(old,_) => {
                let Some(selection) = &shop.selected else { return true };
                let Some((pet,_)) = &selection.pet else { return true };
                let gold = shop.gold.map_or_else(|| "未知".into(), |n| n.to_string());
                let action = if old.is_empty() { "使用空栏位".into() }
                    else { format!("将覆盖「{old}」，原技能无法恢复。") };
                self.body = format!("让「{pet}」学习「{}」\n第 {option} 栏　{action}\n购买金额 {} 金币　持有 {gold} 金币",
                    selection.skill, selection.price);
                shop.confirming = Some(index);
                self.options.clear();
                self.page = 0;
                let confirm = if old.is_empty() { "确认学习" } else { "确认覆盖" };
                self.buttons = vec![(0,confirm.into()),(2,"取消".into())];
            }
            _ => return false,
        }
        self.scroll = 0;
        true
    }
}
