mod controls;
mod batch;
pub(crate) mod combat;
mod conditions;
mod series;
pub(crate) use controls::{mouse_position, is_mouse_button_down};

use cg_pipe::{Command, Reply, Request, Status};
use macroquad::prelude::{Image, get_fps, get_screen_data, screen_dpi_scale, screen_height, screen_width};
use std::io;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::{mpsc, oneshot, watch};

#[derive(Clone, Copy)]
struct Frame {
    scene: &'static str,
    number: u64,
    time: Instant,
    fps: i32,
    width: u32,
    height: u32,
}

enum Output { Done, Image(Image), State(cg_pipe::Value) }
type Response = Result<Output, &'static str>;
type Answer = oneshot::Sender<Response>;
type Job = (Command, Answer);

pub(crate) fn center(rect: macroquad::prelude::Rect) -> [i32;2] {
    let p = rect.center();
    [p.x.round() as i32, p.y.round() as i32]
}

#[derive(Default)]
struct Trace {
    frame: u64,
    serial: u64,
    failure: u64,
    events: std::collections::VecDeque<cg_pipe::Value>,
}

thread_local! {
    static TRACE: std::cell::RefCell<Option<Trace>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn event(kind: &str, value: &str) {
    TRACE.with_borrow_mut(|trace| {
        let Some(t) = trace else { return };
        if t.events.len() == 128 { t.events.pop_front(); }
        t.serial += 1;
        if kind == "gm_notice" && (value.starts_with("GM command failed") ||
            value.starts_with("GM command denied") || value.starts_with("Unknown GM")) {
            t.failure = t.serial;
        }
        t.events.push_back(cg_pipe::json!({"id":t.serial,"frame":t.frame,"kind":kind,"value":value}));
    });
}

pub(crate) fn packet(kind: &str, op: &str) {
    if !op.is_empty() && op.len() <= 12 && op.bytes().all(|b| b.is_ascii_alphanumeric()) {
        event(kind, op);
    }
}

fn failure_id() -> u64 {
    TRACE.with_borrow(|t|t.as_ref().map_or(0,|t|t.failure))
}

fn revision() -> u64 {
    TRACE.with_borrow(|t|t.as_ref().map_or(0,|t|t.serial))
}

pub(crate) fn diagnostics() -> cg_pipe::Value {
    TRACE.with_borrow(|t| cg_pipe::json!(t.as_ref().map(|t| &t.events)))
}

pub struct Bridge {
    frames: watch::Sender<Frame>,
    jobs: mpsc::Receiver<Job>,
    controls: controls::Controls,
    batch: Option<batch::Batch>,
    waits: Vec<conditions::Wait>,
    series: Option<series::Series>,
    session: Option<(crate::scene::SessionJob, Answer)>,
    capture: Option<Answer>,
}

impl Bridge {
    pub fn publish(&mut self, scene: &'static str) {
        self.frames.send_modify(|frame| {
            frame.scene = scene;
            frame.number += 1;
            frame.time = Instant::now();
            frame.fps = get_fps();
            frame.width = screen_width() as u32;
            frame.height = screen_height() as u32;
        });
    }

    pub fn poll(&mut self, input: &mut crate::input::FrameInput, scenes: &mut crate::scene::SceneManager) {
        TRACE.with_borrow_mut(|trace| {
            trace.get_or_insert_default().frame = self.frames.borrow().number + 1;
        });
        let manual = self.controls.manual(input);
        if let Some(run) = scenes.combat().and_then(Option::as_mut) {
            if manual || run.expired() {
                let reason = if manual { "manual input" } else { "timeout or disconnect" };
                if let Some(run) = scenes.combat().and_then(Option::take) { run.finish(reason); }
            }
        }
        for _ in 0..8 {
            let Ok((command, answer)) = self.jobs.try_recv() else { break };
            if answer.is_closed() { continue; }
            if !matches!(&command, Command::Stop | Command::Read(_) | Command::Screenshot | Command::Wait {..}) &&
                (self.session.is_some() || self.series.is_some() || self.batch.is_some() || self.controls.busy() ||
                    manual || scenes.combat().is_some_and(|s|s.is_some())) {
                let _ = answer.send(Err("input busy"));
                continue;
            }
            match command {
                Command::Session(plan) => {
                    self.controls.stop();
                    self.session = Some((crate::scene::SessionJob::new(plan),answer));
                }
                Command::Series {character,encounters,min_hp} => {
                    self.controls.stop();
                    self.series = series::Series::begin(character,encounters,min_hp,answer);
                }
                Command::Combat(plan) => {
                    if let Some(slot) = scenes.combat() {
                        self.controls.stop();
                        *slot = combat::Run::start(plan,answer);
                    } else { let _ = answer.send(Err("not in battle")); }
                }
                Command::Wait {topic,pointer,equals,timeout_ms} => {
                    if self.waits.len() >= 8 { let _ = answer.send(Err("too many waits")); }
                    else { self.waits.push(conditions::Wait::new(topic,pointer,equals,timeout_ms,answer)); }
                }
                Command::Batch { character, lines } => self.batch = batch::Batch::begin(lines,character,answer),
                Command::Input(steps) => self.controls.begin(steps, answer),
                Command::Walk { group, floor, x, y } => {
                    let _ = answer.send(scenes.walk(group,floor,x,y).map(Output::State));
                }
                Command::Gm { character, line } => {
                    let result = scenes.gm(&character, &line).map(Output::State);
                    let _ = answer.send(result);
                }
                Command::Read(topic) => {
                    let data = scenes.snapshot(topic).map(|data| Output::State(cg_pipe::json!({
                        "frame": self.frames.borrow().number, "scene": scenes.screen_name(), "value": data,
                    })));
                    let _ = answer.send(data);
                }
                Command::Stop => {
                    if let Some((_,answer)) = self.session.take() { let _ = answer.send(Err("session stopped")); }
                    if let Some(series) = self.series.take() { series.finish("stopped"); }
                    if let Some(run) = scenes.combat().and_then(Option::take) { run.finish("stopped"); }
                    self.waits.clear();
                    if let Some(batch) = self.batch.take() { batch.stop("stopped"); }
                    self.controls.stop();
                    scenes.stop_walk();
                    let _ = answer.send(Ok(Output::Done));
                }
                Command::Screenshot if self.capture.is_none() => self.capture = Some(answer),
                Command::Screenshot => { let _ = answer.send(Err("capture busy")); }
            }
        }
        if let Some(series) = self.series.take() {
            self.series = series.tick(scenes,manual);
        }
        if !self.waits.is_empty() {
            let number = self.frames.borrow().number;
            self.waits.retain_mut(|w|w.pending(scenes,number));
        }
        if let Some(batch) = self.batch.take() {
            if self.controls.manual(input) { batch.stop("manual input"); }
            else { self.batch = batch.tick(scenes); }
        }
        self.controls.apply(input, scenes.modal());
        if let Some((mut job,answer)) = self.session.take() {
            if answer.is_closed() { return; }
            if manual {
                let _ = answer.send(Err("session interrupted by manual input"));
                return;
            }
            match job.tick(scenes,input) {
                Ok(None) => self.session = Some((job,answer)),
                Ok(Some(data)) => { let _ = answer.send(Ok(Output::State(data))); }
                Err(reason) => { let _ = answer.send(Err(reason)); }
            }
        }
    }

    pub fn drawn(&mut self) {
        self.controls.finish_frame();
        let Some(answer) = self.capture.take() else { return };
        if answer.is_closed() { return; }
        let pixels = screen_width() * screen_height() * screen_dpi_scale().powi(2);
        let result = if pixels > 0.0 && pixels <= cg_pipe::MAX_PIXELS as f32 {
            Ok(Output::Image(get_screen_data()))
        } else {
            Err("invalid or oversized framebuffer")
        };
        let _ = answer.send(result);
    }
}

pub fn start() -> Option<Bridge> {
    if !std::env::args_os().skip(1).any(|arg| arg == "--mcp") { return None; }
    let (tx, rx) = watch::channel(Frame {
        scene: "Starting", number: 0, time: Instant::now(), fps: 0, width: 0, height: 0,
    });
    let (jobs, queue) = mpsc::channel(8);
    let worker = std::thread::Builder::new().name("cg-pipe".into()).spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread().enable_all().build()
            .and_then(|runtime| runtime.block_on(serve(rx, jobs)));
        if let Err(error) = result {
            log::warn!("MCP pipe stopped: {error}");
        }
    });
    if let Err(error) = worker {
        log::warn!("Cannot start MCP pipe: {error}");
        return None;
    }
    Some(Bridge { frames: tx, jobs: queue, controls: Default::default(), capture: None,
        batch: None, waits: Vec::new(), series: None, session: None })
}

async fn serve(mut frames: watch::Receiver<Frame>, jobs: mpsc::Sender<Job>) -> io::Result<()> {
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
        let jobs = jobs.clone();
        tokio::spawn(async move {
            let exchange = async {
                cg_pipe::send(&mut pipe, &status).await?;
                if pipe.read_u8().await? != 2 { return Ok::<(), io::Error>(()); }
                let request: Request = cg_pipe::receive(&mut pipe).await?;
                let (answer, result) = oneshot::channel();
                let response = if request.instance_id != status.instance_id {
                    Err("instance changed")
                } else if jobs.try_send((request.command, answer)).is_err() {
                    Err("client busy")
                } else {
                    tokio::select! {
                        _ = pipe.read_u8() => return Ok(()),
                        value = result => value.unwrap_or(Err("client stopped")),
                    }
                };
                match response {
                    Ok(Output::Image(image)) => {
                        let header = Reply::Image { width: image.width, height: image.height };
                        cg_pipe::send(&mut pipe, &header).await?;
                        pipe.write_all(&image.bytes).await?;
                    }
                    Ok(Output::Done) => cg_pipe::send(&mut pipe, &Reply::Done).await?,
                    Ok(Output::State(value)) => cg_pipe::send(&mut pipe, &Reply::State(value)).await?,
                    Err(msg) => cg_pipe::send(&mut pipe, &Reply::Error(msg.into())).await?,
                }
                pipe.read_u8().await?;
                Ok(())
            };
            let _ = tokio::time::timeout(Duration::from_secs(48), exchange).await;
        });
    }
}
