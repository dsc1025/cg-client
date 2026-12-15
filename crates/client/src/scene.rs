mod grid;
mod browser;

use cg_core::resources::Resources;
use macroquad::prelude::*;

use crate::input::FrameInput;

pub struct SceneManager {
    current: Scene,
    resources: Resources,
}

impl SceneManager {
    pub fn new(resources: Resources) -> Self {
        let mut current = Scene::Title { elapsed: 0.0 };
        current.enter();
        Self { current, resources }
    }

    pub fn update(&mut self, delta: f32, input: &FrameInput) {
        if let Some(next) = self.current.update(delta, input, &mut self.resources) {
            self.current.exit();
            self.current = next;
            self.current.enter();
        }
    }

    pub fn draw(&self) {
        self.current.draw(&self.resources);
    }

    pub fn shutdown(self) {
        self.current.exit();
    }
}

enum Scene {
    Title { elapsed: f32 },
    Login,
    Grid(grid::Grid),
    Browser(browser::Browser),
}

impl Scene {
    fn name(&self) -> &'static str {
        match self {
            Self::Title { .. } => "Title",
            Self::Login => "Login",
            Self::Grid(_) => "Grid",
            Self::Browser(_) => "Resources",
        }
    }

    fn enter(&mut self) {
        log::info!("Enter scene: {}", self.name());
    }

    fn exit(&self) {
        log::info!("Exit scene: {}", self.name());
    }

    fn update(&mut self, delta: f32, input: &FrameInput, resources: &mut Resources) -> Option<Self> {
        let pressed = &input.keys_pressed;
        match self {
            Self::Title { elapsed } => {
                *elapsed += delta;
                if pressed.contains(&KeyCode::F7) {
                    return Some(Self::Browser(browser::Browser::new(resources)));
                }
                if pressed.contains(&KeyCode::F4) {
                    return Some(Self::Grid(grid::Grid::new(input)));
                }
                if pressed.contains(&KeyCode::Enter) || pressed.contains(&KeyCode::KpEnter) {
                    return Some(Self::Login);
                }
            }
            Self::Login => {
                if pressed.contains(&KeyCode::Backspace) {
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
        }
        None
    }

    fn draw(&self, resources: &Resources) {
        let center = screen_height() * 0.5;
        match self {
            Self::Title { elapsed } => {
                clear_background(Color::from_rgba(20, 26, 36, 255));
                centered_text("CG Client", center, 52, WHITE);
                let alpha = 0.8 + 0.2 * (elapsed * 3.0).cos();
                centered_text("Enter  -  Login", center + 46.0, 24, Color::new(0.5, 0.85, 1.0, alpha));
                centered_text("F4  -  Grid", center + 78.0, 22, LIGHTGRAY);
                centered_text("F7  -  Resources", center + 110.0, 22, LIGHTGRAY);
            }
            Self::Login => {
                clear_background(Color::from_rgba(16, 38, 42, 255));
                centered_text("Login", center, 52, WHITE);
                centered_text("Backspace  -  Title", center + 46.0, 24, LIGHTGRAY);
            }
            Self::Grid(grid) => grid.draw(),
            Self::Browser(browser) => browser.draw(resources),
        }
    }
}

fn centered_text(text: &str, y: f32, size: u16, color: Color) {
    let width = measure_text(text, None, size, 1.0).width;
    draw_text(text, (screen_width() - width) * 0.5, y, size as f32, color);
}
