use cg_pipe::Status;
use macroquad::prelude::{get_fps, screen_height, screen_width};
use std::io;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncReadExt;
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::watch;

#[derive(Clone, Copy)]
struct Frame {
    scene: &'static str,
    number: u64,
    time: Instant,
    fps: i32,
    width: u32,
    height: u32,
}

pub struct Bridge(watch::Sender<Frame>);

impl Bridge {
    pub fn publish(&mut self, scene: &'static str) {
        self.0.send_modify(|frame| {
            frame.scene = scene;
            frame.number += 1;
            frame.time = Instant::now();
            frame.fps = get_fps();
            frame.width = screen_width() as u32;
            frame.height = screen_height() as u32;
        });
    }
}

pub fn start() -> Option<Bridge> {
    if !std::env::args_os().skip(1).any(|arg| arg == "--mcp") { return None; }
    let (tx, rx) = watch::channel(Frame {
        scene: "Starting", number: 0, time: Instant::now(), fps: 0, width: 0, height: 0,
    });
    let worker = std::thread::Builder::new().name("cg-pipe".into()).spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread().enable_all().build()
            .and_then(|runtime| runtime.block_on(serve(rx)));
        if let Err(error) = result {
            log::warn!("MCP pipe stopped: {error}");
        }
    });
    if let Err(error) = worker {
        log::warn!("Cannot start MCP pipe: {error}");
        return None;
    }
    Some(Bridge(tx))
}

async fn serve(mut frames: watch::Receiver<Frame>) -> io::Result<()> {
    let pid = std::process::id();
    let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let instance_id = format!("{pid}-{started}");
    let path = cg_pipe::path(pid);
    let mut options = ServerOptions::new();
    options.reject_remote_clients(true).first_pipe_instance(true);
    let mut listener = options.create(&path)?;
    options.first_pipe_instance(false);
    log::info!("MCP ready: {instance_id}");
    loop {
        tokio::select! {
            result = frames.changed() => {
                if result.is_err() { return Ok(()); }
                continue;
            }
            result = listener.connect() => result?,
        }
        let mut pipe = listener;
        listener = options.create(&path)?;
        let frame = *frames.borrow();
        let status = Status {
            instance_id: instance_id.clone(),
            pid,
            version: env!("CARGO_PKG_VERSION").into(),
            scene: frame.scene.into(),
            frame: frame.number,
            frame_age_ms: frame.time.elapsed().as_millis() as u64,
            fps: frame.fps,
            width: frame.width,
            height: frame.height,
        };
        tokio::spawn(async move {
            let exchange = async {
                cg_pipe::send(&mut pipe, &status).await?;
                pipe.read_u8().await
            };
            let _ = tokio::time::timeout(Duration::from_secs(1), exchange).await;
        });
    }
}
