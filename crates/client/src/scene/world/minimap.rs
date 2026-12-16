use std::{collections::HashMap, fs, io, path::{Path, PathBuf}};
use macroquad::prelude::*;
use cg_core::{coords::Tile, movement::Walker, resources::{Resources, map::{Map, Picture}}};
use crate::{input::FrameInput, render::texture::upload_rgba, ui::{Ui, WindowFrame, clicked}};

const W: usize = 320;
const H: usize = 240;
const ROAD: [u8; 4] = [231, 218, 190, 255];
const GREENERY: [u8; 4] = [126, 170, 98, 255];
const TREES: [u8; 4] = [77, 132, 73, 255];
const WATER: [u8; 4] = [85, 160, 205, 255];
const BUILDING: [u8; 4] = [179, 105, 76, 255];
const DARK: [u8; 4] = [19, 31, 43, 255];

#[derive(Clone, Copy, PartialEq)]
enum Surface { Neutral, Green, Blue }

fn classify_automap(map: &Map, rgb: &[u8]) -> Vec<Surface> {
    let raw: Vec<_> = rgb.chunks_exact(3).map(|p| {
        let (r,g,b) = (i32::from(p[0]),i32::from(p[1]),i32::from(p[2]));
        if g > b+16 && g+8 > r && r+g > 2*b+30 { Surface::Green }
        else if b > r+32 && b > g+12 && g > r+12 { Surface::Blue }
        else { Surface::Neutral }
    }).collect();
    let mut result = raw.clone();
    let w = map.width as usize;
    for y in 1..map.height as usize-1 {
        for x in 1..w-1 {
            let i = y*w+x;
            let mut votes = [0u8;3];
            for row in [i-w,i,i+w] {
                for &surface in &raw[row-1..=row+1] {
                    votes[surface as usize] += 1;
                }
            }
            if votes[Surface::Green as usize] >= 5 { result[i] = Surface::Green; }
            else if votes[Surface::Blue as usize] >= 5 { result[i] = Surface::Blue; }
            else if votes[raw[i] as usize] <= 2 { result[i] = Surface::Neutral; }
        }
    }
    result
}

fn terrain(rgba: &[u8], size: (u32,u32), pic: &Picture, raised: bool) -> Option<[u8;4]> {
    let [left,top,w,h] = pic.crop.unwrap_or([0,0,size.0 as u16,size.1 as u16]).map(usize::from);
    let stride = size.0 as usize;
    if left+w > stride || top+h > size.1 as usize { return None; }
    let (mut green,mut blue,mut count) = (0,0,0);
    for y in (top..top+h).step_by((h/24).max(1)) {
        for x in (left..left+w).step_by((w/24).max(1)) {
            let i = (y*stride+x)*4;
            let (r,g,b) = (rgba[i] as i32,rgba[i+1] as i32,rgba[i+2] as i32);
            if rgba[i+3] < 128 || r.max(g).max(b) < 40 { continue; }
            count += 1;
            if g > b+16 && g+8 > r && r+g > 2*b+30 { green += 1; }
            if b > r+22 && b+12 > g && g > r+6 { blue += 1; }
        }
    }
    if count == 0 { return None; }
    Some(if green*3 >= count && green > blue {
        if raised { TREES } else { GREENERY }
    } else if raised { BUILDING }
    else if blue*3 >= count { WATER }
    else { ROAD })
}

pub(in crate::scene) struct MiniMap {
    open: bool,
    frame: WindowFrame,
    zoom: i32,
    center: Option<Tile>,
    drag: Option<(Vec2, Tile, bool)>,
    path: Option<PathBuf>,
    seen: Vec<u8>,
    last_tile: Option<Tile>,
    dirty: bool,
    next_save: f64,
    redraw: bool,
    texture: Option<Texture2D>,
    pixels: Vec<[u8;4]>,
    samples: Vec<[u16;4]>,
    sample_zoom: i32,
    colors: Vec<[u8;4]>,
    automap: Option<Vec<Surface>>,
    terrain: HashMap<(u16,bool,bool), [u8;4]>,
}

fn merge(path: &Path, seen: &mut [u8]) -> io::Result<()> {
    let len = match fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if len != seen.len() as u64 + 4 { return Ok(()); }
    let bytes = fs::read(path)?;
    if bytes.starts_with(b"EXP1") && bytes.len() == seen.len()+4 {
        for (a,b) in seen.iter_mut().zip(&bytes[4..]) { *a |= *b; }
    }
    Ok(())
}

impl MiniMap {
    pub fn new(map: &Map, path: Option<PathBuf>, automap: Option<Vec<u8>>) -> Self {
        let automap = automap.filter(|rgb| rgb.len() == map.cells.len()*3)
            .map(|rgb| classify_automap(map, &rgb));
        let mut seen = vec![0; map.cells.len().div_ceil(8)];
        if let Some(file) = &path {
            if let Err(e) = merge(file, &mut seen) { log::warn!("Cannot read exploration: {e}"); }
        }
        Self { open: false, frame: WindowFrame::default(),
            zoom: 4, center: None, drag: None,
            path, seen, last_tile: None, dirty: false, next_save: 0.0, redraw: true,
            texture: None, pixels: Vec::new(), samples: Vec::new(), sample_zoom: 0,
            colors: Vec::new(), automap, terrain: HashMap::new() }
    }

    pub fn inherit(&mut self, old: &Self) {
        self.open = old.open;
        self.zoom = old.zoom;
        self.frame.position = old.frame.position;
    }

    fn write(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else { return Err(io::ErrorKind::NotFound.into()) };
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let lock = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true)
            .open(dir.join("explored.lock"))?;
        lock.lock()?;
        merge(path, &mut self.seen)?;
        let temp = path.with_extension("tmp");
        let mut bytes = Vec::with_capacity(self.seen.len()+4);
        bytes.extend_from_slice(b"EXP1");
        bytes.extend_from_slice(&self.seen);
        fs::write(&temp, bytes)?;
        fs::rename(temp, path)
    }

    pub fn save(&mut self) {
        if !self.dirty { return; }
        match self.write() {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("Cannot save exploration: {e}"),
        }
    }

    pub fn palette_changed(&mut self) {
        self.terrain.clear();
        self.redraw = true;
    }

    pub fn changed(&mut self) {
        self.last_tile = None;
        self.redraw = true;
    }

    pub fn update(&mut self, map: &Map, pos: Tile, resources: &mut Resources) {
        if self.last_tile != Some(pos) {
            self.last_tile = Some(pos);
            if self.center.is_none() { self.redraw = true; }
            for y in (pos.y-13).max(0)..(pos.y+14).min(map.height) {
                for x in (pos.x-13).max(0)..(pos.x+14).min(map.width) {
                    let i = (y*map.width+x) as usize;
                    if map.cells[i].flags & 0xc000 != 0xc000 { continue; }
                    let bit = 1 << (i%8);
                    if self.seen[i/8] & bit == 0 {
                        self.seen[i/8] |= bit;
                        self.dirty = true;
                        self.redraw = true;
                    }
                }
            }
        }
        if self.dirty && get_time() >= self.next_save {
            self.save();
            self.next_save = get_time()+2.0;
        }
        if !self.open || !self.redraw { return; }
        let center = self.center.unwrap_or(pos);
        let radius = (W as i32/2 + H as i32*2/3) / self.zoom / 2 + 2;
        let side = (2*radius+1) as usize;
        if self.sample_zoom != self.zoom {
            self.prepare_samples(radius, side);
        }
        let colors = &mut self.colors;
        colors.resize(side*side, DARK);
        colors.fill(DARK);
        let mut missing = HashMap::new();
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let tile = Tile { x: center.x+dx, y: center.y+dy };
                let Some(i) = map.index(tile) else { continue };
                let c = &map.cells[i];
                if self.seen[i/8] & (1 << (i%8)) == 0 || c.flags & 0xc000 != 0xc000 { continue; }
                let k = (dy+radius) as usize*side + (dx+radius) as usize;
                if let Some(surfaces) = &self.automap {
                    colors[k] = match surfaces[i] {
                        _ if c.exit => ROAD,
                        Surface::Green if c.walkable => GREENERY,
                        Surface::Green => TREES,
                        Surface::Blue if !c.walkable => WATER,
                        _ if c.walkable => ROAD,
                        _ => BUILDING,
                    };
                    continue;
                }
                let object = (c.object,true);
                let key = if map.pictures.contains_key(&object) && !c.exit { object } else { (c.ground,false) };
                if let Some(pic) = map.pictures.get(&key) {
                    let raised = key.1 && !pic.ground && (!c.walkable || pic.size.1 > 48);
                    let variant = (key.0,key.1,raised);
                    if let Some(&color) = self.terrain.get(&variant) {
                        colors[k] = color;
                    } else {
                        missing.entry(pic.key).or_insert_with(Vec::new).push((k,variant,pic));
                    }
                } else if c.walkable || c.exit { colors[k] = ROAD; }
            }
        }
        for ((pack,row), tiles) in missing {
            let decoded = resources.graphic(pack,row).ok().and_then(|(image,_,palette)| {
                image.rgba(palette).ok().map(|rgba| (rgba,image.size))
            });
            for (k,variant,pic) in tiles {
                colors[k] = *self.terrain.entry(variant).or_insert_with(|| {
                    decoded.as_ref().and_then(|(rgba,size)| terrain(rgba,*size,pic,variant.2))
                        .unwrap_or(if variant.2 { BUILDING } else { ROAD })
                });
            }
        }
        self.pixels.resize(W*H, DARK);
        for (pixel, &[a,b,c,d]) in self.pixels.iter_mut().zip(&self.samples) {
            let first = colors[a as usize];
            if a == b && a == c && a == d {
                *pixel = first;
                continue;
            }
            let (second,third,last) = (colors[b as usize],colors[c as usize],colors[d as usize]);
            if first == second && first == third && first == last {
                *pixel = first;
            } else {
                for i in 0..3 {
                    pixel[i] = ((first[i] as u16 + second[i] as u16 + third[i] as u16 + last[i] as u16)/4) as u8;
                }
            }
        }
        let pixels = self.pixels.as_flattened();
        if let Some(texture) = &self.texture {
            texture.update_from_bytes(W as u32,H as u32,pixels);
        } else {
            self.texture = Some(upload_rgba((W as u32,H as u32),pixels));
        }
        self.redraw = false;
    }

    fn prepare_samples(&mut self, radius: i32, side: usize) {
        debug_assert!(side*side <= u16::MAX as usize);
        self.samples.clear();
        self.samples.reserve(W*H);
        let zoom = self.zoom as f32;
        let sample = |u: f32, v: f32| {
            let x = ((u-v)*0.5).round() as i32 + radius;
            let y = ((u+v)*0.5).round() as i32 + radius;
            (y as usize*side+x as usize) as u16
        };
        let du = 0.25/zoom;
        let dv = du/0.75;
        for y in 0..H {
            let v = (y as f32+0.5-H as f32/2.0)/(zoom*0.75);
            for x in 0..W {
                let u = (x as f32+0.5-W as f32/2.0)/zoom;
                let a = sample(u-du,v-dv);
                let b = sample(u+du,v-dv);
                let c = sample(u-du,v+dv);
                let d = sample(u+du,v+dv);
                self.samples.push([a,b,c,d]);
            }
        }
        self.sample_zoom = self.zoom;
    }

    fn button() -> Rect { Rect::new((screen_width()-136.0).max(0.0),70.0,128.0,30.0) }

    fn bounds(&self) -> Rect {
        let width = W as f32+16.0;
        let mut p = self.frame.place(Rect::new((screen_width()-width-8.0).max(0.0),70.0,width,H as f32+52.0));
        p.y = p.y.min((screen_height()-p.h-38.0).max(0.0));
        p
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.frame.grab = None;
        self.drag = None;
        self.center = None;
        self.redraw = true;
    }

    fn tile_at(&self, center: Tile, delta: Vec2) -> Tile {
        let u = delta.x / self.zoom as f32;
        let v = delta.y / (self.zoom as f32*0.75);
        Tile { x: center.x+((u-v)*0.5).round() as i32, y: center.y+((u+v)*0.5).round() as i32 }
    }

    pub fn input(&mut self, input: &FrameInput, map: &Map, pos: Tile, goal: &mut Option<Tile>) -> bool {
        if !self.open {
            if !Self::button().contains(input.position.into()) { return false; }
            if input.left.pressed { self.toggle(); }
            return true;
        }
        let p = self.bounds();
        if clicked(input,WindowFrame::close(p,1.0)) { self.toggle(); return true; }
        if self.frame.drag(input,p,1.0) { return true; }
        let mouse = Vec2::from(input.position);
        let area = Rect::new(p.x+8.0,p.y+44.0,W as f32,H as f32);
        if input.left.pressed { self.drag = None; }
        if self.drag.is_none() && !p.contains(mouse) { return false; }
        if input.right.pressed && self.center.take().is_some() { self.redraw = true; }
        if input.wheel.1 != 0.0 {
            self.zoom = (self.zoom+input.wheel.1.signum() as i32).clamp(2,9);
            self.redraw |= self.zoom != self.sample_zoom;
        }
        if input.left.pressed && area.contains(mouse) {
            self.drag = Some((mouse,self.center.unwrap_or(pos),false));
        }
        if let Some((start,center,moved)) = self.drag.take() {
            let moved = moved || start.distance_squared(mouse) >= 16.0;
            if moved {
                let mut next = self.tile_at(center,start-mouse);
                next.x = next.x.clamp(0,map.width-1);
                next.y = next.y.clamp(0,map.height-1);
                if next != self.center.unwrap_or(center) {
                    self.center = Some(next);
                    self.redraw = true;
                }
            } else if input.left.released && area.contains(mouse) {
                let origin = vec2(area.x+area.w*0.5,area.y+area.h*0.5);
                let tile = self.tile_at(center,start.floor()+vec2(0.5,0.5)-origin);
                if let Some(i) = map.index(tile) {
                    if self.seen[i/8] & (1 << (i%8)) != 0 && map.cells[i].flags & 0xc000 == 0xc000 {
                        *goal = Some(tile);
                    }
                }
            }
            if input.left.down { self.drag = Some((start,center,moved)); }
        }
        true
    }

    pub fn draw(&self, ui: &Ui, walker: &Walker) {
        if !self.open {
            ui.button_sized(Self::button(),"地图   M",false,16);
            return;
        }
        let p = self.bounds();
        let pos = walker.tile;
        self.frame.draw(ui,p,1.0,"地图",0.0);
        let coords = format!("{} , {}",pos.x,pos.y);
        ui.label(&coords,p.x+p.w-56.0-ui.width(&coords,16),p.y+28.0,16,Color::from_rgba(211,220,226,255));
        let Some(texture) = &self.texture else { return };
        draw_texture(texture,p.x+8.0,p.y+44.0,WHITE);
        draw_rectangle_lines(p.x+7.0,p.y+43.0,W as f32+2.0,H as f32+2.0,2.0,Color::from_rgba(183,169,137,150));
        let center = self.center.unwrap_or(pos);
        let origin = vec2(p.x+8.0+W as f32*0.5,p.y+44.0+H as f32*0.5);
        let project = |tile: Tile| {
            let (dx,dy) = (tile.x-center.x,tile.y-center.y);
            origin + vec2((dx+dy) as f32,(dy-dx) as f32*0.75)*self.zoom as f32
        };
        let inside = |point: Vec2, margin: f32| {
            (point.x-origin.x).abs() <= W as f32*0.5-margin && (point.y-origin.y).abs() <= H as f32*0.5-margin
        };
        let at = project(pos);
        let end = walker.destination().map(project);
        if end.is_some() {
            let orange = Color::from_rgba(255,125,24,255);
            for (width,color) in [(3.5,Color::from_rgba(116,55,15,210)),(2.0,orange)] {
                let mut from = at;
                for tile in walker.remaining_path() {
                    let to = project(tile);
                    if inside(from,2.0) && inside(to,2.0) {
                        draw_line(from.x,from.y,to.x,to.y,width,color);
                        draw_circle(to.x,to.y,width*0.5,color);
                    }
                    from = to;
                }
            }
        }
        if inside(at,5.0) {
            draw_circle(at.x,at.y,5.0,WHITE);
            draw_circle(at.x,at.y,3.5,Color::from_rgba(222,45,51,255));
        }
        if let Some(end) = end.filter(|&point| inside(point,2.0)) {
            let head = end + vec2(7.0,-15.0);
            draw_line(end.x,end.y,head.x,head.y,3.0,Color::from_rgba(53,39,36,255));
            draw_circle(head.x,head.y,7.0,WHITE);
            draw_circle(head.x,head.y,5.6,Color::from_rgba(211,38,44,255));
            draw_circle(head.x-1.8,head.y-2.0,1.6,Color::from_rgba(255,190,181,255));
        }
    }
}

impl Drop for MiniMap {
    fn drop(&mut self) { self.save(); }
}
