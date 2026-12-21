use std::time::Instant;

use cg_core::resources::Resources;
use macroquad::{miniquad::{BlendFactor, BlendState, BlendValue, Equation}, prelude::*};

type Colors = [[u8; 4]; 256];

pub(in crate::scene) struct Daylight {
    base: u32,
    synced: Instant,
    phase: i32,
    automatic: bool,
    target: i32,
    from: Colors,
    current: Colors,
    to: Colors,
    step: u32,
    steps: u32,
    palette: Texture2D,
    material: Material,
}

fn colors(resources: &Resources, id: i32) -> Option<Colors> {
    let mut colors = *resources.world_palette(id)?.colors();
    // cg.exe 0x540098, BGR multipliers for sprites with their own palette.
    const TINT: [[u8; 3]; 21] = [
        [128,128,128], [90,120,150], [128,86,86], [128,120,120],
        [128,160,128], [160,160,128], [160,128,128], [160,128,160],
        [128,128,160], [96,144,160], [128,160,160], [128,160,144],
        [112,112,112], [96,96,96], [128,192,255], [255,255,255],
        [128,192,255], [128,128,128], [128,128,128], [0,0,0], [255,255,255],
    ];
    let [b,g,r] = if id == 38 { [128,160,160] } else { TINT.get(id as usize).copied().unwrap_or([128; 3]) };
    colors[0] = [r,g,b,255];
    colors[0xa8] = [0,0,0,255];
    Some(colors)
}

impl Daylight {
    pub(in crate::scene) fn new(resources: &Resources) -> Result<Self, String> {
        let current = colors(resources, 0).ok_or("缺少白天调色板 palet_00.cgp")?;
        let palette = crate::render::texture::upload_rgba((256,1), current.as_flattened());
        let material = load_material(ShaderSource::Glsl { vertex: VERTEX, fragment: FRAGMENT }, MaterialParams {
            textures: vec!["Palette".into()],
            pipeline_params: PipelineParams {
                color_blend: Some(BlendState::new(Equation::Add,
                    BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha))),
                ..Default::default()
            },
            ..Default::default()
        }).map_err(|e| format!("昼夜调色板初始化失败: {e}"))?;
        material.set_texture("Palette", palette.clone());
        Ok(Self {
            base: 0, synced: Instant::now(), phase: 0, automatic: true, target: 0,
            from: current, current, to: current, step: 0, steps: 0, palette, material,
        })
    }

    pub(in crate::scene) fn sync(&mut self, time: i32, offset: i32, resources: &Resources) {
        self.base = (time as u32).wrapping_add(offset as u32).wrapping_sub(988_284_391);
        self.synced = Instant::now();
        self.phase = self.phase_now();
        if self.automatic { self.change(self.phase, 0, resources); }
    }

    pub(super) fn clock(&self) -> (u32, u32, i32) {
        let seconds = self.base.wrapping_add(self.synced.elapsed().as_secs() as u32) % 7200;
        let hour = seconds / 300;
        let phase = match hour {
            4..=6 => 3,
            7..=15 => 0,
            16..=18 => 1,
            _ => 2,
        };
        (hour, seconds % 300 / 5, phase)
    }

    fn phase_now(&self) -> i32 {
        self.clock().2
    }

    pub(super) fn map(&mut self, fixed: Option<i32>, resources: &Resources) {
        self.automatic = fixed.is_none();
        self.phase = self.phase_now();
        self.change(fixed.unwrap_or(self.phase), 0, resources);
    }

    pub(super) fn change(&mut self, id: i32, duration: i32, resources: &Resources) {
        if !(0..39).contains(&id) { return; }
        if id == self.target {
            if duration <= 0 && self.step < self.steps { self.step = self.steps - 1; }
            return;
        }
        let Some(to) = colors(resources, id) else { return };
        self.from = self.current;
        self.to = to;
        self.target = id;
        self.step = 0;
        self.steps = duration.max(1) as u32;
    }

    pub(in crate::scene) fn update(&mut self, resources: &Resources) {
        let phase = self.phase_now();
        if phase != self.phase {
            self.phase = phase;
            if self.automatic { self.change(phase, 3600, resources); }
        }
        if self.step == self.steps { return; }
        self.step += 1;
        if self.step == self.steps {
            self.current = self.to;
        } else {
            let t = self.step as f64 / self.steps as f64;
            for i in std::iter::once(0).chain(16..240) {
                for c in 0..3 {
                    let start = f64::from(self.from[i][c]);
                    self.current[i][c] = (start + (f64::from(self.to[i][c]) - start) * t) as u8;
                }
            }
        }
        self.palette.update_from_bytes(256, 1, self.current.as_flattened());
    }

    pub(super) fn draw(&self, draw: impl FnOnce()) {
        gl_use_material(&self.material);
        draw();
        gl_use_default_material();
    }
}

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
uniform mat4 Model;
uniform mat4 Projection;
varying mediump vec2 uv;
varying lowp vec4 color;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    uv = texcoord;
    color = color0 / 255.0;
}"#;

const FRAGMENT: &str = r#"#version 100
#ifdef GL_ES
precision mediump float;
#endif
varying mediump vec2 uv;
varying lowp vec4 color;
uniform sampler2D Texture;
uniform sampler2D Palette;
void main() {
    vec4 pixel = texture2D(Texture, uv);
    if (pixel.a > 0.0 && pixel.a < 0.5) {
        pixel = texture2D(Palette, vec2((pixel.r * 255.0 + 0.5) / 256.0, 0.5));
    } else {
        vec3 tint = texture2D(Palette, vec2(0.5 / 256.0, 0.5)).rgb;
        pixel.rgb = min(pixel.rgb * tint * (255.0 / 128.0), vec3(1.0));
    }
    gl_FragColor = color * pixel;
}"#;
