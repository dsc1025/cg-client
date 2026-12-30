#[cfg(all(windows, feature = "automation"))]
use crate::automation::{mouse_position, is_mouse_button_down};
use super::*;

const RIM: Color = Color::from_hex(0x69551d);
const PAPER: Color = Color::from_hex(0xfaf7ed);
pub(super) const INK: Color = Color::from_hex(0x362a04);
pub(super) const MUTED: Color = Color::from_hex(0x70674e);

const LABELS: [&str;8] = ["攻击","防御","技能","物品","宠物","位置","逃走","变身"];
const HINTS: [&str;8] = ["普通物理攻击","普通物理防御","使用技能","使用物品",
    "召唤宠物或封印宠物","变更队形","逃离此场战斗","进行精灵变身"];

fn layer(r: Rect, inset: f32, color: Color) {
    let x = r.x.round()+inset;
    let y = r.y.round()+inset;
    draw_rectangle(x,y,(r.x+r.w).round()-inset-x,(r.y+r.h).round()-inset-y,color);
}

pub(super) fn center(ui: &Ui, r: Rect, text: &str, color: Color) {
    let size = (r.h*0.7).min(12.0*(screen_width()/640.0).min(screen_height()/480.0)).round() as u16;
    ui.label(text,(r.x+(r.w-ui.width(text,size))*0.5).round(),
        (r.y+r.h*0.5+size as f32*0.36).round(),size,color);
}

pub(super) fn frame(ui: &Ui, r: Rect, title: &str, header: f32) {
    layer(Rect::new(r.x+2.0,r.y+3.0,r.w,r.h),0.0,Color::from_rgba(26,16,6,116));
    layer(r,0.0,INK);
    layer(r,1.0,Color::from_hex(0xd4ad6a));
    layer(r,2.0,RIM);
    layer(r,3.0,WHITE);
    layer(r,4.0,Color::from_hex(0xf5eed9));
    let bar = Rect::new(r.x+5.0,r.y+4.0,r.w-10.0,header-4.0);
    layer(bar,0.0,Color::from_hex(0xede4c6));
    draw_rectangle(bar.x.round(),(bar.y+bar.h).round(),bar.w.round(),1.0,Color::from_hex(0xc4b389));
    center(ui,bar,title,INK);
    for x in [r.x+8.0,r.x+r.w-11.0] {
        for y in [r.y+8.0,r.y+r.h-11.0] {
            draw_rectangle(x.round(),y.round(),3.0,3.0,RIM);
            draw_rectangle(x.round(),y.round(),2.0,2.0,Color::from_hex(0xd4ad6a));
        }
    }
}

pub(super) fn inset(r: Rect) {
    layer(r,0.0,Color::from_hex(0xc4b389));
    layer(r,1.0,Color::from_hex(0xede4c6));
    layer(r,2.0,PAPER);
}

pub(super) fn control(ui: &Ui, r: Rect, name: &str, enabled: bool, selected: bool) {
    let hover = enabled && r.contains(mouse_position().into());
    let down = selected || (hover && is_mouse_button_down(MouseButton::Left));
    let (edge,face) = if !enabled { (0x939393,0xcecece) }
        else if hover || selected { (0x87b45c,0xcee0bc) } else { (0xcfa45b,0xebd9bb) };
    layer(r,0.0,Color::from_hex(0x636363));
    layer(r,1.0,if down { RIM } else { WHITE });
    layer(r,2.0,Color::from_hex(edge));
    layer(r,3.0,Color::from_hex(face));
    let mut text = r;
    if down { text.y += 1.0; }
    center(ui,text,name,if enabled { INK } else { Color::from_hex(0x636363) });
}

pub(super) fn message(ui: &Ui, text: &str, y: f32) {
    if text.is_empty() { return; }
    let scale = (screen_width()/640.0).min(screen_height()/480.0);
    let size = (12.0*scale).round() as u16;
    let width = (ui.width(text,size)+26.0*scale).min(screen_width()*0.72);
    let r = Rect::new((screen_width()-width)*0.5,y-17.0*scale,width,24.0*scale);
    inset(r);
    center(ui,r,text,INK);
}

fn result_rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    let scale = (screen_width()/640.0).min(screen_height()/480.0);
    Rect::new((40.0+x)*scale,(40.0+y)*scale,w*scale,h*scale)
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) textures: Textures,
    elapsed: f32,
    disabled: [bool;8],
    background: usize,
}

impl Panel {
    #[cfg(all(windows, feature = "automation"))]
    pub(super) fn automation_button(&self, index: usize) -> Result<Option<Vec2>, &'static str> {
        if self.elapsed < 17.0*0.016 { return Ok(None); }
        let p = self.button(index).center();
        if self.hover(p) != Some(index) { return Err("command disabled"); }
        Ok(Some(p))
    }

    #[cfg(all(windows, feature = "automation"))]
    pub(in crate::scene) fn snapshot(&self) -> cg_pipe::Value {
        if self.background == 3 {
            return cg_pipe::json!([{"name":"技能","center":crate::automation::center(self.pet_button())}]);
        }
        let controls = LABELS.iter().enumerate().map(|(i,name)|{
            let r = self.button(i);
            cg_pipe::json!({"name":name,"enabled":self.hover(r.center()) == Some(i),
                "center":crate::automation::center(r)})
        }).collect::<Vec<_>>();
        cg_pipe::json!(controls)
    }

    fn bounds(&self) -> Rect {
        let scale = (screen_width()/640.0).min(screen_height()/480.0);
        let remaining = 17.0-(self.elapsed/0.016).floor().min(17.0);
        let width = (300.0*scale).round();
        Rect::new(screen_width()-width,(-remaining*(remaining+1.0)*0.5*scale).round(),width,(69.0*scale).round())
    }

    fn button(&self, i: usize) -> Rect {
        let panel = self.bounds();
        let scale = panel.w/300.0;
        let x = 13.0+70.0*(i/2) as f32;
        let y = 20.0+25.0*(i%2) as f32;
        Rect::new(panel.x+(x*scale).round(),panel.y+(y*scale).round(),(64.0*scale).round(),(20.0*scale).round())
    }

    pub(super) fn pet_button(&self) -> Rect {
        let panel = self.bounds();
        let scale = panel.w/300.0;
        Rect::new(panel.x+216.0*scale,panel.y+46.0*scale,64.0*scale,20.0*scale)
    }

    fn hover(&self, point: Vec2) -> Option<usize> {
        if self.elapsed < 17.0*0.016 { return None; }
        (0..8).find(|&i| !self.disabled[i] && self.button(i).contains(point))
    }

    pub(super) fn contains(&self, point: Vec2) -> bool { self.bounds().contains(point) }
}

impl Battle {
    pub(super) fn draw_status(&self, ui: &Ui) {
        let scale = (screen_width()/640.0).min(screen_height()/480.0);
        let rect = |x,y,w,h| Rect::new(x*scale,y*scale,w*scale,h*scale);
        if let Some(turn) = self.display_turn {
            let surprise = if self.display_flags & 2 != 0 { "　被偷袭" }
                else if self.display_flags & 1 != 0 { "　偷袭" } else { "" };
            let r = rect(6.0,5.0,128.0,21.0);
            inset(r);
            center(ui,r,&format!("第 {} 回合{surprise}",turn.saturating_add(1)),INK);
        }
        if let Some(name) = match self.magic & 31 {
            1 => Some("大地的祈祷"), 2 => Some("海洋的祈祷"),
            4 => Some("火焰的祈祷"), 8 => Some("云群的祈祷"),
            16 => Some("魔法封锁"), _ => None,
        } {
            let r = rect(137.0,5.0,102.0,21.0);
            inset(r);
            center(ui,r,name,INK);
        }
        let Some(i) = self.target.filter(|&i| self.highlighted(i)) else { return };
        let Some(unit) = &self.units[i] else { return };
        inset(rect(6.0,28.0,258.0,41.0));
        let state = if unit.dead() { "　倒下" } else if unit.guarding { "　防御" } else { "" };
        center(ui,rect(8.0,29.0,254.0,19.0),&format!("{:.14}  Lv.{}{state}",unit.name,unit.level),INK);
        center(ui,rect(8.0,48.0,254.0,19.0),
            &format!("HP {}/{}    MP {}/{}",unit.hp,unit.max_hp,unit.mp,unit.max_mp),MUTED);
    }

    fn result_pages(&self) -> usize {
        self.drops.len().div_ceil(3).max(self.skill_rewards.len().div_ceil(13)).max(1)
    }

    pub(super) fn result_input(&mut self, input: &FrameInput) -> bool {
        let pages = self.result_pages();
        if pages > 1 {
            if clicked(input,result_rect(168.0,275.0,22.0,19.0)) || input.wheel.1 > 0.0 {
                self.reward_page = self.reward_page.saturating_sub(1);
                return false;
            }
            if clicked(input,result_rect(264.0,275.0,22.0,19.0)) || input.wheel.1 < 0.0 {
                self.reward_page = (self.reward_page+1).min(pages-1);
                return false;
            }
        }
        clicked(input,result_rect(387.0,275.0,88.0,19.0))
            || input.keys_pressed.contains(&KeyCode::Enter)
            || (input.right.pressed && result_rect(0.0,27.0,490.0,274.0).contains(input.position.into()))
    }

    pub(super) fn draw_result(&self, ui: &Ui, skills: &Skills) {
        let r = result_rect;
        let bounds = r(0.0,0.0,490.0,301.0);
        frame(ui,bounds,if self.escaped { "逃跑成功" } else { "战斗结束" },bounds.h*27.0/301.0);
        let heading = |x,y,w,name: &str| {
            let bar = r(x,y,w,18.0);
            layer(bar,0.0,Color::from_hex(0xd9cfad));
            center(ui,bar,name,INK);
        };
        heading(15.0,31.0,264.0,"获得经验");
        heading(15.0,130.0,264.0,"获得物品");
        heading(286.0,31.0,189.0,"技能经验");
        inset(r(15.0,49.0,264.0,79.0));
        inset(r(286.0,49.0,189.0,221.0));
        for (i,line) in self.rewards.iter().take(4).enumerate() {
            center(ui,r(17.0,50.0+19.0*i as f32,260.0,19.0),line,INK);
        }
        if self.rewards.is_empty() { center(ui,r(15.0,77.0,264.0,20.0),"无",MUTED); }
        for i in 0..3 {
            let row = r(15.0,149.0+i as f32*41.0,264.0,39.0);
            inset(row);
            if let Some((name,count)) = self.drops.get(self.reward_page*3+i) {
                center(ui,row,&format!("{name:.16}  ×{count}"),INK);
            } else if i == 0 { center(ui,row,"无",MUTED); }
        }
        let mut rows = self.skill_rewards.iter().skip(self.reward_page*13).take(13).peekable();
        if rows.peek().is_none() { center(ui,r(286.0,64.0,189.0,20.0),"无",MUTED); }
        for (i,&(slot,amount,up)) in rows.enumerate() {
            let name = skills.battle_skills().find(|s| s.0 == slot).map(|s| s.1.to_owned())
                .unwrap_or_else(|| format!("技能 {}",slot+1));
            let mark = if up { " 升级" } else { "" };
            center(ui,r(287.0,51.0+16.0*i as f32,187.0,16.0),
                &format!("{name:.7} +{amount}{mark}"),if up { Color::from_hex(0x975221) } else { INK });
        }
        let pages = self.result_pages();
        if pages > 1 {
            control(ui,r(168.0,275.0,22.0,19.0),"<",self.reward_page > 0,false);
            center(ui,r(190.0,275.0,74.0,19.0),&format!("{} / {pages}",self.reward_page+1),INK);
            control(ui,r(264.0,275.0,22.0,19.0),">",self.reward_page+1 < pages,false);
        }
        control(ui,r(387.0,275.0,88.0,19.0),"返回地图",true,false);
    }

    pub(super) fn prepare_panel(&mut self, action: Action, opened: bool,
                                dt: f32, skills: &Skills, pets: &Pets, bag: &Bag) {
        let panel = &mut self.panel;
        panel.elapsed = if opened { 0.0 } else { panel.elapsed+dt };
        panel.background = if action == Action::Pet { 3 } else if action == Action::Second { 2 } else if self.flags & 0x10 == 0 { 1 } else { 0 };
        panel.disabled[2] = !skills.has_battle_skill(self.masks[0]);
        panel.disabled[3] = !bag.has_battle_item();
        panel.disabled[4] = !pets.has_pet();
        panel.disabled[5] = self.changed_position;
        panel.disabled[7] = self.fever == 0 && !self.transformed;
    }

    pub(super) fn panel_click(&self, input: &FrameInput) -> Option<usize> {
        if !input.left.pressed { return None; }
        self.panel.hover(input.position.into())
    }

    pub(super) fn draw_panel(&self, ui: &Ui) {
        let panel = &self.panel;
        let bounds = panel.bounds();
        let title = match panel.background {
            1 => "人物指令 · 第一次行动", 2 => "人物指令 · 第二次行动",
            3 => "宠物指令", _ => "人物指令",
        };
        frame(ui,bounds,title,17.0*bounds.w/300.0);
        if panel.background == 3 {
            let scale = bounds.w/300.0;
            let size = (12.0*scale) as u16;
            if let Some(unit) = self.units[self.pet_position()].as_ref() {
                ui.label(&unit.name,bounds.x+20.0*scale,bounds.y+34.0*scale,size,INK);
                ui.label(&format!("Lv.{}",unit.level),bounds.x+215.0*scale,bounds.y+34.0*scale,size,RIM);
                for (x,name,value,max,color) in [
                    (20.0,"HP",unit.hp,unit.max_hp,0xb84b39),
                    (116.0,"MP",unit.mp,unit.max_mp,0x427ba6),
                ] {
                    let r = Rect::new(bounds.x+x*scale,bounds.y+39.0*scale,90.0*scale,18.0*scale);
                    center(ui,r,&format!("{name} {value}/{max}"),INK);
                    let bar = Rect::new(r.x,r.y+r.h,r.w,4.0*scale);
                    layer(bar,0.0,RIM);
                    layer(bar,1.0,PAPER);
                    let fraction = value.min(max) as f32/max.max(1) as f32;
                    draw_rectangle(bar.x.round()+1.0,bar.y.round()+1.0,((bar.w-2.0)*fraction).round(),
                        bar.h.round()-2.0,Color::from_hex(color));
                }
            }
            control(ui,panel.pet_button(),"技能",true,self.menu.selected() == Some(2));
            return;
        }
        let hover = panel.hover(mouse_position().into());
        for (i,&name) in LABELS.iter().enumerate() {
            let name = if i == 7 && self.transformed { "解除" } else { name };
            control(ui,panel.button(i),name,!panel.disabled[i],self.menu.selected() == Some(i));
        }
        if let Some(i) = hover {
            let hint = if i == 7 && self.transformed { "解除精灵变身" } else { HINTS[i] };
            ui.label(hint,bounds.x+bounds.w-ui.width(hint,17)-10.0,bounds.y+bounds.h+21.0,17,GOLD);
        }
    }
}
