//! ECS systems that apply the combat rules to fighters.

use bevy::prelude::*;

use super::{
    AttackPhase, Defense, GUARD_BREAK_STAMINA, Guard, MAX_KI, Outcome, apply_damage, hitbox,
    hurtbox, phase_at, resolve_hit,
};
use crate::fighters::{DOWN_FRAMES, Fighter, FighterState, PARRY_POSE_FRAMES};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SparkKind {
    Hit,
    Block,
    Parry,
    Heavy,
}

#[derive(Debug, Clone, Copy)]
pub struct Spark {
    pub position: Vec2,
    pub age: f32,
    pub kind: SparkKind,
}

/// Short-lived impact effects, drawn by the animation module.
#[derive(Resource, Default)]
pub struct Sparks(pub Vec<Spark>);

/// Message sent whenever an attack connects (hit, block, parry or guard break).
#[derive(Message, Debug, Clone)]
pub struct HitLanded {
    pub attacker: crate::fighters::Side,
    pub move_index: usize,
    pub outcome: Outcome,
    pub counter: bool,
    pub knockdown: bool,
    /// Hits in the defender's current combo, including this one (0 if not a clean hit).
    pub combo: u32,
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
        let FighterState::Attack(attack) = attacker.state else {
            continue;
        };
        let def = library.get(attack.move_index);
        if phase_at(def, attack.frame) != AttackPhase::Active {
            continue;
        }
        let segment = def.hit_segment(attack.frame);
        if segment < attack.hits_done || defender.is_invulnerable() {
            continue;
        }
        let hb = hitbox(def, attacker.pos, attacker.facing);
        let hurt = hurtbox(defender.pos, defender.posture());
        if !hb.overlaps(&hurt) {
            continue;
        }

        let facing_attacker = defender.facing == -attacker.facing;
        let counter = matches!(defender.state, FighterState::Attack(a)
            if matches!(phase_at(library.get(a.move_index), a.frame), AttackPhase::Startup | AttackPhase::Active));
        let defense = Defense {
            guard: if facing_attacker {
                defender.guard()
            } else {
                Guard::None
            },
            parry_window: facing_attacker && defender.parry_window > 0,
            stamina: defender.stamina,
            airborne: !defender.grounded,
            counter,
            combo_hits: defender.combo_hits,
        };
        let result = resolve_hit(def, defense, segment + 1 >= def.hits);

        {
            let source = &mut list[attacker_idx];
            if let FighterState::Attack(ref mut a) = source.state {
                a.has_hit = true;
                a.hits_done = segment + 1;
            }
            source.ki = (source.ki + result.attacker_ki).min(MAX_KI);
            if result.outcome == Outcome::Parried {
                source.state = FighterState::HitStun(result.stun_frames);
                source.vel.x = 0.0;
            }
        }

        let target = &mut list[defender_idx];
        target.ki = (target.ki + result.defender_ki).min(MAX_KI);
        target.stamina = (target.stamina - result.stamina_loss).max(0.0);
        target.health = apply_damage(target.health, result.damage);
        let mut combo = 0;
        match result.outcome {
            Outcome::Parried => {
                target.state = FighterState::Parrying(PARRY_POSE_FRAMES);
                target.parry_window = 0;
            }
            _ if target.health <= 0.0 => {
                target.vel = Vec2::new(attacker.facing * 380.0, 420.0);
                target.grounded = false;
                target.state = FighterState::Knockout;
            }
            Outcome::Hit if result.knockdown => {
                target.combo_hits += 1;
                combo = target.combo_hits;
                target.vel = Vec2::new(attacker.facing * result.knockback.max(250.0) * 0.8, 560.0);
                target.grounded = false;
                target.pending_landing_lag = 0;
                target.state = FighterState::Knockdown {
                    frames: DOWN_FRAMES,
                };
            }
            Outcome::Hit => {
                target.combo_hits += 1;
                combo = target.combo_hits;
                target.vel.x = attacker.facing * result.knockback;
                target.state = FighterState::HitStun(result.stun_frames);
            }
            Outcome::GuardBreak => {
                target.vel.x = attacker.facing * result.knockback;
                target.stamina = GUARD_BREAK_STAMINA;
                target.state = FighterState::HitStun(result.stun_frames);
            }
            Outcome::Blocked => {
                target.vel.x = attacker.facing * result.knockback;
                target.state = FighterState::BlockStun {
                    frames: result.stun_frames,
                    crouching: defense.guard == Guard::Crouching,
                };
            }
        }

        hit_stop.0 = hit_stop.0.max(result.hit_stop);
        let kind = match result.outcome {
            Outcome::Blocked => SparkKind::Block,
            Outcome::Parried => SparkKind::Parry,
            _ if result.knockdown || result.counter || def.is_special() => SparkKind::Heavy,
            _ => SparkKind::Hit,
        };
        sparks.0.push(Spark {
            position: Vec2::new(
                hb.center().x.clamp(hurt.min.x, hurt.max.x),
                hb.center().y.clamp(hurt.min.y, hurt.max.y),
            ),
            age: 0.0,
            kind,
        });
        hits.write(HitLanded {
            attacker: attacker.side,
            move_index: attack.move_index,
            outcome: result.outcome,
            counter: result.counter,
            knockdown: result.knockdown && target.health > 0.0,
            combo,
        });
    }
}

pub fn age_sparks(time: Res<Time>, mut sparks: ResMut<Sparks>) {
    for spark in &mut sparks.0 {
        spark.age += time.delta_secs();
    }
    sparks.0.retain(|s| s.age < 0.3);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::message::Messages;
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::ai::{AiBrain, Difficulty};
    use crate::combat::{MAX_HEALTH, MAX_STAMINA};
    use crate::fighters::{FighterBundle, Intent, STAGE_HALF_WIDTH, Side, control, physics};
    use crate::input::InputBuffer;

    #[derive(Default, Debug)]
    struct Stats {
        hits: u32,
        blocks: u32,
        parries: u32,
        knockdowns: u32,
        specials: u32,
        knockouts: u32,
    }

    /// Runs two CPU fighters against each other through the real control, physics and
    /// hit-detection systems, checking invariants every tick.
    fn soak(seed: u64, difficulty: Difficulty, seconds: u32) -> Stats {
        let library = MoveLibrary::from_ron(include_str!("../../assets/data/moves.ron")).unwrap();
        let mut world = World::new();
        world.insert_resource(library.clone());
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs_f64(1.0 / 60.0));
        world.insert_resource(time);
        world.init_resource::<HitStop>();
        world.init_resource::<Sparks>();
        world.init_resource::<Messages<HitLanded>>();
        let entities = [
            world.spawn(FighterBundle::new(Side::P1)).id(),
            world.spawn(FighterBundle::new(Side::P2)).id(),
        ];
        let mut brains = [
            AiBrain::with_seed(seed),
            AiBrain::with_seed(seed ^ 0x5DEECE66D),
        ];
        let params = difficulty.params();
        let mut stats = Stats::default();
        let mut stuck = [0u32; 2];

        for _ in 0..seconds * 60 {
            let snapshot: Vec<Fighter> = entities
                .iter()
                .map(|&e| world.get::<Fighter>(e).unwrap().clone())
                .collect();
            for i in 0..2 {
                let mut buffer = world.get_mut::<InputBuffer>(entities[i]).unwrap();
                let intent = brains[i].think(
                    &snapshot[i],
                    &snapshot[1 - i],
                    &library,
                    params,
                    &mut buffer,
                );
                *world.get_mut::<Intent>(entities[i]).unwrap() = intent;
            }
            world.run_system_once(control).unwrap();
            world.run_system_once(physics).unwrap();
            world.run_system_once(detect_hits).unwrap();

            for hit in world.resource_mut::<Messages<HitLanded>>().drain() {
                match hit.outcome {
                    Outcome::Hit => stats.hits += 1,
                    Outcome::Blocked | Outcome::GuardBreak => stats.blocks += 1,
                    Outcome::Parried => stats.parries += 1,
                }
                stats.knockdowns += hit.knockdown as u32;
            }

            let mut knocked_out = false;
            for (i, &e) in entities.iter().enumerate() {
                let f = world.get::<Fighter>(e).unwrap();
                assert!(
                    f.pos.x.abs() <= STAGE_HALF_WIDTH + 0.01,
                    "out of bounds: {}",
                    f.pos.x
                );
                assert!((0.0..=MAX_HEALTH).contains(&f.health));
                assert!((0.0..=MAX_STAMINA).contains(&f.stamina));
                assert!((0.0..=crate::combat::MAX_KI).contains(&f.ki));
                if let FighterState::Attack(a) = f.state
                    && a.frame == 0
                    && library.get(a.move_index).is_special()
                {
                    stats.specials += 1;
                }
                stuck[i] = if f.is_actionable() || f.state == FighterState::Airborne {
                    0
                } else {
                    stuck[i] + 1
                };
                assert!(stuck[i] < 240, "fighter stuck in {:?}", f.state);
                knocked_out |= f.health <= 0.0;
            }
            if knocked_out {
                stats.knockouts += 1;
                for (i, &e) in entities.iter().enumerate() {
                    world.get_mut::<Fighter>(e).unwrap().reset(true);
                    world.get_mut::<InputBuffer>(e).unwrap().clear();
                    brains[i].reset();
                }
            }
        }
        stats
    }

    #[test]
    fn cpu_vs_cpu_exercises_every_combat_system() {
        let mut total = Stats::default();
        for seed in 1..=3 {
            let s = soak(seed, Difficulty::Hard, 120);
            total.hits += s.hits;
            total.blocks += s.blocks;
            total.parries += s.parries;
            total.knockdowns += s.knockdowns;
            total.specials += s.specials;
            total.knockouts += s.knockouts;
        }
        println!("{total:?}");
        assert!(total.hits > 100, "{total:?}");
        assert!(total.blocks > 10, "{total:?}");
        assert!(total.parries > 0, "{total:?}");
        assert!(total.knockdowns > 3, "{total:?}");
        assert!(total.specials > 3, "{total:?}");
        assert!(total.knockouts > 0, "{total:?}");
    }

    #[test]
    fn easy_and_normal_cpu_matches_run_cleanly() {
        for difficulty in [Difficulty::Easy, Difficulty::Normal] {
            let s = soak(42, difficulty, 90);
            assert!(s.hits > 10, "{difficulty:?}: {s:?}");
        }
    }
}
