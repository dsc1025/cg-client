use super::*;
use crate::automation::combat::Run;
use cg_pipe::{Order, json};

impl Battle {
    pub(in crate::scene::world::battle) fn combat_stats(&self) -> cg_pipe::Value {
        let units = self.units.iter().enumerate().filter_map(|(i,u)| {
            let u = u.as_ref()?;
            Some((i,u.hp,u.mp,u.status))
        }).collect::<Vec<_>>();
        json!({"turn":self.turn,"me":self.me,"units":units,"finished":self.finished,"escaped":self.escaped})
    }

    pub(in crate::scene::world::battle) fn automatic_input(&mut self, action:Action,
        skills:&Skills, pets:&Pets) -> Option<FrameInput> {
        let mut run = self.runner.take()?;
        let mut input = FrameInput::default();
        input.position = (-100.0,-100.0);
        if run.pressed {
            run.pressed = false;
            input.left.released = true;
        } else {
            match self.next_click(&mut run,action,skills,pets) {
                Err(reason) => { run.finish(reason); return Some(input); }
                Ok(None) => {}
                Ok(Some(p)) => {
                    if p.x < 0.0 || p.y < 0.0 || p.x >= screen_width() || p.y >= screen_height() {
                        run.finish("control outside window");
                        return Some(input);
                    }
                    let previous = input.position;
                    input.position = (p.x,p.y);
                    input.movement = (p.x-previous.0,p.y-previous.1);
                    input.left.pressed = true;
                    input.left.down = true;
                    run.pressed();
                }
            }
        }
        self.runner = Some(run);
        Some(input)
    }

    fn next_click(&self, run:&mut Run, action:Action, skills:&Skills, pets:&Pets)
        -> Result<Option<Vec2>, &'static str> {
        let turn = self.turn.ok_or("turn unavailable")?;
        if run.turn != Some(turn) {
            run.observe(self.combat_stats());
            if run.in_progress { return Err("turn changed during selection"); }
            if run.plan.rounds > 0 && run.rounds >= run.plan.rounds as usize {
                return Err("round limit");
            }
            run.turn = Some(turn);
            run.rounds += 1;
            run.last_action = None;
        }
        let pet = action == Action::Pet;
        let label = match action { Action::Player=>"player", Action::Second=>"second", Action::Pet=>"pet" };
        if run.last_action != Some(label) {
            if run.in_progress { return Err("actor changed during selection"); }
            if run.plan.rounds == 0 && pet != matches!(run.plan.order,Order::Pet(_)) {
                return Err("unexpected actor");
            }
            if run.plan.rounds > 0 && run.last_action.is_none() && action != Action::Player {
                return Err("start at player input");
            }
            if self.menu.owner == Some(action) && (self.menu.pending.is_some() ||
                (!pet && self.menu.list != List::Main) || (pet && self.menu.list != List::Skills)) {
                return Err("menu already in use");
            }
            run.last_action = Some(label);
            run.in_progress = true;
            run.action_started = std::time::Instant::now();
        }
        if run.clicks >= run.rounds as u32 * 24 { return Err("menu did not advance"); }
        if self.menu.owner != Some(action) { return Ok(None); }
        if let Some((_,cmd,flags)) = &self.menu.pending {
            let allowed = |i|self.target_allowed(i,action,cmd,*flags);
            let explicit = if pet && run.plan.rounds>0 && matches!(run.plan.order,Order::Skill{..}) {
                None
            } else { run.plan.target };
            let target = explicit.or_else(||(0..20).find(|&i|
                i/10 != self.me/10 && self.units[i].as_ref().is_some_and(|u|!u.dead()) && allowed(i)))
                .ok_or("no live enemy; specify a target")?;
            if !allowed(target) { return Err("target not allowed"); }
            let field = Field::new(self.display_me);
            let feet = self.feet(&field,target);
            for lift in [10.0,0.0,20.0,30.0] {
                let p = feet-vec2(0.0,lift*field.scale);
                if self.panel.contains(p) || command(7).contains(p) { continue; }
                let hit = self.pick(&field,p,|_|true).filter(|&i|allowed(i))
                    .or_else(||self.pick(&field,p,allowed));
                if hit == Some(target) {
                    run.target = Some(target);
                    return Ok(Some(p));
                }
            }
            return Err("target obscured");
        }
        if self.menu.list == List::Main {
            if pet { return Err("pet menu unavailable"); }
            let index = if action == Action::Second && run.plan.rounds > 0 { 1 } else {
                match run.plan.order {
                    Order::Attack => 0, Order::Guard => 1, Order::Skill {..} => 2,
                    Order::Escape => 6, Order::Pet(_) => return Err("unexpected actor"),
                }
            };
            return self.panel.automation_button(index);
        }
        if self.menu.list != List::Skills { return Err("unexpected menu"); }
        let list = self.command_list(action,skills,pets);
        let index = if pet {
            let tech = match run.plan.order {
                Order::Pet(id) => id,
                _ => run.plan.pet_tech.unwrap_or(7300),
            };
            pets.battle_skills().iter().position(|s|s.id==tech).ok_or("pet technique missing")?
        } else {
            let Order::Skill { id,levels,variant } = &run.plan.order else { return Err("unexpected skill list") };
            let slot = skills.skill_slot(*id).ok_or("skill missing")?;
            if let Some(selected) = self.menu.skill {
                if selected != slot { return Err("wrong skill selected"); }
                let level = levels[if levels.len()==1 { 0 } else { run.rounds-1 }];
                let mut matches = skills.battle_grades(slot).enumerate().filter(|(_,t)|
                    t.2 == level && variant.as_ref().is_none_or(|v|t.0 == v.as_str()));
                let index = matches.next().ok_or("grade missing")?.0;
                if matches.next().is_some() { return Err("ambiguous grade; specify exact variant"); }
                index
            } else {
                list.iter().position(|c|c.slot==Some(slot)).ok_or("skill not in menu")?
            }
        };
        if !list.get(index).is_some_and(|item|item.enabled) { return Err("skill disabled or insufficient MP"); }
        let w = Window::new(List::Skills);
        let page = index/w.rows();
        let rect = if self.menu.page == page { w.row(index%w.rows()) } else { w.arrow(page>self.menu.page) };
        Ok(Some(rect.center()))
    }
}
