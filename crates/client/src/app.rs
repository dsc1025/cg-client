use cg_core::{Client, State};
use cg_core::resources::Resources;
use macroquad::prelude::{get_frame_time, next_frame, prevent_quit};
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::input::{Action, FrameInput};
use crate::render::Renderer;
use crate::scene::SceneManager;
use crate::timing::FrameLimiter;

pub async fn run(mut config: Config) {
    crate::scene::apply_preferences(&mut config);
    prevent_quit();
    let mut client = Client::default();
    let mut input = FrameInput::new();
    let mut renderer = Renderer::new(config.show_stats);
    let mut resources = Resources::open(&config.resource_dir).unwrap_or_else(|error| {
        log::warn!("Cannot index {}: {error}", config.resource_dir.display());
        Resources::default()
    });
    if let Err(error) = resources.preload_tiles() {
        log::warn!("Cannot start graphic index preload: {error}");
    }
    if let Some(path) = &config.warp_file {
        let album = path.with_file_name("enemybase.txt");
        if let Err(error) = resources.load_album(&album) {
            log::warn!("Cannot read album {}: {error}", album.display());
        }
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
    #[cfg(all(windows, feature = "automation"))]
    let mut automation = crate::automation::start();

    while client.state() == State::Running {
        crate::timing::UpdateTrace::begin();
        let start = Instant::now();
        let mut step = crate::timing::UpdateTimer::new("input");
        input.poll();
        #[cfg(all(windows, feature = "automation"))]
        if let Some(bridge) = &mut automation { bridge.poll(&mut input, &mut scenes); }
        match input.action(scenes.modal()) {
            Some(Action::Quit) => {
                if scenes.request_quit() {
                    client.stop();
                    break;
                }
            }
            None => {}
        }

        step.next("client");
        let delta = get_frame_time();
        client.update(Duration::from_secs_f32(delta));
        step.next("scene");
        scenes.update(delta, &input, &mut renderer.show_stats);
        #[cfg(all(windows, feature = "automation"))]
        if let Some(bridge) = &mut automation {
            bridge.publish(scenes.screen_name());
        }
        if scenes.saved_for_quit() {
            client.stop();
            break;
        }
        drop(step);
        let updated = Instant::now();
        renderer.record_update(updated - start);
        scenes.play_audio().await;
        let audio_done = Instant::now();
        scenes.draw();
        let drawn = Instant::now();
        if !scenes.opening() { renderer.draw_overlay(delta, &scenes); }
        #[cfg(all(windows, feature = "automation"))]
        if let Some(bridge) = &mut automation { bridge.drawn(); }
        let overlay_done = Instant::now();
        limiter.wait();
        let submit = Instant::now();
        next_frame().await;
        renderer.record_frame([updated-start, audio_done-updated, drawn-audio_done,
            overlay_done-drawn, submit-overlay_done, submit.elapsed()], &scenes);
    }
    renderer.log_final_graphics(&scenes);
    scenes.shutdown();
    log::info!("Client stopped after {:.2}s", client.elapsed().as_secs_f64());
}
