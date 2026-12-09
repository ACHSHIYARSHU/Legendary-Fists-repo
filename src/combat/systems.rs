//! ECS systems that apply the combat rules to fighters.

use bevy::prelude::*;

use super::{AttackPhase, Guard, apply_damage, hitbox, hurtbox, phase_at, resolve_hit};
use crate::fighters::{Fighter, FighterState};
use crate::moves::MoveLibrary;

/// Remaining freeze frames after an impact. The simulation pauses while this is non-zero.
#[derive(Resource, Default)]
pub struct HitStop(pub u32);

pub fn no_hit_stop(hit_stop: Res<HitStop>) -> bool {
    hit_stop.0 == 0
}

pub fn tick_hit_stop(mut hit_stop: ResMut<HitStop>) {
    hit_stop.0 = hit_stop.0.saturating_sub(1);
}

#[derive(Debug, Clone, Copy)]
pub struct Spark {
    pub position: Vec2,
    pub age: f32,
    pub blocked: bool,
}

/// Short-lived impact effects, drawn by the animation module.
#[derive(Resource, Default)]
pub struct Sparks(pub Vec<Spark>);

/// Message sent whenever an attack connects (hit or block).
#[derive(Message, Debug, Clone)]
pub struct HitLanded {
    pub attacker: crate::fighters::Side,
    pub move_index: usize,
    pub blocked: bool,
}

/// Checks every attacker's active hitbox against the opponent's hurtbox.
/// Both fighters are evaluated against the same snapshot so simultaneous hits trade.
pub fn detect_hits(
    mut fighters: Query<&mut Fighter>,
    library: Res<MoveLibrary>,
    mut hit_stop: ResMut<HitStop>,
    mut sparks: ResMut<Sparks>,
    mut hits: MessageWriter<HitLanded>,
) {
    let mut list: Vec<Mut<Fighter>> = fighters.iter_mut().collect();
    if list.len() != 2 {
        return;
    }
    let snapshot = [list[0].clone(), list[1].clone()];

    for attacker_idx in 0..2 {
        let defender_idx = 1 - attacker_idx;
        let attacker = &snapshot[attacker_idx];
        let defender = &snapshot[defender_idx];
        let FighterState::Attack(attack) = attacker.state else { continue };
        if attack.has_hit {
            continue;
        }
        let def = library.get(attack.move_index);
        if phase_at(def, attack.frame) != AttackPhase::Active {
            continue;
        }
        if matches!(defender.state, FighterState::Knockout) {
            continue;
        }
        let hb = hitbox(def, attacker.pos, attacker.facing);
        let hurt = hurtbox(defender.pos, defender.posture());
        if !hb.overlaps(&hurt) {
            continue;
        }

        let guard = if defender.facing == -attacker.facing { defender.guard() } else { Guard::None };
        let result = resolve_hit(def, guard);

        if let FighterState::Attack(ref mut a) = list[attacker_idx].state {
            a.has_hit = true;
        }
        let target = &mut list[defender_idx];
        target.health = apply_damage(target.health, result.damage);
        target.vel.x = attacker.facing * result.knockback;
        target.state = if target.health <= 0.0 {
            target.vel = Vec2::new(attacker.facing * 380.0, 420.0);
            target.grounded = false;
            FighterState::Knockout
        } else if result.blocked {
            FighterState::BlockStun {
                frames: result.stun_frames,
                crouching: guard == Guard::Crouching,
            }
        } else {
            FighterState::HitStun(result.stun_frames)
        };

        hit_stop.0 = hit_stop.0.max(result.hit_stop);
        sparks.0.push(Spark {
            position: Vec2::new(hb.center().x.clamp(hurt.min.x, hurt.max.x), hb.center().y),
            age: 0.0,
            blocked: result.blocked,
        });
        hits.write(HitLanded { attacker: attacker.side, move_index: attack.move_index, blocked: result.blocked });
    }
}

pub fn age_sparks(time: Res<Time>, mut sparks: ResMut<Sparks>) {
    for spark in &mut sparks.0 {
        spark.age += time.delta_secs();
    }
    sparks.0.retain(|s| s.age < 0.3);
}
