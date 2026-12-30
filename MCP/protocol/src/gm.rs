pub const CATALOG: &[(&str,&str,&str)] = &[
    ("query", "help", "[help] or [help command]"),
    ("query", "showVersion", "[showVersion]"),
    ("query", "infobattle", "[infobattle]"),
    ("query", "checkfavor", "[checkfavor]"),
    ("query", "checkroomid", "[checkroomid]"),
    ("query", "checktitle", "[checktitle]"),
    ("query", "skillslot", "[skillslot]"),
    ("query", "skillinfo", "[skillinfo]"),
    ("query", "checkskilllv", "[checkskilllv]"),
    ("query", "techinfo", "[techinfo skill-index]"),
    ("query", "petinfo", "[petinfo pet-slot]"),
    ("query", "iteminfo", "[iteminfo]"),
    ("query", "pooliteminfo", "[pooliteminfo]"),
    ("query", "infoalbum", "[infoalbum]"),
    ("query", "inforecipe", "[inforecipe]"),
    ("query", "checkendflg", "[checkendflg flag]"),
    ("query", "checknowflg", "[checknowflg flag]"),
    ("query", "checkrecipe", "[checkrecipe]"),
    ("query", "checkdpnum", "[checkdpnum]"),
    ("query", "checkmaxpphl", "[checkmaxpphl]"),
    ("query", "checkoinum", "[checkoinum]"),
    ("query", "stampcount", "[stampcount slot]"),
    ("map", "warp", "[warp map-group floor x y]"),
    ("map", "shortwarp", "[shortwarp dx dy]"),
    ("map", "warpsearch", "[warpsearch]"),
    ("map", "npcsearch", "[npcsearch]"),
    ("map", "battlein", "[battlein]"),
    ("map", "noencount", "[noencount]"),
    ("map", "battlemap", "[battlemap]"),
    ("player", "level", "[level level]"),
    ("player", "exp", "[exp amount]"),
    ("player", "lvup", "[lvup points]"),
    ("player", "hp", "[hp amount]"),
    ("player", "fp", "[fp amount]"),
    ("player", "gold", "[gold amount]"),
    ("player", "heal", "[heal]"),
    ("player", "sick", "[sick level]"),
    ("player", "charm", "[charm value]"),
    ("player", "setinjury", "[setinjury 0-100]"),
    ("player", "setpenalty", "[setpenalty 0-5]"),
    ("player", "stamina", "[stamina amount]"),
    ("player", "dex", "[dex amount]"),
    ("player", "int", "[int amount]"),
    ("player", "vital", "[vital raw-value]"),
    ("player", "str", "[str raw-value]"),
    ("player", "tgh", "[tgh raw-value]"),
    ("player", "quick", "[quick raw-value]"),
    ("player", "magic", "[magic raw-value]"),
    ("player", "setjob", "[setjob job-id]"),
    ("player", "luck", "[luck value]"),
    ("player", "dp", "[dp amount]"),
    ("skills", "setskill", "[setskill slot skill-id]"),
    ("skills", "setskilllv", "[setskilllv slot level]"),
    ("skills", "setskillslot", "[setskillslot capacity]"),
    ("skills", "setallskilllv", "[setallskilllv level]"),
    ("skills", "setskillexp", "[setskillexp slot experience]"),
    ("skills", "skillsort", "[skillsort slot]"),
    ("pets", "makepet", "[makepet enemy-id]"),
    ("pets", "makerandpet", "[makerandpet]"),
    ("pets", "petexp", "[petexp slot experience]"),
    ("pets", "setpettech", "[setpettech pet-slot skill-slot tech-id]"),
    ("pets", "loyalty", "[loyalty pet-slot value]"),
    ("items", "additem", "[additem item-id] or [additem quantity item-id]"),
    ("items", "additemmax", "[additemmax item-id] or [additemmax stacks item-id]"),
    ("items", "addautoitem", "[addautoitem template-id level]"),
    ("items", "addranditem", "[addranditem]"),
    ("items", "setdur", "[setdur slot durability]"),
    ("items", "addrecipeitem", "[addrecipeitem recipe-id]"),
    ("progress", "entryalbum", "[entryalbum album-id flag]"),
    ("progress", "setalbumflg", "[setalbumflg album-id flag]"),
    ("progress", "setrecipeflg", "[setrecipeflg recipe-id flag]"),
    ("progress", "setendflg", "[setendflg flag]"),
    ("progress", "setnowflg", "[setnowflg flag]"),
];

pub fn validated(line: &str) -> Option<&str> {
    let body = line.strip_prefix('[')?.strip_suffix(']')?;
    if line.len() > 120 || !body.is_ascii() { return None; }
    let mut fields = body.split(' ');
    let name = fields.next()?;
    let (_,_,usage) = CATALOG.iter().find(|(_,n,_)| *n == name)?;
    let args: Vec<_> = fields.collect();
    if !usage.split(" or ").any(|s| s.split_whitespace().count() == args.len()+1) {
        return None;
    }
    if name == "help" {
        return args.first().is_none_or(|arg| CATALOG.iter().any(|(_,n,_)| n == arg)).then_some(name);
    }
    let values = args.iter().map(|s|s.parse::<i32>().ok()).collect::<Option<Vec<_>>>()?;
    if name != "shortwarp" && values.iter().any(|n| *n < 0) { return None; }
    let valid = match (name, values.as_slice()) {
        ("setskillslot",[n]) => (10..=15).contains(n),
        ("setallskilllv",[n]) | ("setskilllv",[_,n]) => (1..=10).contains(n),
        ("setpettech",[pet,slot,_]) => *pet < 5 && *slot < 10,
        ("petinfo"|"petexp"|"loyalty",[pet,..]) => *pet < 5,
        ("additem"|"additemmax",[n,_]) => *n > 0,
        ("setinjury",[n]) => *n <= 100,
        ("setpenalty",[n]) => *n <= 5,
        _ => true,
    };
    valid.then_some(name)
}
