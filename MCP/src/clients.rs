use cg_pipe::Status;
use serde_json::{Value, json};
use std::io;
use std::os::windows::io::AsRawHandle;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;

async fn query(pid: u32) -> io::Result<Status> {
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
    let status = cg_pipe::receive(&mut pipe).await?;
    pipe.write_u8(1).await?;
    if status.pid != pid || instance_pid(&status.instance_id) != Some(pid) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid instance identity"));
    }
    Ok(status)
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
