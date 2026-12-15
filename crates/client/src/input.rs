use macroquad::input::*;
use std::collections::HashSet;

#[derive(Default)]
pub struct ButtonState {
    pub pressed: bool,
    pub down: bool,
    pub released: bool,
}

impl ButtonState {
    fn poll(button: MouseButton) -> Self {
        Self {
            pressed: is_mouse_button_pressed(button),
            down: is_mouse_button_down(button),
            released: is_mouse_button_released(button),
        }
    }
}

pub enum Action {
    Quit,
    ToggleStats,
}

#[derive(Default)]
pub struct FrameInput {
    pub text: String,
    pub keys_pressed: HashSet<KeyCode>,
    pub keys_down: HashSet<KeyCode>,
    pub keys_released: HashSet<KeyCode>,
    pub position: (f32, f32),
    pub movement: (f32, f32),
    pub wheel: (f32, f32),
    pub left: ButtonState,
    pub middle: ButtonState,
    pub right: ButtonState,
    close_requested: bool,
}

impl FrameInput {
    pub fn new() -> Self {
        Self {
            position: mouse_position(),
            ..Self::default()
        }
    }

    pub fn poll(&mut self) {
        self.text.clear();
        while let Some(c) = get_char_pressed() {
            if !c.is_control() { self.text.push(c); }
        }
        self.close_requested = is_quit_requested();
        self.keys_pressed = get_keys_pressed();
        self.keys_down = get_keys_down();
        self.keys_released = get_keys_released();
        let (x, y) = mouse_position();
        self.movement = (x - self.position.0, y - self.position.1);
        self.position = (x, y);
        self.wheel = mouse_wheel();
        self.left = ButtonState::poll(MouseButton::Left);
        self.middle = ButtonState::poll(MouseButton::Middle);
        self.right = ButtonState::poll(MouseButton::Right);
    }

    pub fn action(&self, modal: bool) -> Option<Action> {
        if self.close_requested || (!modal && self.keys_pressed.contains(&KeyCode::Escape)) {
            Some(Action::Quit)
        } else if self.keys_pressed.contains(&KeyCode::F3) {
            Some(Action::ToggleStats)
        } else {
            None
        }
    }
}
