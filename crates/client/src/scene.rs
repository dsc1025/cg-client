#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
mod animation;
mod album;
mod assets;
pub(crate) use assets::take_icon_timings;
mod audio_browser;
mod browser;
mod grid;
mod bag;
mod desktop;
pub(crate) use desktop::apply_preferences;
mod messages;
mod pets;
mod skills;
mod status;
mod login;
#[cfg(all(windows, feature = "automation"))]
pub(crate) use login::automatic::SessionJob;
mod servers;
mod transition;
mod world;

use transition::{Screen, Transition};

use cg_core::resources::Resources;
use macroquad::prelude::*;

use crate::input::FrameInput;
use crate::audio::Audio;
use crate::config::AudioConfig;

struct RowDrag<T> {
    source: T,
    start: Vec2,
    moved: bool,
}

impl<T: Copy> RowDrag<T> {
    fn update(state: &mut Option<Self>, input: &FrameInput, hit: Option<T>) -> Option<(T,T,bool)> {
        let mouse: Vec2 = input.position.into();
        if input.left.pressed {
            *state = hit.map(|source| Self { source, start: mouse, moved: false });
        }
        let drag = state.as_mut()?;
        drag.moved |= drag.start.distance_squared(mouse) >= 25.0;
        if input.left.down && !input.left.released { return None; }
        let drag = state.take()?;
        if !input.left.released { return None; }
        Some((drag.source,hit?,drag.moved))
    }

    fn highlight(&self, rect: Rect, source: bool) {
        if !self.moved { return; }
        if rect.contains(mouse_position().into()) {
            draw_rectangle_lines(rect.x,rect.y,rect.w,rect.h,3.0,GOLD);
        } else if source {
            draw_rectangle_lines(rect.x,rect.y,rect.w,rect.h,2.0,SKYBLUE);
        }
    }
}

fn menu_slot(index: usize) -> Rect {
    let reserve = if screen_width() >= 850.0 { 168.0 } else { 8.0 };
    let step = ((screen_width()-reserve)/9.0).min(78.0).max(8.0);
    Rect::new(8.0+index as f32*step,screen_height()-36.0,step-8.0,34.0)
}

const OPENING_SECONDS: f32 = 1.8;

pub struct SceneManager {
    current: Scene,
    transition: Transition,
    resources: Resources,
    effects: assets::Effects,
    audio: Audio,
    servers: servers::Picker,
    ui: crate::ui::Ui,
    quit_after_save: bool,
}

impl SceneManager {
    #[cfg(all(windows, feature = "automation"))]
    pub(crate) fn automation_ready(&self) -> bool {
        !self.transition.active() && matches!(&self.current, Scene::Login(login) if login.ready())
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(crate) fn gm_value(&self, character:&str, slot:Option<i32>, field:&str)
        -> Result<Option<i32>,&'static str> {
        let Scene::Login(login) = &self.current else { return Err("not online") };
        login.gm_value(character,slot,field)
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(crate) fn combat(&mut self) -> Option<&mut Option<crate::automation::combat::Run>> {
        let Scene::Login(login) = &mut self.current else { return None };
        login.combat()
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(crate) fn walk(&mut self, group:i32, floor:u32, x:i32, y:i32) -> Result<cg_pipe::Value,&'static str> {
        if self.transition.active() { return Err("scene transition"); }
        let Scene::Login(login) = &mut self.current else { return Err("not online") };
        login.walk(group,floor,x,y)
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(crate) fn stop_walk(&mut self) {
        if let Scene::Login(login) = &mut self.current { login.stop_walk(); }
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(crate) fn gm(&self, character: &str, line: &str) -> Result<cg_pipe::Value, &'static str> {
        if self.transition.active() { return Err("scene transition"); }
        let Scene::Login(login) = &self.current else { return Err("not online") };
        login.gm(character,line)
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(crate) fn snapshot(&self, topic: cg_pipe::Topic) -> Result<cg_pipe::Value, &'static str> {
        if matches!(topic, cg_pipe::Topic::Diagnostics) { return Ok(crate::automation::diagnostics()); }
        if let Scene::Login(login) = &self.current { return login.snapshot(topic); }
        Err("not in online game")
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(crate) fn screen_name(&self) -> &'static str {
        match self.current.screen() {
            Screen::Scene(name) => name,
            Screen::Roles => "Roles",
            Screen::Map(_) => "Map",
            Screen::Offline(_) => "Offline",
            Screen::Battle => "Battle",
        }
    }

    pub(crate) fn font_stats(&self) -> [Option<crate::ui::font::FontAtlasStats>; 2] {
        self.ui.font_stats()
    }

    pub(crate) fn perf_panels(&self) -> [bool; 5] {
        match &self.current {
            Scene::Login(form) => form.perf_panels(),
            _ => [false; 5],
        }
    }

    pub fn animation_stats(&self) -> (usize, usize, usize, usize) {
        self.resources.animations.iter().fold((0, 0, 0, 0), |(hits, loads, live, bytes), archive| {
            let (h, l, n, b) = archive.animation_stats();
            (hits + h, loads + l, live + n, bytes + b)
        })
    }

    pub fn memory_stats(&self) -> [String; 3] {
        const MIB: f64 = 1_048_576.0;
        let (map, mini) = match &self.current {
            Scene::Login(form) => form.map_bytes(),
            Scene::World(viewer) => (viewer.map_bytes(), 0),
            _ => (0, 0),
        };
        let (music, effects) = self.audio.decoded_bytes();
        let textures = assets::Textures::total_bytes();
        let icons = match &self.current {
            Scene::Login(form) => form.icon_bytes(),
            _ => 0,
        };
        let graphics = self.resources.cache_usage().1;
        let index = self.resources.tile_index_bytes();
        [
            format!("Cache (MiB)   Textures ~{:.1} (Icons {:.2})   Graphics {:.1}",
                textures as f64/MIB, icons as f64/MIB, graphics as f64/MIB),
            format!("Audio (MiB)   BGM ~{:.1}   SFX ~{:.1}", music as f64/MIB, effects as f64/MIB),
            format!("Map (MiB)   Tiles ~{:.1}   Index ~{:.1}   Mini ~{:.2}", map as f64/MIB, index as f64/MIB, mini as f64/MIB),
        ]
    }

    pub fn new(resources: Resources, root: &std::path::Path, config: AudioConfig,
               servers: Vec<crate::config::Server>, ui: crate::ui::Ui) -> Self {
        let mut current = Scene::Title { elapsed: -OPENING_SECONDS };
        let mut audio = Audio::new(root, config);
        audio.select_scene(audio.config.title_bgm);
        current.enter();
        Self { current, transition: Transition::default(), resources, effects: assets::Effects::default(),
            audio, servers: servers::Picker::new(servers), ui, quit_after_save: false }
    }

    pub fn opening(&self) -> bool {
        matches!(&self.current, Scene::Title { elapsed } if *elapsed < 0.0)
    }

    pub fn request_quit(&mut self) -> bool {
        self.quit_after_save = match &mut self.current {
            Scene::Login(form) => !form.request_leave(true),
            _ => false,
        };
        !self.quit_after_save
    }

    pub fn saved_for_quit(&self) -> bool {
        self.quit_after_save && matches!(self.current, Scene::Servers)
    }

    pub fn modal(&self) -> bool {
        self.transition.active() || matches!(self.current, Scene::Servers) ||
            matches!(&self.current, Scene::Login(form) if form.modal() || form.in_world())
    }

    pub fn update(&mut self, delta: f32, input: &FrameInput, show_stats: &mut bool) {
        if let Some(report) = self.resources.poll_tile_preload() {
            match report {
                Ok(m) => log::info!(target: "perf",
                    "tile_preload index_files={} index_read_us={} index_build_us={} index_wait_us={} index_bytes={}",
                    m.index_files, m.index_read.as_micros(), m.index_build.as_micros(),
                    m.index_wait.as_micros(), self.resources.tile_index_bytes()),
                Err(error) => log::warn!("Graphic index preload failed: {error}"),
            }
        }
        let previous = self.current.screen();
        let idle = FrameInput::default();
        let input = if self.transition.active() { &idle } else { input };
        let scene_delta = if previous == Screen::Battle && self.transition.active() { 0.0 } else { delta };
        if matches!(&self.current, Scene::Login(form) if !form.saving()) {
            self.quit_after_save = false;
        }
        if let Some(next) = self.current.update(scene_delta, input, &mut self.resources, &mut self.effects, &mut self.audio, &mut self.servers, show_stats) {
            self.current.exit();
            self.effects.pending.clear();
            if matches!(&self.current, Scene::Audio(_)) {
                self.audio.stop();
            }
            let bgm = match &next {
                Scene::Title { .. } | Scene::Servers | Scene::Login(_) => self.audio.config.title_bgm,
                Scene::World(_) => self.audio.config.world_bgm,
                _ => 0,
            };
            self.audio.select_scene(bgm);
            self.current = next;
            self.current.enter();
        }
        if let Scene::Login(form) = &mut self.current {
            if form.take_quit() { self.quit_after_save = !form.request_leave(true); }
        }
        let ready = !matches!(&self.current, Scene::Login(form) if !form.ready());
        self.transition.update(previous, self.current.screen(), delta, ready);
    }

    pub async fn play_audio(&mut self) {
        self.audio.flush().await;
        for id in self.effects.pending.drain(..) {
            if let Some(path) = self.resources.sounds.get(&id) {
                self.audio.effect(id, path);
            }
        }
    }

    pub fn draw(&mut self) {
        self.transition.draw(|| self.current.draw(&self.resources, &self.audio, &self.ui, &self.servers));
    }

    pub fn shutdown(mut self) {
        self.audio.stop();
        self.current.exit();
    }
}

enum Scene {
    Title { elapsed: f32 },
    Servers,
    Login(Box<login::Login>),
    Grid(grid::Grid),
    Browser(browser::Browser),
    Animation(animation::Viewer),
    World(Box<world::Viewer>),
    Audio(audio_browser::Browser),
}

impl Scene {
    fn screen(&self) -> Screen {
        match self {
            Self::Login(form) => form.screen(),
            Self::World(viewer) => Screen::Offline(viewer.index()),
            _ => Screen::Scene(self.name()),
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Title { .. } => "Title",
            Self::Servers => "Servers",
            Self::Login(_) => "Login",
            Self::Grid(_) => "Grid",
            Self::Browser(_) => "Resources",
            Self::Animation(_) => "Animations",
            Self::World(_) => "World",
            Self::Audio(_) => "Audio",
        }
    }

    fn enter(&mut self) {
        log::info!("Enter scene: {}", self.name());
    }

    fn exit(&self) {
        log::info!("Exit scene: {}", self.name());
    }

    fn update(&mut self, delta: f32, input: &FrameInput, resources: &mut Resources,
              effects: &mut assets::Effects, audio: &mut Audio, servers: &mut servers::Picker, show_stats: &mut bool) -> Option<Self> {
        let pressed = &input.keys_pressed;
        match self {
            Self::Title { elapsed } => {
                if *elapsed < 0.0 && (input.left.pressed || pressed.contains(&KeyCode::Space)) {
                    *elapsed = 0.0;
                } else {
                    *elapsed += delta.min(0.05);
                }
                if pressed.contains(&KeyCode::F10) {
                    return Some(Self::Audio(audio_browser::Browser::new()));
                }
                if pressed.contains(&KeyCode::F8) {
                    return Some(Self::Animation(animation::Viewer::new(resources)));
                }
                if pressed.contains(&KeyCode::F9) {
                    return Some(Self::World(Box::new(world::Viewer::new(resources))));
                }
                if pressed.contains(&KeyCode::F7) {
                    return Some(Self::Browser(browser::Browser::new(resources)));
                }
                if pressed.contains(&KeyCode::F4) {
                    return Some(Self::Grid(grid::Grid::new(input)));
                }
                if pressed.contains(&KeyCode::Enter) {
                    return Some(Self::Servers);
                }
            }
            Self::Servers => return servers.update(input),
            Self::Login(form) => {
                if form.update(delta, input, resources, effects, audio, show_stats) {
                    return Some(Self::Servers);
                }
            }
            Self::Grid(grid) => {
                if pressed.contains(&KeyCode::Backspace) || pressed.contains(&KeyCode::F4) {
                    return Some(Self::Title { elapsed: 0.0 });
                }
                grid.update(delta, input);
            }
            Self::Browser(browser) => {
                if pressed.contains(&KeyCode::Backspace) || pressed.contains(&KeyCode::F7) {
                    return Some(Self::Title { elapsed: 0.0 });
                }
                browser.update(input, resources);
            }
            Self::Animation(viewer) => {
                if pressed.contains(&KeyCode::Backspace) || pressed.contains(&KeyCode::F8) {
                    return Some(Self::Title { elapsed: 0.0 });
                }
                viewer.update(delta, input, resources, effects);
            }
            Self::World(viewer) => {
                if pressed.contains(&KeyCode::Backspace) || pressed.contains(&KeyCode::F9) {
                    return Some(Self::Title { elapsed: 0.0 });
                }
                viewer.update(delta, input, resources, effects);
            }
            Self::Audio(browser) => {
                if pressed.contains(&KeyCode::Backspace) || pressed.contains(&KeyCode::F10) {
                    return Some(Self::Title { elapsed: 0.0 });
                }
                browser.update(input, audio);
            }
        }
        None
    }

    fn draw(&self, resources: &Resources, audio: &Audio, ui: &crate::ui::Ui, servers: &servers::Picker) {
        let center = screen_height() * 0.5;
        match self {
            Self::Title { elapsed } => {
                let time = OPENING_SECONDS + *elapsed;
                let reveal = |start: f32, duration: f32| {
                    let t = ((time-start)/duration).clamp(0.0,1.0);
                    t*t*(3.0-2.0*t)
                };
                let light = reveal(0.0,0.9);
                clear_background(Color::new(20.0*light/255.0,26.0*light/255.0,36.0*light/255.0,1.0));
                let title = reveal(0.18,0.94);
                ui.title("CROSSGATE",center+16.0*(1.0-title),52,Color::new(1.0,1.0,1.0,title));
                if *elapsed < 0.0 {
                    let x = screen_width()*0.5;
                    let y = center+13.0;
                    let span = x.min(206.0)*reveal(0.08,1.22);
                    let glow = reveal(0.0,0.28)*(1.0-reveal(0.96,0.72));
                    for side in [-1.0,1.0] {
                        let end = x+side*span;
                        if span > 0.0 {
                            draw_line(x,y,end,y,1.0,Color::new(0.94,0.79,0.52,0.65*glow));
                        }
                        draw_circle(end,y,9.0,Color::new(1.0,0.78,0.42,0.12*glow));
                        draw_poly(end,y,4,4.0,0.0,Color::new(1.0,0.91,0.70,glow));
                    }
                }
                let alpha = 0.8 + 0.2 * (elapsed.max(0.0) * 3.0).cos();
                ui.center("Enter  -  选择服务器",center+46.0,24,Color::new(0.5,0.85,1.0,alpha*reveal(0.92,0.46)));
            }
            Self::Servers => servers.draw(ui),
            Self::Login(form) => form.draw(ui, resources, audio),
            Self::Grid(grid) => grid.draw(),
            Self::Browser(browser) => browser.draw(resources),
            Self::Animation(viewer) => viewer.draw(resources),
            Self::World(viewer) => viewer.draw(resources),
            Self::Audio(browser) => browser.draw(audio),
        }
    }
}

fn centered_text(text: &str, y: f32, size: u16, color: Color) {
    let width = crate::ui::text_width(text, size);
    crate::ui::aligned_text(text, (screen_width() - width) * 0.5, y, size as f32, color);
}
