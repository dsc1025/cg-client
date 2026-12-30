use serde::{Deserialize, Serialize};
pub mod gm;
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const DIRECTORY: &str = r"\\.\pipe\";
pub const PREFIX: &str = "cg-client-v4-";
pub const MAX_PIXELS: usize = 4096 * 2160;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Button { Left, Right, Middle }

#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Move { x: u32, y: u32 },
    Click { x: u32, y: u32, button: Button, hold_ms: Option<u32> },
    Drag { x: u32, y: u32, to_x: u32, to_y: u32, button: Button, duration_ms: u32 },
    Scroll { x: u32, y: u32, delta: i32 },
    Keys { keys: Vec<String>, hold_ms: Option<u32> },
    Text { text: String },
    Wait { duration_ms: u32 },
}

#[derive(Serialize, Deserialize)]
pub enum Session {
    Login { server: Option<usize>, account: String, password: Option<String>, role: RoleTarget },
    Select(RoleTarget),
    Relogin,
    Switch(RoleTarget),
}

#[derive(Serialize, Deserialize)]
pub enum RoleTarget { Slot(usize), Name(String) }

#[derive(Serialize, Deserialize)]
pub enum Command {
    Session(Session),
    Screenshot, Input(Vec<Step>), Stop, Read(Topic),
    Wait { topic: Topic, pointer: String, equals: Value, timeout_ms: u32 },
    Combat(Combat),
    Series { character: String, encounters: u32, min_hp: u32 },
    Gm { character: String, line: String },
    Batch { character: String, lines: Vec<String> },
    Walk { group: i32, floor: u32, x: i32, y: i32 },
}

#[derive(Serialize, Deserialize)]
pub struct Combat {
    pub order: Order,
    pub target: Option<usize>,
    pub rounds: u32,
    pub pet_tech: Option<i32>,
    pub timeout_ms: u32,
}

#[derive(Serialize, Deserialize)]
pub enum Order {
    Attack, Guard, Escape, Pet(i32),
    Skill { id: i32, levels: Vec<u32>, variant: Option<String> },
}

pub use serde_json::{Value, json};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Player, Map, Entities, Dialog, Skills, Pets, Inventory, Battle, Social, Diagnostics,
}

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub instance_id: String,
    pub command: Command,
}

#[derive(Serialize, Deserialize)]
pub enum Reply {
    Done,
    State(Value),
    Error(String),
    Image { width: u16, height: u16 },
}

pub fn path(pid: u32) -> String {
    format!("{DIRECTORY}{PREFIX}{pid}")
}

#[derive(Serialize, Deserialize)]
pub struct Status {
    pub instance_id: String,
    pub pid: u32,
    pub version: String,
    pub scene: String,
    pub frame: u64,
    pub frame_age_ms: u64,
    pub fps: i32,
    pub width: u32,
    pub height: u32,
}

pub async fn send(writer: &mut (impl AsyncWrite + Unpin), status: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(status)?;
    if bytes.len() > 1048576 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "message too large"));
    }
    writer.write_u32_le(bytes.len() as u32).await?;
    writer.write_all(&bytes).await
}

pub async fn receive<T: serde::de::DeserializeOwned>(reader: &mut (impl AsyncRead + Unpin)) -> io::Result<T> {
    let len = reader.read_u32_le().await?;
    if len > 1048576 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "oversized message"));
    }
    let mut bytes = vec![0; len as usize];
    reader.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}
