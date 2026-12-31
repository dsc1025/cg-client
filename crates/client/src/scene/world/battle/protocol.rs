use super::hex;

pub(super) struct ResultEntry {
    pub actor: Option<usize>,
    pub target: usize,
    pub cover: Option<usize>,
    pub flags: u32,
    pub amount: Option<u32>,
    pub physical: bool,
    pub gain: u32,
    pub ailment: Option<u32>,
    pub thrown_item: Option<u32>,
}

pub(super) struct Visual {
    _image: u32,
    _level: u32,
    _parameter: u32,
    pub summons: Vec<(usize,Snapshot)>,
    pub appearance: Option<u32>,
    pub weapon: Option<u32>,
    pub animation: Option<u32>,
    pub effect: Option<u32>,
}

pub(super) enum Event {
    Skill {
        id: u32, cost: u32, caster: usize, visual: Visual,
        results: Vec<ResultEntry>, index: usize,
    },
    Combination { results: Vec<ResultEntry>, index: usize },
    Escape(usize,u32),
    Guard(usize),
    Swap(usize),
    Clear(Vec<usize>),
    Support(Vec<usize>),
    Pet(usize,Option<(usize,Snapshot)>),
    Equipment(usize,u32),
    Item(u32,usize,Vec<ResultEntry>,bool),
    Mp(usize,u32),
    Fever(usize,u32),
    Transform(usize,u32,bool,Option<u32>),
    Status(usize,u32,u32),
    Recovery(usize),
    Message(String),
    Appearance(usize,u32),
    Update(usize,[u32;5]),
    Ride(usize,usize,Option<Snapshot>,Option<Snapshot>),
    Guardian(usize,Option<Snapshot>),
    PetLeave(usize),
    Marker(String,usize),
    End,
    Other,
}

#[derive(Clone)]
pub(super) struct Snapshot {
    pub name: String,
    pub image: u32,
    pub level: u32,
    pub hp: u32,
    pub max_hp: u32,
    pub mp: u32,
    pub max_mp: u32,
    pub status: u32,
}

pub(super) struct Record {
    pub event: Event,
    _raw: String,
}

fn tagged(field: &str, tag: char) -> Option<u32> {
    hex(field.strip_prefix(tag)?)
}

fn position(value: u32) -> Option<usize> {
    (value < 20 || matches!(value,50|51)).then_some(value as usize)
}

fn snapshot(f: &[&str], rider: bool) -> Option<Snapshot> {
    let values = f.get(2+usize::from(rider)..)?;
    Some(Snapshot {
        name: f[0].replace("\\z","|").replace("\\c",",").replace("\\n","\n").replace("\\y","\\"),
        image: hex(f[1])?, level: hex(values.first()?)?, hp: hex(values.get(1)?)?,
        max_hp: hex(values.get(2)?)?, mp: hex(values.get(3)?)?, max_mp: hex(values.get(4)?)?,
        status: hex(values.get(5)?)?,
    })
}

fn plain(s: &str) -> Option<u32> {
    if s.starts_with(|c: char| c.is_ascii_lowercase()) { return None; }
    hex(s)
}

fn results(mut f: &[&str], mut actor: Option<usize>, combination: Option<usize>, physical: bool, skill: Option<u32>) -> Vec<ResultEntry> {
    let mut entries = Vec::new();
    while let Some((&field,rest)) = f.split_first() {
        f = rest;
        if field == "FF" { break; }
        if let Some(pos) = tagged(field,'a').and_then(position) {
            if let [flags,amount,tail @ ..] = f
                && let (Some(flags),Some(amount)) = (tagged(flags,'f'),tagged(amount,'d')) {
                let (actor,target) = combination.map_or((actor,pos),|target| (Some(pos),target));
                entries.push(ResultEntry { gain:0, thrown_item:None, cover:None, ailment:None, actor, target, flags, amount:Some(amount), physical:combination.is_some() });
                f = tail;
            } else { actor = Some(pos); }
            continue;
        }
        if let Some(target) = tagged(field,'d').and_then(position) {
            let flags = f.first().and_then(|v| tagged(v,'f').or_else(|| plain(v)));
            if flags.is_some() { f = &f[1..]; }
            let amount = f.first().and_then(|v| {
                if *v == "FF" && f.len() == 1 { None } else { plain(v) }
            });
            if amount.is_some() { f = &f[1..]; }
            let mut ailment = None;
            let mut thrown_item = None;
            if matches!(skill,Some(200200..=200210)) && let [state,applied,_,item,tail @ ..] = f
                && let (Some(state),Some(applied),Some(item)) = (plain(state),plain(applied),plain(item)) {
                thrown_item = Some(item);
                if applied == 1 && state <= 6 { ailment = Some(state); }
                f = tail;
            }
            let flags = flags.unwrap_or(0);
            let mut cover = None;
            if physical && flags & 0x200 != 0 && let Some(&slot) = f.first()
                && let Some(i) = plain(slot).and_then(position).filter(|&i| i < 20) {
                cover = Some(i);
                f = &f[1..];
            }
            if physical && flags & 0x80010 == 0x80000 && let Some(id) = skill {
                match id/100 {
                    75..=80 => ailment = Some(id/100-74),
                    259 => ailment = Some(1),
                    94 => if let Some(&state) = f.first() && let Some(n @ 1..=6) = plain(state) {
                        ailment = Some(n);
                        f = &f[1..];
                    },
                    _ => {}
                }
            }
            entries.push(ResultEntry { gain:0, thrown_item, cover, ailment, actor, target, flags, amount, physical:physical && amount.is_some() });
            continue;
        }
        if let Some(gain) = tagged(field,'b') {
            if let Some(hit) = entries.last_mut() { hit.gain = gain; }
            continue;
        }
        let Some(pos) = plain(field).and_then(position) else { continue };
        if let Some(&flag) = f.first() && let Some(flags) = tagged(flag,'f') {
            f = &f[1..];
            let amount = f.first().and_then(|v| {
                if let Some(value) = tagged(v,'d') { return Some(value); }
                if (*v == "FF" && f.len() == 1) || f.get(1).is_some_and(|next| next.starts_with('f')) { return None; }
                plain(v)
            });
            if amount.is_some() { f = &f[1..]; }
            let (actor,target) = combination.map_or((actor,pos),|target| (Some(pos),target));
            entries.push(ResultEntry { gain:0, thrown_item:None, cover:None, ailment:None, actor, target, flags, amount, physical:combination.is_some() });
        } else if let Some(amount) = f.first().and_then(|v| tagged(v,'d')) {
            entries.push(ResultEntry { gain:0, thrown_item:None, cover:None, ailment:None, actor, target:pos, flags:0, amount:Some(amount), physical:false });
            f = &f[1..];
        }
    }
    entries
}

fn event(f: &[&str]) -> Option<Event> {
    let num = |i: usize| hex(f.get(i)?);
    let tag = |i: usize,c| tagged(f.get(i)?,c);
    let pos = |i,c| position(tag(i,c)?);
    let list = || f[1..].iter().take_while(|v| **v != "FF").filter_map(|v| position(hex(v)?)).collect();
    Some(match f[0] {
        "SKL" => {
            let id = tag(1,'s')?;
            let cost = tag(2,'f')?;
            let body = f.get(6..)?;
            let start = body.iter().take(3).position(|v| v.starts_with('a'))?;
            let caster = position(tagged(body[start],'a')?)?;
            let weapon = tagged(body[0],'w');
            let animation = if start > 0 && weapon.is_none() { Some(plain(body[0])?) } else { None };
            let mut visual = Visual {
                summons:Vec::new(), appearance:None,
                _image:tag(3,'i')?, _level:tag(4,'l')?, _parameter:tag(5,'p')?,
                weapon, animation, effect:if start == 2 { Some(plain(body[1])?) } else { None },
            };
            if id == 0x66bc && body.get(start+1) == Some(&"dFFFFFFFF") {
                Event::Appearance(caster,hex(body.get(start+2)?)?)
            } else {
                let payload = &body[start+1..];
                if matches!(visual.weapon,Some(1..=3))
                    && payload.first().and_then(|v| tagged(v,'d')).and_then(position).is_some()
                    && payload.get(1).and_then(|v| tagged(v,'f')).is_some() {
                    visual.weapon = Some(0);
                }
                let mut results = match id/100 {
                    93 => {
                        let mut rest = payload;
                        while !rest.is_empty() && rest[0] != "FF" {
                            let packet = rest.get(..9)?;
                            let slot = plain(packet[0]).and_then(position).filter(|&i| i < 20)?;
                            let mut fields = ["";8];
                            fields.copy_from_slice(&packet[1..]);
                            fields[1] = fields[1].strip_prefix('a')?;
                            visual.summons.push((slot,snapshot(&fields,false)?));
                            rest = &rest[9..];
                        }
                        Vec::new()
                    }
                    263 => {
                        tagged(payload.first()?,'d').and_then(position)?;
                        visual.appearance = Some(plain(payload.get(1)?)?);
                        Vec::new()
                    }
                    _ => results(payload,Some(caster),None,animation.is_none(),Some(id)),
                };
                if id/100 == 12 && let Some(amount) = body.get(start+1).and_then(|v| tagged(v,'d')) {
                    results.clear();
                    results.push(ResultEntry { gain:0, thrown_item:None, cover:None, ailment:None, actor:Some(caster), target:caster, flags:0, amount:Some(amount), physical:false });
                }
                Event::Skill { id, cost, caster, visual, results, index:0 }
            }
        }
        "CMB" => {
            let mut results = results(f.get(2..)?,None,Some(pos(1,'d')?),true,None);
            if results.is_empty() { return None; }
            for i in 0..results.len() {
                let victim = results[i].victim();
                let death = results[i].flags & 0x60;
                if death & 0x20 != 0 && let Some(last) = results[i+1..].iter_mut().rev().find(|h| h.victim() == victim) {
                    last.flags |= death;
                    results[i].flags &= !0x60;
                }
            }
            Event::Combination { results,index:0 }
        }
        "ESC" => Event::Escape(pos(1,'e')?,tag(2,'f')?),
        "bg" => Event::Guard(position(num(1)?)?),
        "POS" => Event::Swap(position(num(1)?)?),
        "CLR" => Event::Clear(list()),
        "SUP" => Event::Support(list()),
        "MON" => Event::Pet(pos(1,'m')?,if num(2)? == 1 {
            Some((tag(3,'p')? as usize,snapshot(f.get(4..)?,false)?))
        } else { None }),
        "EQU" => Event::Equipment(position(num(1)?)?,num(2)?),
        "ITM" => {
            let kind = tag(1,'e')?;
            let actor = pos(2,'r').or_else(|| pos(2,'a'))?;
            let targets = if kind == 6 {
                vec![ResultEntry { gain:0, thrown_item:None, cover:None, ailment:None, actor:Some(actor), target:pos(3,'d')?, flags:num(4)?, amount:None, physical:false }]
            } else {
                let start = if kind == 0 { 4 } else { 3 };
                results(f.get(start..)?,Some(actor),None,false,None)
            };
            Event::Item(kind,actor,targets,kind == 0 && num(3)? == 1)
        }
        "CFP" => Event::Mp(pos(1,'a')?,tag(2,'d')?),
        "BST" => Event::Fever(pos(1,'a')?,tag(2,'t')?),
        "PSN" => {
            let kind = num(1)?;
            let amount = tag(5,if kind == 0 { 'f' } else { 'd' })?;
            Event::Status(pos(3,'a')?,kind,amount)
        }
        "ANR" => Event::Recovery(pos(1,'a')?),
        "CHT" => Event::Message(f.get(5)?.to_string()),
        "REB" => Event::Transform(pos(1,'a')?,tag(3,'g')?,tag(2,'f')? & 0x80000 != 0,
            tag(4,'a').filter(|&element| element < 4)),
        "CBC" => Event::Update(position(num(1)?)?,[num(2)?,num(3)?,num(4)?,num(5)?,num(6)?]),
        "RID" => {
            let rider = if f.len() >= 14 { Some(snapshot(&f[5..],true)?) } else { None };
            let pet = if num(1)? == 0 { Some(snapshot(f.get(14..)?,false)?) } else { None };
            Event::Ride(pos(2,'a')?,pos(3,'d')?,rider,pet)
        }
        "GMN" => Event::Guardian(pos(1,'m')?,if num(2)? == 0 { None } else { Some(snapshot(f.get(6..)?,false)?) }),
        "PLV" => Event::PetLeave(pos(1,'a')?),
        "ACT" | "PDN" | "PUE" => Event::Marker(f[0].into(),position(num(1)?)?),
        "PNO" => Event::Marker(f[0].into(),pos(1,'a')?),
        "END" => Event::End,
        _ => return None,
    })
}

fn header(field: &str) -> bool {
    matches!(field,"SKL"|"CMB"|"ESC"|"bg"|"POS"|"CLR"|"SUP"|"MON"|"EQU"|"ITM"|"CFP"|"PSN"|
        "ANR"|"CHT"|"REB"|"CBC"|"RID"|"GMN"|"PLV"|"ACT"|"PDN"|"PUE"|"PNO"|"BST"|"DSK"|"END")
}

pub(super) fn records(mut f: &[&str]) -> Vec<Record> {
    let mut records = Vec::new();
    while let Some(&op) = f.first() {
        let protected = match op {
            "CHT" => 6,
            "MON" if f.get(2) == Some(&"1") => 12,
            "GMN" if f.get(2) != Some(&"0") => 14,
            "RID" if f.get(1) == Some(&"0") => 22,
            "RID" if f.get(6..14).is_some_and(|s| s.iter().all(|v| hex(v).is_some())) => 14,
            _ => 1,
        };
        let end = (protected..f.len()).find(|&i| {
            if f[i] == "CBC" {
                return f.get(i+1..i+9).is_some_and(|s| s.iter().all(|v| plain(v).is_some())
                    && hex(s[0]).and_then(position).is_some());
            }
            header(f[i])
        }).unwrap_or(f.len());
        let (fields,tail) = f.split_at(end);
        records.push(Record {
            event: event(fields).unwrap_or(Event::Other),
            _raw: fields.join("|"),
        });
        f = tail;
    }
    records
}
