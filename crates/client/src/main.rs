mod app;
mod audio;
#[cfg(all(windows, feature = "automation"))]
mod automation;
mod config;
mod input;
mod logging;
mod network;
mod render;
mod scene;
mod timing;
mod ui;

use macroquad::prelude::Conf;

fn main() {
    logging::init();
    let config = config::Config::load();
    log::set_max_level(config.log_level.to_level_filter());
    log::info!(
        "Starting CG Client {} ({}x{}, fullscreen={}, target_fps={})",
        env!("CARGO_PKG_VERSION"),
        config.window_width,
        config.window_height,
        config.fullscreen,
        config.target_fps
    );
    let window = Conf {
        window_title: "CROSSGATE".to_owned(),
        window_width: config.window_width,
        window_height: config.window_height,
        fullscreen: config.fullscreen,
        window_resizable: config.window_resizable,
        ..Default::default()
    };
    let mut renderer = macroquad::conf::Conf::from(window);
    renderer.draw_call_vertex_capacity = 512;
    renderer.draw_call_index_capacity = 768;
    macroquad::Window::from_config(renderer, app::run(config));
}
