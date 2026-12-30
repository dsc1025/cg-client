use rmcp::schemars;
use serde_json::{Value, json};
use std::io::{self, BufRead};

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind { Job, Skill, Tech, Enemy, Item }

#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct Lookup {
    pub kind: Kind,
    pub query: String,
}

pub fn lookup(q: Lookup) -> io::Result<Value> {
    let (file,name_col,id_col) = match q.kind {
        Kind::Job => ("jobs.txt",0,2),
        Kind::Skill => ("skill.txt",0,1),
        Kind::Tech => ("tech.txt",0,3),
        Kind::Enemy => ("enemy.txt",0,2),
        Kind::Item => ("itemset.txt",1,11),
    };
    let query = q.query.trim();
    if query.is_empty() { return Err(io::Error::other("enter a name or numeric ID")); }
    let id = query.parse::<i32>().ok();
    let exe = std::env::current_exe()?;
    let root = exe.ancestors().find(|p|p.file_name().is_some_and(|n|n=="target"))
        .and_then(|p|p.parent()).and_then(|p|p.parent())
        .ok_or_else(||io::Error::other("expected cg-client/target/.../cg-mcp.exe"))?;
    let input = std::fs::File::open(root.join("cg-server/data").join(file))?;
    let mut rows = Vec::new();
    let mut total = 0usize;
    for line in io::BufReader::new(input).lines() {
        let line = line?;
        let line = line.trim_start_matches('\u{feff}');
        let Some(number) = line.split('\t').nth(id_col).and_then(|s|s.parse::<i32>().ok()) else { continue };
        let Some(name) = line.split('\t').nth(name_col) else { continue };
        if number < 0 || !id.map_or_else(||name.contains(query),|n|n==number) { continue; }
        total += 1;
        if rows.len() < 40 { rows.push(json!({"id":number,"name":name})); }
    }
    Ok(json!({"source":file,"matches":total,"rows":rows}))
}
