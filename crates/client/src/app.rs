use cg_core::{Client, State};
use cg_core::resources::Resources;
use macroquad::prelude::{get_frame_time, next_frame, prevent_quit};
use std::time::Duration;

use crate::config::Config;
use crate::input::{Action, FrameInput};
use crate::render::Renderer;
use crate::scene::SceneManager;
use crate::timing::FrameLimiter;

pub async fn run(config: Config) {
    prevent_quit();
    let mut client = Client::default();
    let mut input = FrameInput::new();
    let mut renderer = Renderer::new(config.show_stats);
    let mut resources = Resources::open(&config.resource_dir).unwrap_or_else(|error| {
        log::warn!("Cannot index {}: {error}", config.resource_dir.display());
        Resources::default()
    });
    if let Some(path) = &config.warp_file {
        match cg_core::resources::map::read_warps(path) {
            Ok(warps) => resources.warps = warps,
            Err(error) => log::warn!("Cannot read {}: {error}", path.display()),
        }
    }
    log::info!(
        "Indexed {} files and {} graphic packs in {}",
        resources.file_count(), resources.packs().len(), config.resource_dir.display()
    );
    let mut limiter = FrameLimiter::new(config.target_fps);
    client.start();
    let mut scenes = SceneManager::new(resources, &config.resource_dir, config.audio,
        config.servers, crate::ui::Ui::new(config.font_file.as_deref()));
    log::debug!("Game loop started");

    while client.state() == State::Running {
        input.poll();
        match input.action(scenes.modal()) {
            Some(Action::Quit) => {
                if scenes.request_quit() {
                    client.stop();
                    break;
                }
            }
            Some(Action::ToggleStats) => {
                if !scenes.text_focus() {
                    renderer.toggle_stats();
                    log::debug!("Toggled performance overlay");
                }
            }
            None => {}
        }

        let delta = get_frame_time();
        client.update(Duration::from_secs_f32(delta));
        scenes.update(delta, &input);
        if scenes.saved_for_quit() {
            client.stop();
            break;
        }
        scenes.play_audio().await;
        scenes.draw();
        if !scenes.opening() { renderer.draw_overlay(delta, &input); }
        limiter.wait();
        next_frame().await;
    }
    scenes.shutdown();
    log::info!("Client stopped after {:.2}s", client.elapsed().as_secs_f64());
}
