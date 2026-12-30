#[cfg(all(windows, feature = "automation"))]
use crate::automation::mouse_position;
use super::*;
use crate::scene::{pets::Pets,world::{GearPreview,Online}};

const HUMAN: [(&str,usize,usize);8] = [
    ("头",1,0),("身体",0,2),("右手",0,1),("左手",2,1),
    ("足",2,2),("饰品1",0,0),("饰品2",2,0),("水晶",2,3),
];
const PET: [(&str,usize,usize);5] = [
    ("晶石",1,0),("防具",0,1),("项圈",2,1),("饰品1",0,0),("饰品2",2,0),
];

const PAGE: usize = 5;

#[derive(Default)]
pub struct Gear {
    pub frame: WindowFrame,
    pub open: bool,
    pub view: View,
}

#[derive(Default)]
pub struct View {
    pub(super) owner: usize,
    selected: Option<usize>,
    options: Vec<Option<usize>>,
    offset: usize,
    hover_start: std::cell::Cell<Option<(usize,f64)>>,
    preview: Option<GearPreview>,
    image: u32,
    notice: String,
}

impl Gear {
    pub fn prepare_player(&mut self, world: &mut Online, resources: &mut Resources) {
        let image = world.player_image();
        if self.view.image != image {
            self.view.reset();
            self.view.image = image;
            self.view.preview = world.gear_preview(resources);
        }
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.view.reset();
    }
}

impl View {
    pub fn reset(&mut self) {
        self.selected = None;
        self.options.clear();
        self.offset = 0;
        self.hover_start.set(None);
        self.notice.clear();
    }

    pub fn cancel(&mut self) -> bool {
        let active = self.selected.is_some();
        self.reset();
        active
    }

    pub fn prepare(&mut self, resources: &mut Resources, owner: usize, image: u32) {
        if self.image != image || self.owner != owner {
            self.reset();
            self.image = image;
            self.owner = owner;
            self.preview = GearPreview::pet(resources,image);
        }
    }

    fn slots(&self) -> &'static [(&'static str,usize,usize)] {
        if self.owner == 0 { &HUMAN } else { &PET }
    }

    pub(super) fn cell(&self, p: &PanelLayout, i: usize) -> Rect {
        let (_,x,y) = self.slots()[i];
        p.rect(PADDING+x as f32*88.0,CONTENT_TOP+y as f32*72.0,66.0,66.0)
    }

    pub(super) fn hit(&self, p: &PanelLayout, pos: (f32,f32)) -> Option<usize> {
        (0..self.slots().len()).find(|&i| self.cell(p,i).contains(pos.into()))
    }
}

pub(super) struct Dropdown {
    pub(super) bounds: Rect,
    track: Rect,
    row_height: f32,
}

impl Dropdown {
    pub(super) fn row(&self, index: usize) -> Rect {
        Rect::new(self.bounds.x,self.bounds.y+index as f32*self.row_height,
            self.bounds.w-self.track.w,self.row_height)
    }

    pub(super) fn new(p: &PanelLayout, cell: Rect, count: usize, width: f32) -> Self {
        let s = p.scale;
        let row_height = 26.0*s;
        let h = count.clamp(1,PAGE) as f32*row_height;
        let w = width*s;
        let x = (cell.x+cell.w*0.5-w*0.5).clamp(p.bounds.x+8.0*s,p.bounds.x+p.bounds.w-w-8.0*s);
        let below = cell.y+cell.h+3.0*s;
        let y = if below+h <= p.bounds.y+p.bounds.h-4.0*s { below } else { cell.y-h-3.0*s };
        let bar = if count > PAGE { 10.0*s } else { 0.0 };
        Dropdown { bounds: Rect::new(x,y,w,h), track: Rect::new(x+w-bar,y,bar,h), row_height }
    }
}

impl Bag {
    fn dropdown(&self, g: &View, p: &PanelLayout, slot: usize) -> Dropdown {
        Dropdown::new(p,g.cell(p,slot),g.options.len(),MENU_WIDTH)
    }

    pub(in crate::scene) fn sync_pets(&mut self, pets: &Pets) {
        for (i,slots) in self.pet_slots.iter_mut().enumerate() {
            if pets.equipment_info(i).is_none() {
                self.icons_dirty |= slots.iter().any(Option::is_some);
                *slots = Default::default();
                if self.pet_gear.owner == i+1 { self.pet_gear.reset(); }
            }
        }
    }

    pub(super) fn gear_changed(&mut self, owner: usize, slot: usize) {
        if owner != 0 && self.drag.is_some_and(|(from,_,_,pet)| pet == owner && from == slot) {
            self.reset_selection();
        }
        if slot >= FIRST || owner == 0 { self.gear.view.reset(); }
        if slot >= FIRST || self.pet_gear.owner == owner { self.pet_gear.reset(); }
    }

    fn view(&self, pet: bool) -> &View {
        if pet { &self.pet_gear } else { &self.gear.view }
    }

    pub(super) fn equipped(&self, owner: usize, slot: usize) -> Option<&Item> {
        if owner == 0 { self.slots[slot].as_ref() }
        else { self.pet_slots[owner-1][slot].as_ref() }
    }

    pub(super) fn select_slot(&mut self, pet: bool, hit: Option<usize>) {
        let owner = self.view(pet).owner;
        let occupied = hit.is_some_and(|i| self.equipped(owner,i).is_some());
        let g = if pet { &mut self.pet_gear } else { &mut self.gear.view };
        g.reset();
        let Some(slot) = hit else { return };
        g.selected = Some(slot);
        if occupied { g.options.push(None); }
        for (i,item) in self.slots.iter().enumerate().skip(FIRST) {
            let Some(item) = item else { continue };
            let matches = if owner == 0 {
                item.equipment() == Some(match slot { 3 => 2, 6 => 5, _ => slot })
            } else {
                item.matches_pet_slot(slot)
            };
            if matches { g.options.push(Some(i)); }
        }
    }

    pub(in crate::scene) fn update_gear(&mut self, input: &FrameInput, connection: &Connection) -> bool {
        let p = self.panel_layout(true);
        if !self.open && self.gear.frame.drag(input,p.bounds,p.scale) { return true; }
        if clicked(input,WindowFrame::close(p.bounds,p.scale)) ||
            (input.keys_pressed.contains(&KeyCode::Escape) && !self.gear.view.cancel()) {
            self.gear.hide();
            return true;
        }
        self.update_slots(input,connection,&p,false);
        p.bounds.contains(input.position.into()) || input.keys_pressed.contains(&KeyCode::Escape)
    }

    pub(in crate::scene) fn update_slots(&mut self, input: &FrameInput, connection: &Connection, p: &PanelLayout, pet: bool) {
        let g = self.view(pet);
        let owner = g.owner;
        if pet && owner == 0 { return; }
        let selected = g.selected;
        let hit = g.hit(p,input.position);
        if input.left.pressed && !input.left.released &&
            !selected.is_some_and(|i| self.dropdown(g,p,i).bounds.contains(input.position.into())) {
            if let Some(slot) = hit.filter(|&i| self.equipped(owner,i).is_some()) {
                self.reset_selection();
                self.gear.view.reset();
                self.pet_gear.reset();
                if !pet { self.selected = Some(slot); }
                self.drag = Some((slot,input.position.into(),false,owner));
                return;
            }
        }
        let Some(slot) = selected else {
            if input.left.pressed { self.select_slot(pet,hit); }
            return;
        };
        let menu = self.dropdown(g,p,slot);
        if input.right.pressed { self.select_slot(pet,None); return; }
        if !menu.bounds.contains(input.position.into()) {
            if input.left.pressed { self.select_slot(pet,hit.filter(|&i| i != slot)); }
            return;
        }
        let g = if pet { &mut self.pet_gear } else { &mut self.gear.view };
        let last = g.options.len().saturating_sub(PAGE);
        g.offset = crate::ui::scroll_to(input,menu.track,last).unwrap_or_else(||
            g.offset.saturating_add_signed(crate::ui::page_step(input,0)).min(last));
        let Some(row) = (0..PAGE).find(|&i| clicked(input,menu.row(i))) else { return };
        let Some(&option) = g.options.get(g.offset+row) else { g.reset(); return };
        let (from,to) = if let Some(from) = option {
            (from,slot)
        } else {
            let Some(to) = (FIRST..END).find(|&i| self.slots[i].is_none()) else {
                g.reset();
                g.notice = "背包已满，无法解除装备".into();
                return;
            };
            (slot,to)
        };
        let line = if pet {
            Self::pet_move_line(owner,from,to)
        } else { format!("yi {} {} -1",number(from as i32),number(to as i32)) };
        g.reset();
        if let Err(e) = connection.send(line) { g.notice = e; }
        else { self.track_gear(owner,from,to); }
    }

    pub(in crate::scene) fn gear_tooltip(&self, ui: &Ui, p: &PanelLayout, pet: bool) {
        let g = self.view(pet);
        if let Some(slot) = g.selected {
            let menu = self.dropdown(g,p,slot);
            let mouse = mouse_position().into();
            for (i,&option) in g.options.iter().skip(g.offset).take(PAGE).enumerate() {
                if !menu.row(i).contains(mouse) { continue; }
                if let Some(item) = option.and_then(|index| self.slots[index].as_ref()) {
                    item.tooltip(ui);
                }
                break;
            }
            return;
        }
        let item = g.hit(p,mouse_position()).and_then(|i| self.equipped(g.owner,i));
        if let Some(item) = item { ui.item_tooltip(&item.name,&format!("等级 {}",item.level),&item.detail); }
    }

    pub(in crate::scene) fn draw_gear(&self, ui: &Ui) {
        let p = self.panel_layout(true);
        self.gear.frame.draw(ui,p.bounds,p.scale,"装备",0.0);
        self.draw_slots(ui,&p,false);
    }

    pub(in crate::scene) fn draw_slots(&self, ui: &Ui, p: &PanelLayout, pet: bool) {
        let g = self.view(pet);
        if pet && g.owner == 0 { return; }
        let s = p.scale;
        let font = |n| p.font_size(n);
        let stage = p.rect(90.0,CONTENT_TOP+72.0,102.0,134.0);
        let feet = vec2(stage.x+stage.w*0.5,stage.y+stage.h);
        draw_ellipse(feet.x,feet.y,39.0*s,8.0*s,0.0,Color::new(0.0,0.0,0.0,0.4));
        if let Some(model) = &g.preview {
            if pet { model.draw_in(stage); } else { model.draw_player(feet,s); }
        }
        let hover = if ui.interactive { g.hit(p,mouse_position()) } else { None };
        for (i,&(label,_,_)) in g.slots().iter().enumerate() {
            let r = g.cell(p,i);
            draw_rectangle(r.x,r.y,r.w,r.h,Color::from_rgba(8,15,24,if pet { 215 } else { 255 }));
            draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*s,if g.selected == Some(i) { GOLD } else if g.selected.is_none() && hover == Some(i) { SKYBLUE } else { DARKGRAY });
            if let Some(item) = self.equipped(g.owner,i) { self.draw_item(ui,item,r,p); }
            else { ui.label(label,r.x+(r.w-ui.width(label,font(16)))*0.5,r.y+39.0*s,font(16),LIGHTGRAY); }
        }
        if let Some(slot) = g.selected {
            ui.flush_text();
            let menu = self.dropdown(g,p,slot);
            let r = menu.bounds;
            draw_rectangle(r.x,r.y,r.w,r.h,Color::from_rgba(15,27,39,255));
            let previous = g.hover_start.take();
            for (i,&option) in g.options.iter().skip(g.offset).take(PAGE).enumerate() {
                let row = menu.row(i);
                let hovered = ui.interactive && row.contains(mouse_position().into());
                if hovered {
                    draw_rectangle(row.x,row.y,row.w,row.h,Color::from_rgba(43,84,118,255));
                }
                let label = match option {
                    None => "解除装备",
                    Some(index) => self.slots[index].as_ref().map_or("",|item| item.name.as_str()),
                };
                let size = font(16);
                let x = row.x+8.0*s;
                let y = row.y+row.h*0.5+size as f32/3.0;
                let width = (row.w-16.0*s).min(128.0*s);
                if option.is_none() {
                    ui.label(label,x,y,size,GOLD);
                    continue;
                }
                let elapsed = if hovered {
                    let now = get_time();
                    let index = g.offset+i;
                    let start = previous.filter(|&(n,_)| n == index).map_or(now,|(_,t)| t);
                    g.hover_start.set(Some((index,start)));
                    now-start
                } else { 0.0 };
                ui.item_name(label,Rect::new(x,row.y,width,row.h),size,false,elapsed);
            }
            if g.options.is_empty() { ui.label("无匹配",r.x+8.0*s,r.y+18.0*s,font(16),GRAY); }
            ui.scrollbar(menu.track,g.offset,PAGE,g.options.len());
            draw_rectangle_lines(r.x,r.y,r.w,r.h,2.0*s,SKYBLUE);
            return;
        }
        if !g.notice.is_empty() {
            ui.label(&g.notice,p.bounds.x+PADDING*s,p.bounds.y+(CONTENT_TOP+256.0)*s,font(15),GOLD);
        }
    }
}
