use serde::{Deserialize, Serialize};
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const DIRECTORY: &str = r"\\.\pipe\";
pub const PREFIX: &str = "cg-client-v1-";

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

pub async fn send(writer: &mut (impl AsyncWrite + Unpin), status: &Status) -> io::Result<()> {
    let bytes = serde_json::to_vec(status)?;
    writer.write_u32_le(bytes.len() as u32).await?;
    writer.write_all(&bytes).await
}

pub async fn receive(reader: &mut (impl AsyncRead + Unpin)) -> io::Result<Status> {
    let len = reader.read_u32_le().await?;
    if len > 4096 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "oversized status"));
    }
    let mut bytes = vec![0; len as usize];
    reader.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}
