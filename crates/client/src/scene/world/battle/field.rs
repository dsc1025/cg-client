use super::*;

pub(super) struct Field {
    side: usize,
    center: Vec2,
    pub(super) scale: f32,
    spread: f32,
    depth: f32,
}

impl Field {
    pub(super) fn new(me: usize) -> Self {
        let (width,height) = (screen_width(),screen_height());
        let scale = (width/640.0).min(height/480.0).max(0.01);
        let top = 42.0+76.0*scale;
        let bottom = height-128.0-12.0*scale;
        Self {
            side: me/10,
            center: vec2(width*0.5,(top+bottom)*0.5),
            scale,
            spread: (width*0.5-320.0*scale).clamp(0.0,56.0*scale),
            depth: ((bottom-top)*0.5).clamp(0.0,138.0*scale),
        }
    }

    pub(super) fn facing(&self, from: usize, to: usize) -> u16 {
        Self::direction(self.point(to)-self.point(from))
    }

    pub(super) fn direction(delta: Vec2) -> u16 {
        let x = delta.x/TILE_WIDTH;
        let y = delta.y/TILE_HEIGHT;
        ((x-y).atan2(-x-y)/std::f32::consts::FRAC_PI_4).round().rem_euclid(8.0) as u16
    }

    pub(super) fn approach(&self, from: usize, to: usize) -> Vec2 {
        let delta = self.point(to)-self.point(from);
        delta.normalize_or_zero()*(delta.length()-44.0*self.scale).max(0.0)
    }

    pub(super) fn cover_point(&self, target: usize, actor: Option<usize>) -> Vec2 {
        let pos = self.point(target);
        pos+(self.point(actor.unwrap_or(target))-pos).normalize_or_zero()*16.0*self.scale
    }

    pub(super) fn point(&self, pos: usize) -> Vec2 {
        let column = [0.0,-1.0,1.0,-2.0,2.0][pos%5];
        let rear = pos%10 < 5;
        let sign = if pos/10 == self.side { 1.0 } else { -1.0 };
        let x = (if rear { 158.0 } else { 86.0 }) + 54.0*column;
        let y = (if rear { 86.0 } else { 44.0 }) - 26.0*column;
        let point = self.center + vec2(x*self.scale+self.spread,y*self.depth/138.0)*sign;
        vec2(point.x.round(),point.y.round())
    }
}

impl Battle {
    pub(super) fn prepare_background(&mut self, resources: &mut Resources) {
        if !self.background_loaded {
            self.background = None;
            for id in [self.background_id,22970,22135] {
                if id == 0 { continue; }
                let Ok(Some(picture)) = resources.picture_by_serial(id) else { continue };
                self.textures.prepare_icon(picture.key,resources);
                if self.textures.get(picture.key).is_some() {
                    self.background = Some(picture.key);
                    break;
                }
            }
            self.background_loaded = true;
        } else if let Some(key) = self.background {
            self.textures.prepare_icon(key,resources);
        }
    }

    fn draw_background(&self, daylight: &Daylight) {
        clear_background(Color::from_rgba(17,30,43,255));
        let Some(image) = self.background.and_then(|key| self.textures.get(key)) else { return };
        let texture = &image.texture;
        let (width,height) = (screen_width(),screen_height());
        if width < 1.0 || height < 1.0 { return; }
        let span = (height*texture.width()/texture.height()).round().max(1.0);
        let left = ((width-span)*0.5).floor();
        daylight.draw(|| {
            let count = ((width-left-span).max(0.0)/span).ceil() as i32;
            for tile in -count..=count {
                draw_texture_ex(texture,left+tile as f32*span,0.0,WHITE,DrawTextureParams {
                    dest_size:Some(vec2(span,height)), flip_x:tile%2 != 0, ..Default::default()
                });
            }
        });
        if left <= 0.0 { return; }
        for i in 0..16 {
            let a = (left*i as f32/16.0).round();
            let b = (left*(i+1) as f32/16.0).round();
            let shade = Color::new(0.0,0.0,0.0,0.32*i as f32/15.0);
            draw_rectangle(left-b,0.0,b-a,height,shade);
            draw_rectangle(left+span+a,0.0,b-a,height,shade);
        }
    }

    pub(super) fn feet(&self, field: &Field, i: usize) -> Vec2 {
        let mut pos = field.point(i);
        if let Some(record) = &self.playing {
            let phase = (self.elapsed/self.motion.duration()).clamp(0.0,1.0);
            let event = &record.event;
            if let Some(target) = record.event.approach_target(i) {
                let offset = field.approach(i,target);
                pos += self.motion.approach_offset(i,self.elapsed,offset);
            } else if let Event::Escape(actor,code) = &record.event && *code != 0 {
                let sign = if i/10 == field.side { 1.0 } else { -1.0 };
                pos += Vec2::splat(self.motion.escape_offset(i,*actor,self.elapsed)*field.scale*sign);
            }
            if let Event::Swap(owner) = event && *owner < 20 && *owner/10 == i/10 && *owner%5 == i%5 {
                let other = field.point(i/10*10+(i+5)%10);
                let curve = (phase*std::f32::consts::PI).sin();
                pos = pos.lerp(other,phase)+vec2(0.0,if i == *owner { -9.0 } else { 9.0 })*curve*field.scale;
            }
            let at = self.motion.reaction_time(i,self.elapsed);
            let since = self.elapsed-at;
            if let Some(hit) = event.results().iter().enumerate().find_map(|(n,hit)|
                (hit.victim() == i && hit.actor.is_some() && self.motion.result_time(n) == at)
                    .then_some(hit)) {
                if hit.cover == Some(i) && hit.target < 20 {
                    let approach = (1.0+since/0.18).clamp(0.0,1.0);
                    let back = ((self.motion.duration()-self.elapsed)/0.18).clamp(0.0,1.0);
                    pos = pos.lerp(field.cover_point(hit.target,hit.actor),approach.min(back));
                }
                let source = if hit.flags & 0x12000 != 0 { hit.cover.unwrap_or(hit.target) } else { hit.actor.unwrap_or(i) };
                if source < 20 && source != i {
                    let axis = (field.point(i)-field.point(source)).normalize_or_zero();
                    if hit.physical && hit.flags & 0x108 != 0 {
                        let p = ((since+0.12)/0.38).clamp(0.0,1.0);
                        pos += vec2(-axis.y,axis.x)*(18.0*field.scale*(p*std::f32::consts::PI).sin());
                    } else if ((hit.physical && event.hit(i)) || self.motion.reacting(i,self.elapsed))
                        && let Some(shift) = self.motion.recoil(i,since) {
                        pos += axis*(shift*field.scale);
                    } else if event.hit(i) && !hit.physical && (0.0..0.26).contains(&since) {
                        let shift = if event.guarded(i) { 3.0 } else if hit.flags & 2 != 0 { 14.0 } else { 8.0 };
                        pos += axis*(shift*field.scale*(since/0.26*std::f32::consts::PI).sin());
                    }
                }
            }
        }
        pos
    }

    pub(super) fn pick(&self, field: &Field, mouse: Vec2, allowed: impl Fn(usize) -> bool) -> Option<usize> {
        let mut hit = None;
        let mut nearest = None;
        let mut depth = f32::NEG_INFINITY;
        let mut distance = 26.0;
        for (i,unit) in self.units.iter().enumerate() {
            let Some(unit) = unit else { continue };
            if !allowed(i) { continue; }
            let feet = self.feet(field,i);
            let local = (mouse-feet)/field.scale;
            let d = (local+vec2(0.0,10.0)).length();
            if d < distance { distance = d; nearest = Some(i); }
            if feet.y < depth { continue; }
            let Some(actor) = &unit.actor else { continue };
            let clip = &actor.animation.clips[actor.clip];
            let frame = actor.player.index;
            let Some(image) = self.textures.actor_image(actor.pack,clip,frame) else { continue };
            let Some(sprite) = self.textures.actor(actor.pack,clip,frame,WorldPoint { x:0.0,y:0.0 }) else { continue };
            if image.hit(&sprite,local) { hit = Some(i); depth = feet.y; }
        }
        hit.or(nearest)
    }

    fn draw_projectiles(&self, field: &Field, daylight: &Daylight) {
        let Some(record) = &self.playing else { return };
        if !record.event.ranged() || self.elapsed < self.motion.release { return; }
        if !self.motion.shots.is_empty() {
            let view = viewport();
            let volley = matches!(&record.event,Event::Skill { id:9500..=9599,.. });
            let balls = self.motion.shots.iter().filter_map(|shot| {
                let pos = shot.position(field,self.elapsed,volley)?;
                let point = WorldPoint { x:pos.x-view.x,y:pos.y-view.y };
                let mut sprite = match &shot.visual {
                    motion::Projectile::Ball(a) | motion::Projectile::Missile(a,..) => self.textures.actor(a.pack,&a.animation.clips[a.clip],a.player.index,point)?,
                    motion::Projectile::Weapon(_,key) | motion::Projectile::Bomb(_,key) => self.textures.get((*key)?)?.sprite(point,Layer::Object),
                };
                sprite.size *= field.scale;
                Some(sprite)
            });
            daylight.draw(|| draw_sprites(&Camera::default(),view,balls));
            return;
        }
        if self.elapsed >= self.motion.impact { return; }
        let t = (self.elapsed-self.motion.release)/(self.motion.impact-self.motion.release);
        let s = field.scale;
        for hit in record.event.results() {
            let Some(actor) = hit.actor.filter(|&i| i < 20) else { continue };
            if hit.target >= 20 { continue; }
            let start = field.point(actor)-vec2(0.0,33.0*s);
            let end = field.point(hit.target)-vec2(0.0,24.0*s);
            let axis = (end-start).normalize_or_zero();
            let normal = vec2(-axis.y,axis.x);
            let mut p = start.lerp(end,t);
            match &record.event {
                Event::Item(6,..) => {
                    p.y -= 90.0*s*t*(1.0-t);
                    draw_rectangle(p.x-5.0*s,p.y-7.0*s,10.0*s,14.0*s,GOLD);
                    draw_rectangle(p.x-4.0*s,p.y-6.0*s,8.0*s,12.0*s,MAROON);
                    draw_circle_lines(p.x,p.y,3.0*s,s,GOLD);
                }
                Event::Skill { id:200200..=200210,.. } => {
                    p.y -= 180.0*s*t*(1.0-t);
                    draw_circle(p.x,p.y,5.0*s,DARKGRAY);
                    draw_circle(p.x,p.y-5.0*s,2.0*s,ORANGE);
                }
                Event::Skill { id,.. } if matches!(id/100,4|2005) => {
                    draw_circle(p.x,p.y,6.0*s,SKYBLUE);
                    draw_circle(p.x,p.y,4.0*s,WHITE);
                }
                Event::Skill { visual,.. } if matches!(visual.weapon,Some(1|2)) => {
                    let spin = Vec2::from_angle(t*std::f32::consts::TAU*3.0);
                    for side in [-1.0,1.0] {
                        let tip = p+(spin*side+vec2(-spin.y,spin.x)*0.6)*7.0*s;
                        draw_line(p.x,p.y,tip.x,tip.y,2.5*s,WHITE);
                    }
                }
                _ => {
                    let tail = p-axis*18.0*s;
                    draw_line(tail.x,tail.y,p.x,p.y,1.5*s,GOLD);
                    draw_triangle(p,p-(axis*6.0+normal*2.5)*s,p-(axis*6.0-normal*2.5)*s,WHITE);
                }
            }
        }
    }

    fn draw_action_cue(&self, field: &Field) {
        let Some(record) = &self.playing else { return };
        let phase = (self.elapsed/self.motion.duration()).clamp(0.0,1.0);
        if !self.motion.bursts.is_empty() && matches!(record.event,Event::Pet(..)|Event::Transform(..)) { return; }
        let ring = |i: usize, color: Color, progress: f32| {
            if i >= 20 { return; }
            let p = field.point(i);
            let s = field.scale;
            let radius = (6.0+21.0*progress)*s;
            draw_ellipse_lines(p.x,p.y,radius,radius*0.38,0.0,2.0*s,color);
            for j in 0..6 {
                let a = (progress+j as f32/6.0)*std::f32::consts::TAU;
                let point = p+vec2(a.cos()*radius,a.sin()*radius*0.38-progress*42.0*s);
                draw_circle(point.x,point.y,1.6*s,color);
            }
        };
        match &record.event {
            Event::Pet(i,pet) if *i < 20 => ring(i/10*10+(i+5)%10,SKYBLUE,if pet.is_some() { phase } else { 1.0-phase }),
            Event::PetLeave(i) => ring(*i,SKYBLUE,1.0-phase),
            Event::Transform(i,..) | Event::Appearance(i,_) | Event::Equipment(i,_) => ring(*i,GOLD,phase),
            Event::Ride(i,j,..) if self.motion.ride.is_none() => { ring(*i,GOLD,phase); ring(*j,SKYBLUE,1.0-phase); }
            Event::Item(6,_,hits,_) if self.elapsed >= self.motion.impact => {
                if let Some(hit) = hits.first() { ring(hit.target,GOLD,1.0-phase); }
            }
            Event::Item(7,i,..) => ring(*i,GOLD,phase),
            Event::Item(0,_,hits,mp) => for hit in hits { ring(hit.target,if *mp { SKYBLUE } else { LIME },phase); },
            Event::Recovery(i) => ring(*i,LIME,phase),
            Event::Skill { id,.. } if matches!(id/100,12|64..=66|68|223)
                && self.motion.bursts.iter().all(|b| !matches!(b.actor.animation.id,110060|110176..=110179|0x1b1ab)) => {
                for hit in record.event.results() { ring(hit.target,LIME,phase); }
            }
            _ => {}
        }
    }

    pub(super) fn draw_field(&self, ui: &Ui, daylight: &Daylight) {
        self.draw_background(daylight);
        let shade = match self.magic & 31 {
            1 => Color::from_rgba(179,128,46,46),
            2 => Color::from_rgba(44,130,220,46),
            4 => Color::from_rgba(235,72,28,46),
            8 => Color::from_rgba(66,208,158,46),
            16 => Color::from_rgba(69,43,110,62),
            _ => BLANK,
        };
        if shade.a > 0.0 { draw_rectangle(0.0,0.0,screen_width(),screen_height(),shade); }
        let field = Field::new(self.display_me);
        let scale = field.scale;
        let view = viewport();
        let mut sprites = Vec::new();
        let mut field_effects = Vec::new();
        let mut impacts = Vec::new();
        let mut airborne = Vec::new();
        let mut labels = Vec::new();
        if let Some(ride) = &self.motion.ride {
            let positions = ride.positions(&field,self.elapsed);
            for (index,actor) in ride.actors.iter().enumerate() {
                let pos = positions[index];
                let ground = if index == 0 { field.point(ride.rider) } else { pos };
                draw_ellipse(ground.x,ground.y,21.0*scale,7.0*scale,0.0,Color::new(0.0,0.0,0.0,0.4));
                let point = WorldPoint { x:pos.x-view.x,y:pos.y-view.y };
                if let Some(mut sprite) = self.textures.actor(actor.pack,&actor.animation.clips[actor.clip],actor.player.index,point) {
                    sprite.size *= scale;
                    if index == 0 { airborne.push(sprite); } else { sprites.push(sprite); }
                }
            }
        }
        let input_actor = self.action().filter(|&a| !self.blocked(a)).map(|a|
            if a == Action::Pet { self.pet_position() } else { self.display_me });
        for (i,unit) in self.units.iter().enumerate() {
            let Some(unit) = unit else { continue };
            if self.motion.ride.as_ref().is_some_and(|r| r.rider == i || r.pet == i) { continue; }
            let scale = if self.playing.is_some() { scale*self.motion.summon_scale(i,self.elapsed) } else { scale };
            let mut pos = self.feet(&field,i);
            let selected = self.highlighted(i);
            let color = if selected { GOLD } else if i/10 == field.side { SKYBLUE } else { PINK };
            let flight = self.playing.as_ref().and_then(|_| self.motion.flight(i,self.elapsed));
            if let Some(point) = flight {
                pos = point;
            } else {
                draw_ellipse(pos.x,pos.y,21.0*scale,7.0*scale,0.0,Color::new(0.0,0.0,0.0,0.4));
                if selected {
                    draw_ellipse_lines(pos.x,pos.y,21.0*scale,7.0*scale,0.0,2.0,GOLD);
                }
                let active = input_actor == Some(i) || self.playing.as_ref().is_some_and(|r| r.event.acts(i));
                if active && !unit.dead() {
                    let x = pos.x-29.0*scale;
                    let y = pos.y-(4.0+(get_time() as f32*6.0).sin()*2.0)*scale;
                    let point = vec2(x,y);
                    draw_triangle(point,point-vec2(7.0,5.0)*scale,point-vec2(7.0,-5.0)*scale,GOLD);
                }
                labels.push((pos,unit,color));
            }
            let feet = WorldPoint { x:pos.x-view.x, y:pos.y-view.y };
            let sprite = unit.actor.as_ref().and_then(|a| self.textures.actor(a.pack,
                &a.animation.clips[a.clip],a.player.index,feet));
            if let Some(mut sprite) = sprite {
                sprite.size *= scale;
                if unit.status & 0x40 != 0 && !unit.dead() { sprite.tint = GRAY; }
                if let Some(record) = &self.playing {
                    let elapsed = self.elapsed/self.motion.duration();
                    let leaving = match &record.event {
                        Event::PetLeave(pos) => i == *pos,
                        _ => false,
                    };
                    if leaving { sprite.tint.a *= 1.0-elapsed; }
                }
                if self.playing.as_ref().is_some_and(|r| r.event.hit(i)) && (0.0..0.16).contains(&(self.elapsed-self.motion.reaction_time(i,self.elapsed))) {
                    sprite.tint = RED;
                }
                if flight.is_none() && unit.dead() && (self.playing.is_none() || !self.motion.reacting(i,self.elapsed))
                    && unit.actor.as_ref().is_some_and(|a| a.animation.clips[a.clip].action != 10) {
                    sprite.tint.a = 0.4;
                }
                if !unit.dead() {
                    for (offset,layer) in &unit.spirit_layers {
                        let point = WorldPoint { x:feet.x,y:feet.y+offset*scale };
                        if let Some(mut effect) = self.textures.actor(layer.pack,&layer.animation.clips[0],layer.player.index,point) {
                            effect.size *= scale;
                            effect.tint.a *= sprite.tint.a;
                            sprites.push(effect);
                        }
                    }
                }
                if flight.is_some() { airborne.push(sprite); } else { sprites.push(sprite); }
            } else { draw_circle(pos.x,pos.y-15.0*scale,10.0*scale,color); }
        }
        if self.playing.is_some() || !self.lingering.is_empty() {
            if self.playing.is_some() && let Some(quake) = &self.motion.quake {
                for stone in &quake.stones {
                    let actor = &quake.actors[stone.variant];
                    let pos = field.point(stone.slot)+stone.offset*scale;
                    let point = WorldPoint { x:pos.x-view.x,y:pos.y-view.y };
                    if let Some(mut sprite) = self.textures.actor(actor.pack,&actor.animation.clips[0],stone.frame,point) {
                        sprite.size *= scale;
                        sprites.push(sprite);
                    }
                }
            }
            for burst in self.motion.bursts.iter().chain(&self.lingering).filter(|b| b.visible) {
                let actor = &burst.actor;
                for &i in &burst.targets {
                    let pos = if burst.field_effect() { field.center }
                        else if let Some(offset) = burst.displacement { field.point(i)+offset*scale }
                        else { self.feet(&field,i)+burst.hit_offset.unwrap_or(Vec2::ZERO)*scale };
                    let point = WorldPoint { x:pos.x-view.x,y:pos.y-view.y };
                    let mut draw = |offset: Vec2,frame| {
                        let p = WorldPoint { x:point.x+offset.x*scale,y:point.y+offset.y*scale };
                        if let Some(mut sprite) = self.textures.actor(actor.pack,&actor.animation.clips[actor.clip],frame,p) {
                            sprite.size *= scale;
                            if burst.field_effect() { field_effects.push(sprite); }
                            else if burst.hit_offset.is_some() { impacts.push(sprite); }
                            else { sprites.push(sprite); }
                        }
                    };
                    if burst.offsets.is_empty() { draw(Vec2::ZERO,actor.player.index); }
                    else { for &(offset,frame) in &burst.offsets { draw(offset,frame); } }
                }
            }
        }
        daylight.draw(|| {
            if !field_effects.is_empty() { draw_sprites(&Camera::default(),view,field_effects); }
            draw_sprites(&Camera::default(),view,sprites);
            if !airborne.is_empty() { draw_sprites(&Camera::default(),view,airborne); }
            if !impacts.is_empty() { draw_sprites(&Camera::default(),view,impacts); }
        });
        self.draw_projectiles(&field,daylight);
        self.draw_action_cue(&field);
        for (pos,unit,color) in labels {
            let width = 42.0*scale;
            let hp = (unit.hp as f32/unit.max_hp.max(1) as f32).min(1.0);
            let y = pos.y+9.0*scale;
            draw_rectangle(pos.x-width*0.5-1.0,y-1.0,width+2.0,5.0,BLACK);
            draw_rectangle(pos.x-width*0.5,y,width*hp,3.0,color);
            let name: String = unit.name.chars().take(6).collect();
            ui.name_label(&name,pos.x,y+20.0,color,false);
            if !unit.dead() && unit.status & 0x3f0 != 0 {
                let index = ((unit.status & 0x3f0)>>4).trailing_zeros() as usize;
                let (label,tint) = [("中毒",VIOLET),("昏睡",SKYBLUE),("石化",LIGHTGRAY),
                    ("酒醉",ORANGE),("混乱",PINK),("遗忘",GOLD)][index];
                let height = unit.actor.as_ref().and_then(|a| self.textures.actor(a.pack,
                    &a.animation.clips[a.clip],a.player.index,WorldPoint { x:0.0,y:0.0 }))
                    .map_or(54.0,|sprite| sprite.anchor.y*sprite.size.y);
                let bob = (get_time() as f32*3.0).sin()*2.0;
                ui.name_label(label,pos.x,(pos.y-(height+7.0+bob)*scale).max(18.0),tint,true);
            }
        }
        for n in &self.numbers {
            let t = n.age/0.84;
            let bounce = if t < 0.65 { let p = t/0.65; 84.0*p*(1.0-p) }
                else { let p = (t-0.65)/0.35; 18.0*p*(1.0-p) };
            let size = ((if n.critical { 21.0 } else { 16.0 })*scale).round().max(12.0) as u16;
            let width = ui.width(&n.text,size);
            let x = (n.pos.x*scale-width*0.5).clamp(0.0,(screen_width()-width).max(0.0));
            let y = ((n.pos.y-53.0-bounce)*scale).max(size as f32+2.0);
            ui.label(&n.text,x+2.0,y+2.0,size,BLACK);
            ui.label(&n.text,x,y,size,n.color);
        }
        if self.entrance < 0.32 && !self.finished {
            let alpha = (1.0-self.entrance/0.32).clamp(0.0,1.0);
            draw_rectangle(0.0,0.0,screen_width(),screen_height(),Color::new(0.0,0.0,0.0,alpha));
        }
    }
}
