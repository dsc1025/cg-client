use super::*;
use crate::scene::{pets::Pets,world::RolePreview};

const HUMAN: [(&str,usize,usize);8] = [
    ("头",1,0),("身体",0,2),("右手",0,1),("左手",2,1),
    ("足",2,2),("饰品1",0,0),("饰品2",2,0),("水晶",2,3),
];
const PET: [(&str,usize,usize);5] = [
    ("晶石",1,0),("防具",0,1),("项圈",2,1),("饰品1",0,0),("饰品2",2,0),
];

#[derive(Default)]
pub struct Gear {
    pub frame: WindowFrame,
    pub open: bool,
    owner: usize,
    selected: Option<usize>,
    drag: Option<usize>,
    preview: Option<RolePreview>,
    image: u32,
    notice: String,
}

fn tab(p: &PanelLayout, i: usize) -> Rect {
    p.rect(if i < 3 { 12.0 } else { 322.0 },CONTENT_TOP+(i%3) as f32*78.0,56.0,68.0)
}

impl Gear {
    pub fn layout(&self) -> PanelLayout {
        let mut p = PanelLayout::centered(if self.owner == 0 { 610.0 } else { 710.0 },414.0);
        p.bounds = self.frame.place(p.bounds);
        p
    }

    pub fn pet_page(&self) -> bool { self.open && self.owner != 0 }

    pub fn show(&mut self, owner: usize) {
        self.reset();
        self.open = true;
        self.owner = owner;
        self.image = 0;
        self.preview = None;
    }

    fn bag_x(&self) -> f32 { if self.owner == 0 { 298.0 } else { 398.0 } }

    fn slots(&self) -> &'static [(&'static str,usize,usize)] {
        if self.owner == 0 { &HUMAN } else { &PET }
    }

    fn cell(&self, p: &PanelLayout, i: usize) -> Option<Rect> {
        if i >= FIRST {
            let n = i-FIRST;
            return Some(p.rect(self.bag_x()+(n%5) as f32*59.0,CONTENT_TOP+(n/5) as f32*59.0,56.0,56.0));
        }
        let &(_,x,y) = self.slots().get(i)?;
        let left = if self.owner == 0 { 20.0 } else { 76.0 };
        Some(p.rect(left+x as f32*86.0,CONTENT_TOP+y as f32*76.0,66.0,66.0))
    }

    fn hit(&self, p: &PanelLayout, pos: (f32,f32)) -> Option<usize> {
        (0..END).find(|&i| self.cell(p,i).is_some_and(|r| r.contains(pos.into())))
    }

    pub fn dragging(&self) -> bool { self.drag.is_some() }

    fn reset(&mut self) {
        self.selected = None;
        self.drag = None;
        self.notice.clear();
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.reset();
    }

    pub(super) fn changed(&mut self, owner: usize, slot: usize) {
        if (owner == self.owner || slot >= FIRST) && self.selected == Some(slot) { self.reset(); }
    }

    pub fn prepare(&mut self, resources: &mut Resources, player: u32, pets: &Pets) {
        if self.pet_page() && self.owner != pets.selected_slot()+1 { self.show(pets.selected_slot()+1); }
        let image = if self.owner == 0 { player }
            else { pets.equipment_info(self.owner-1).map_or(0,|(_,id)| id) };
        if self.image != image {
            self.image = image;
            self.preview = RolePreview::new(resources,image);
        }
        if let Some(model) = &mut self.preview { model.update(resources,get_frame_time()); }
    }
}

impl Bag {
    pub(in crate::scene) fn sync_pets(&mut self, pets: &Pets) {
        for (i,slots) in self.pet_slots.iter_mut().enumerate() {
            if pets.equipment_info(i).is_none() {
                *slots = Default::default();
                if self.gear.owner == i+1 { self.gear.reset(); }
            }
        }
    }

    fn gear_item(&self, i: usize) -> Option<&Item> {
        if i >= FIRST || self.gear.owner == 0 { self.slots[i].as_ref() }
        else { self.pet_slots[self.gear.owner-1].get(i)?.as_ref() }
    }

    fn gear_target(&self, slot: usize) -> Option<usize> {
        if slot < FIRST { return (FIRST..END).find(|&i| self.slots[i].is_none()); }
        if self.gear.owner == 0 { return self.equip_target(slot); }
        let kind = self.gear_item(slot)?.kind;
        match kind {
            56 => Some(0),
            58 | 59 => Some(1),
            60 => Some(2),
            57 | 61 => (3..=4).find(|&i| self.gear_item(i).is_some_and(|v| v.kind == kind))
                .or_else(|| (3..=4).find(|&i| self.gear_item(i).is_none())).or(Some(3)),
            _ => None,
        }
    }

    fn gear_move(&mut self, connection: &Connection, from: usize, to: usize) {
        let owner = self.gear.owner;
        if from >= FIRST && to < FIRST {
            let target = self.gear_target(from);
            let pair = if owner == 0 { 5 } else { 3 };
            if target != Some(to) && !target.is_some_and(|i| {
                (i == pair || i == pair+1) && (to == pair || to == pair+1)
                    || owner == 0 && matches!(i,2|3) && matches!(to,2|3)
            }) {
                self.gear.notice = "该物品不适用于此部位".into();
                return;
            }
        }
        if owner == 0 || (from >= FIRST && to >= FIRST) {
            self.move_item(connection,from,to);
            self.gear.notice = std::mem::take(&mut self.notice);
        } else if from < FIRST && to < FIRST {
            self.gear.notice = "请先卸下宠物装备".into();
        } else {
            let who = |i| if i < FIRST { owner } else { 0 };
            let line = format!("Cpa {} {} {} {}",who(from),number(from as i32),who(to),number(to as i32));
            self.gear.notice = connection.send(line).err().unwrap_or_default();
        }
    }

    pub(in crate::scene) fn update_gear(&mut self, input: &FrameInput, connection: &Connection, pets: &mut Pets) -> bool {
        let p = self.gear.layout();
        if self.gear.frame.drag(input,p.bounds,p.scale) { return true; }
        if clicked(input,WindowFrame::close(p.bounds,p.scale)) || input.keys_pressed.contains(&KeyCode::Escape) {
            self.gear.hide();
            return true;
        }
        for i in 0..6 {
            if self.gear.pet_page() && clicked(input,tab(&p,i)) {
                if i == 0 { self.gear.hide(); }
                else if pets.equipment_info(i-1).is_some() {
                    pets.select_equipment(i-1);
                    self.gear.show(i);
                }
                return true;
            }
        }
        let hit = self.gear.hit(&p,input.position);
        if input.left.released {
            if let (Some(from),Some(to)) = (self.gear.drag.take(),hit) {
                if from != to { self.gear_move(connection,from,to); }
            }
        } else if !input.left.down { self.gear.drag = None; }
        if input.left.pressed || input.right.pressed {
            if let Some(i) = hit {
                self.gear.reset();
                if self.gear_item(i).is_some() {
                    self.gear.selected = Some(i);
                    if input.left.pressed { self.gear.drag = Some(i); }
                    else if let Some(to) = self.gear_target(i) { self.gear_move(connection,i,to); }
                    else {
                        self.gear.notice = if i < FIRST { "背包已满" } else { "当前对象无法装备该物品" }.into();
                    }
                }
            }
        }
        self.gear.dragging() || p.bounds.contains(input.position.into())
    }

    pub(in crate::scene) fn gear_tooltip(&self, ui: &Ui) {
        if let Some(item) = self.gear.hit(&self.gear.layout(),mouse_position()).and_then(|i| self.gear_item(i)) {
            ui.tooltip(&item.name,&format!("等级 {}   数量 {}\n{}",item.level,item.count,item.detail));
        }
    }

    pub(in crate::scene) fn draw_gear(&self, ui: &Ui, pets: &Pets) {
        let g = &self.gear;
        let p = g.layout();
        let s = p.scale;
        let font = |n| p.font_size(n);
        let title = if g.owner == 0 { "人物装备".to_owned() }
            else { format!("宠物装备    {}",pets.equipment_info(g.owner-1).map_or("",|v| v.0)) };
        g.frame.draw(ui,p.bounds,s,&title,0.0);
        for i in 0..if g.pet_page() { 6 } else { 0 } {
            let label = if i == 0 { "返回".into() } else if pets.equipment_info(i-1).is_some() {
                format!("宠{i}")
            } else { format!("空{i}") };
            ui.button_sized(tab(&p,i),&label,g.owner == i,font(16));
        }
        let stage = p.rect(if g.pet_page() { 146.0 } else { 90.0 },CONTENT_TOP+76.0,98.0,142.0);
        draw_ellipse(stage.x+stage.w*0.5,stage.y+stage.h,39.0*s,8.0*s,0.0,Color::new(0.0,0.0,0.0,0.4));
        if let Some(model) = &g.preview { model.draw_in(stage); }
        let hover = if ui.interactive { g.hit(&p,mouse_position()) } else { None };
        let target = g.selected.and_then(|i| self.gear_target(i));
        for i in 0..END {
            let Some(r) = g.cell(&p,i) else { continue };
            let border = if g.selected == Some(i) { GOLD } else if hover == Some(i) || target == Some(i) { SKYBLUE } else { DARKGRAY };
            draw_rectangle(r.x,r.y,r.w,r.h,Color::from_rgba(8,15,24,215));
            draw_rectangle_lines(r.x,r.y,r.w,r.h,3.0*s,border);
            if let Some(item) = self.gear_item(i) {
                self.draw_item(ui,item,r,&p);
            } else if i < FIRST {
                let text = g.slots()[i].0;
                ui.label(text,r.x+(r.w-ui.width(text,font(16)))*0.5,r.y+39.0*s,font(16),LIGHTGRAY);
            }
        }
        let x = p.bounds.x+g.bag_x()*s;
        let y = p.bounds.y+330.0*s;
        ui.label("右键穿脱，拖动指定装备位置",x,y,font(17),LIGHTGRAY);
        if let Some(item) = g.selected.and_then(|i| self.gear_item(i)) {
            ui.label(&item.name.chars().take(15).collect::<String>(),x,y+27.0*s,font(17),GOLD);
            if g.dragging() && hover != g.selected {
                let (mx,my) = mouse_position();
                self.draw_item(ui,item,Rect::new(mx,my,56.0*s,56.0*s),&p);
            }
        }
        ui.label(&g.notice,x,y+54.0*s,font(16),GOLD);
    }
}
