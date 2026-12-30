use cg_pipe::Status;
use serde_json::{Value, json};
use std::io;
use std::os::windows::io::AsRawHandle;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;

async fn connect(pid: u32) -> io::Result<(NamedPipeClient, Status)> {
    let path = cg_pipe::path(pid);
    let mut pipe = loop {
        match ClientOptions::new().open(&path) {
            Ok(pipe) => break pipe,
            Err(error) if error.raw_os_error() == Some(231) => sleep(Duration::from_millis(20)).await,
            Err(error) => return Err(error),
        }
    };
    let mut owner = 0;
    // The pipe owns the handle throughout the call and owner is writable.
    if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut owner) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if owner != pid {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "pipe owner mismatch"));
    }
    let status: Status = cg_pipe::receive(&mut pipe).await?;
    if status.pid != pid || instance_pid(&status.instance_id) != Some(pid) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid instance identity"));
    }
    Ok((pipe, status))
}

async fn query(pid: u32) -> io::Result<Status> {
    let (mut pipe, status) = connect(pid).await?;
    pipe.write_u8(1).await?;
    Ok(status)
}

pub enum Output { Done, State(Value), Image(image::RgbaImage) }

pub async fn execute(id: String, command: cg_pipe::Command) -> io::Result<Output> {
    let pid = instance_pid(&id).ok_or_else(|| io::Error::other("invalid instance_id"))?;
    let seconds = match &command {
        cg_pipe::Command::Wait { .. } => 23,
        cg_pipe::Command::Session(_) | cg_pipe::Command::Combat(_) | cg_pipe::Command::Series {..} => 49,
        _ => 15,
    };
    timeout(Duration::from_secs(seconds), async {
        let (mut pipe, status) = connect(pid).await?;
        if status.instance_id != id { return Err(io::Error::other("instance changed")); }
        pipe.write_u8(2).await?;
        cg_pipe::send(&mut pipe, &cg_pipe::Request { instance_id: id, command }).await?;
        let result = match cg_pipe::receive(&mut pipe).await? {
            cg_pipe::Reply::Done => Ok(Output::Done),
            cg_pipe::Reply::State(value) => Ok(Output::State(value)),
            cg_pipe::Reply::Error(message) => Err(io::Error::other(message)),
            cg_pipe::Reply::Image { width, height } => {
                let pixels = width as usize * height as usize;
                if pixels == 0 || pixels > cg_pipe::MAX_PIXELS {
                    return Err(io::Error::other("invalid screenshot dimensions"));
                }
                let mut image = image::RgbaImage::new(width.into(), height.into());
                pipe.read_exact(&mut *image).await?;
                Ok(Output::Image(image))
            }
        };
        pipe.write_u8(1).await?;
        result
    }).await.map_err(|_| io::Error::other("command timed out; check state before retrying"))?
}

fn instance_pid(id: &str) -> Option<u32> {
    let (pid, started) = id.split_once('-')?;
    started.parse::<u128>().ok()?;
    pid.parse().ok()
}

async fn probe(pid: u32) -> io::Result<Status> {
    timeout(Duration::from_millis(800), query(pid)).await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "client status timed out"))?
}

pub async fn status(id: &str) -> io::Result<Status> {
    let pid = instance_pid(id)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid instance_id"))?;
    let status = probe(pid).await?;
    if status.instance_id != id {
        return Err(io::Error::new(io::ErrorKind::NotFound, "instance changed, call client_list"));
    }
    Ok(status)
}

pub async fn list() -> io::Result<Value> {
    let mut probes = JoinSet::new();
    for entry in std::fs::read_dir(cg_pipe::DIRECTORY)? {
        let name = entry?.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.strip_prefix(cg_pipe::PREFIX))
            .and_then(|s| s.parse::<u32>().ok()) else { continue };
        probes.spawn(async move { (pid, probe(pid).await) });
    }
    let mut clients = Vec::new();
    let mut errors = Vec::new();
    while let Some(result) = probes.join_next().await {
        let (pid, response) = result.map_err(io::Error::other)?;
        match response {
            Ok(status) => clients.push(status),
            Err(error) => errors.push(json!({"pid": pid, "error": error.to_string()})),
        }
    }
    clients.sort_by_key(|client| client.pid);
    Ok(json!({"clients": clients, "errors": errors}))
}
