mod animation;
mod assets;
mod audio_browser;
mod browser;
mod grid;
mod bag;
mod messages;
mod pets;
mod skills;
mod status;
mod login;
mod transition;
mod world;

use transition::{Screen, Transition};

use cg_core::resources::Resources;
use macroquad::prelude::*;

use crate::input::FrameInput;
use crate::audio::Audio;
use crate::config::AudioConfig;

fn menu_slot(index: usize) -> Rect {
    let step = ((screen_width()-8.0)/6.0).min(88.0);
    Rect::new(8.0+index as f32*step,screen_height()-36.0,step-8.0,34.0)
}

fn draw_menu(ui: &crate::ui::Ui) {
    for (i,label) in ["状态","技能","物品","宠物","名片","图鉴"].iter().enumerate() {
        let rect = menu_slot(i);
        if i < 4 {
            ui.button(rect,label,false);
        } else {
            draw_rectangle(rect.x,rect.y,rect.w,rect.h,Color::from_rgba(38,49,65,255));
            ui.label(label,rect.x+(rect.w-ui.width(label,21))*0.5,rect.y+24.0,21,GRAY);
        }
    }
}

pub struct SceneManager {
    current: Scene,
    transition: Transition,
    resources: Resources,
    effects: assets::Effects,
    audio: Audio,
    server: String,
    ui: crate::ui::Ui,
    quit_after_save: bool,
}

impl SceneManager {
    pub fn new(resources: Resources, root: &std::path::Path, config: AudioConfig,
               server: String, ui: crate::ui::Ui) -> Self {
        let mut current = Scene::Title { elapsed: 0.0 };
        let mut audio = Audio::new(root, config);
        audio.select_scene(audio.config.title_bgm);
        current.enter();
        Self { current, transition: Transition::default(), resources, effects: assets::Effects::default(), audio, server, ui, quit_after_save: false }
    }

    pub fn request_quit(&mut self) -> bool {
        self.quit_after_save = match &mut self.current {
            Scene::Login(form) => !form.request_leave(),
            _ => false,
        };
        !self.quit_after_save
    }

    pub fn saved_for_quit(&self) -> bool {
        self.quit_after_save && matches!(self.current, Scene::Title { .. })
    }

    pub fn modal(&self) -> bool {
        self.transition.active() || matches!(&self.current, Scene::Login(form) if form.modal())
    }

    pub fn update(&mut self, delta: f32, input: &FrameInput) {
        let previous = self.current.screen();
        let idle = FrameInput::default();
        let input = if self.transition.active() { &idle } else { input };
        if matches!(&self.current, Scene::Login(form) if form.editing()) {
            self.quit_after_save = false;
        }
        if input.keys_pressed.contains(&KeyCode::M) && !self.modal() && !matches!(&self.current, Scene::Login(form) if form.editing()) {
            self.audio.toggle_mute();
        }
        if let Some(next) = self.current.update(delta, input, &mut self.resources, &mut self.effects, &mut self.audio, &self.server) {
            self.current.exit();
            self.effects.pending.clear();
            if matches!(&self.current, Scene::Audio(_)) {
                self.audio.stop();
            }
            let bgm = match &next {
                Scene::Title { .. } | Scene::Login(_) => self.audio.config.title_bgm,
                Scene::World(_) => self.audio.config.world_bgm,
                _ => 0,
            };
            self.audio.select_scene(bgm);
            self.current = next;
            self.current.enter();
        }
        let ready = !matches!(&self.current, Scene::Login(form) if !form.ready());
        self.transition.update(previous, self.current.screen(), delta, ready);
    }

    pub async fn play_audio(&mut self) {
        self.audio.flush().await;
        for id in self.effects.pending.drain(..) {
            if let Some(path) = self.resources.sounds.get(&id) {
                self.audio.effect(id, path).await;
            }
        }
    }

    pub fn draw(&mut self) {
        self.transition.draw(|| self.current.draw(&self.resources, &self.audio, &self.ui));
        if self.audio.config.muted {
            draw_text("Muted [M]", screen_width() - 112.0, 28.0, 22.0, GOLD);
        }
    }

    pub fn shutdown(mut self) {
        self.audio.stop();
        self.current.exit();
    }
}

enum Scene {
    Title { elapsed: f32 },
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
              effects: &mut assets::Effects, audio: &mut Audio, server: &str) -> Option<Self> {
        let pressed = &input.keys_pressed;
        match self {
            Self::Title { elapsed } => {
                *elapsed += delta;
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
                    return Some(Self::Login(Box::new(login::Login::new(server.into()))));
                }
            }
            Self::Login(form) => {
                if form.update(delta, input, resources, effects, audio) {
                    return Some(Self::Title { elapsed: 0.0 });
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

    fn draw(&self, resources: &Resources, audio: &Audio, ui: &crate::ui::Ui) {
        let center = screen_height() * 0.5;
        match self {
            Self::Title { elapsed } => {
                clear_background(Color::from_rgba(20, 26, 36, 255));
                ui.title("CROSSGATE", center, 52, WHITE);
                let alpha = 0.8 + 0.2 * (elapsed * 3.0).cos();
                ui.center("Enter  -  账号登录", center + 46.0, 24, Color::new(0.5, 0.85, 1.0, alpha));
                centered_text("F4  -  Grid", center + 78.0, 22, LIGHTGRAY);
                centered_text("F7  -  Resources", center + 110.0, 22, LIGHTGRAY);
                centered_text("F8  -  Animations", center + 142.0, 22, LIGHTGRAY);
                centered_text("F9  -  Offline map", center + 174.0, 22, LIGHTGRAY);
                centered_text("F10  -  Audio", center + 206.0, 22, LIGHTGRAY);
            }
            Self::Login(form) => form.draw(ui, resources),
            Self::Grid(grid) => grid.draw(),
            Self::Browser(browser) => browser.draw(resources),
            Self::Animation(viewer) => viewer.draw(resources),
            Self::World(viewer) => viewer.draw(resources),
            Self::Audio(browser) => browser.draw(audio),
        }
    }
}

fn centered_text(text: &str, y: f32, size: u16, color: Color) {
    let width = measure_text(text, None, size, 1.0).width;
    draw_text(text, (screen_width() - width) * 0.5, y, size as f32, color);
}
