//! Rendering-independent combat rules: attack phases, hit/hurt boxes and hit resolution.

pub mod systems;

use bevy::math::Vec2;

use crate::moves::{HitLevel, MoveDef};

/// Fraction of damage that still gets through a successful block.
pub const CHIP_DAMAGE_RATIO: f32 = 0.1;
/// Fraction of knockback applied on block.
pub const BLOCK_KNOCKBACK_RATIO: f32 = 0.6;
pub const MAX_HEALTH: f32 = 100.0;
/// Freeze frames on a clean hit / on block, for impact feel.
pub const HIT_STOP_FRAMES: u32 = 5;
pub const BLOCK_STOP_FRAMES: u32 = 3;
pub const PARRY_STOP_FRAMES: u32 = 9;
pub const MAX_STAMINA: f32 = 100.0;
pub const MAX_KI: f32 = 100.0;
/// Stamina a blocker loses per point of the blocked move's damage.
pub const BLOCK_STAMINA_RATIO: f32 = 1.6;
/// Attacker stagger after being parried; long enough for any normal to punish.
pub const PARRY_STUN_FRAMES: u32 = 30;
pub const PARRY_KI: f32 = 12.0;
pub const GUARD_BREAK_STUN_FRAMES: u32 = 45;
/// Stamina restored to a fighter whose guard was broken, so they are not stuck exhausted.
pub const GUARD_BREAK_STAMINA: f32 = 30.0;
/// Each extra hit in a combo deals this much less damage, down to `MIN_COMBO_SCALE`.
pub const COMBO_SCALE_STEP: f32 = 0.1;
pub const MIN_COMBO_SCALE: f32 = 0.5;
pub const COUNTER_DAMAGE_BONUS: f32 = 1.25;
pub const COUNTER_EXTRA_STUN: u32 = 6;
/// Share of `ki_gain` the defender earns when hit, as comeback meter.
pub const DEFENDER_KI_RATIO: f32 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackPhase {
    Startup,
    Active,
    Recovery,
    Finished,
}

/// Phase of an attack on a given frame, counting from 0 on the first frame of the move.
pub fn phase_at(def: &MoveDef, frame: u32) -> AttackPhase {
    if frame < def.startup {
        AttackPhase::Startup
    } else if frame < def.startup + def.active {
        AttackPhase::Active
    } else if frame < def.total_frames() {
        AttackPhase::Recovery
    } else {
        AttackPhase::Finished
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec2,
    pub max: Vec2,
}

impl Aabb {
    pub fn from_center_size(center: Vec2, size: Vec2) -> Self {
        let half = size / 2.0;
        Self {
            min: center - half,
            max: center + half,
        }
    }

    pub fn overlaps(&self, other: &Aabb) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
    }

    pub fn center(&self) -> Vec2 {
        (self.min + self.max) / 2.0
    }

    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }
}

/// World-space hitbox of a move. `feet` is the fighter's position, `facing` is +1 (right) or -1 (left).
pub fn hitbox(def: &MoveDef, feet: Vec2, facing: f32) -> Aabb {
    let center_x = feet.x + facing * (def.reach - def.hitbox_width / 2.0);
    Aabb::from_center_size(
        Vec2::new(center_x, feet.y + def.hitbox_y),
        Vec2::new(def.hitbox_width, def.hitbox_height),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Posture {
    Standing,
    Crouching,
    Airborne,
}

pub const BODY_HALF_WIDTH: f32 = 30.0;

/// World-space hurtbox. Crouching ducks under high attacks; jumping tucks the legs above low attacks.
pub fn hurtbox(feet: Vec2, posture: Posture) -> Aabb {
    let (bottom, top) = match posture {
        Posture::Standing => (0.0, 175.0),
        Posture::Crouching => (0.0, 115.0),
        Posture::Airborne => (45.0, 170.0),
    };
    Aabb {
        min: Vec2::new(feet.x - BODY_HALF_WIDTH, feet.y + bottom),
        max: Vec2::new(feet.x + BODY_HALF_WIDTH, feet.y + top),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    None,
    Standing,
    Crouching,
}

/// Standing guard covers high and mid attacks; crouching guard covers mid and low.
pub fn can_block(guard: Guard, level: HitLevel) -> bool {
    match guard {
        Guard::None => false,
        Guard::Standing => matches!(level, HitLevel::High | HitLevel::Mid),
        Guard::Crouching => matches!(level, HitLevel::Mid | HitLevel::Low),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Hit,
    Blocked,
    /// Blocked with a fresh guard press: no damage, and the attacker is staggered.
    Parried,
    /// The block emptied the defender's stamina and left them open.
    GuardBreak,
}

/// Defender situation at the moment an attack connects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Defense {
    pub guard: Guard,
    pub parry_window: bool,
    pub stamina: f32,
    pub airborne: bool,
    /// The defender was hit during their own attack's startup or active frames.
    pub counter: bool,
    /// Unblocked hits already taken in the current combo.
    pub combo_hits: u32,
}

impl Default for Defense {
    fn default() -> Self {
        Self {
            guard: Guard::None,
            parry_window: false,
            stamina: MAX_STAMINA,
            airborne: false,
            counter: false,
            combo_hits: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitResult {
    pub outcome: Outcome,
    pub damage: f32,
    /// Stun for the defender, or for the attacker when parried.
    pub stun_frames: u32,
    pub knockback: f32,
    pub hit_stop: u32,
    pub knockdown: bool,
    pub counter: bool,
    pub stamina_loss: f32,
    pub attacker_ki: f32,
    pub defender_ki: f32,
}

pub fn combo_scale(combo_hits: u32) -> f32 {
    (1.0 - COMBO_SCALE_STEP * combo_hits as f32).max(MIN_COMBO_SCALE)
}

/// Resolves one hit of `def`. `final_hit` is false for the early hits of a multi-hit move.
pub fn resolve_hit(def: &MoveDef, defense: Defense, final_hit: bool) -> HitResult {
    let base = HitResult {
        outcome: Outcome::Hit,
        damage: 0.0,
        stun_frames: 0,
        knockback: 0.0,
        hit_stop: HIT_STOP_FRAMES,
        knockdown: false,
        counter: false,
        stamina_loss: 0.0,
        attacker_ki: 0.0,
        defender_ki: 0.0,
    };
    if can_block(defense.guard, def.hit_level) {
        if defense.parry_window {
            return HitResult {
                outcome: Outcome::Parried,
                stun_frames: PARRY_STUN_FRAMES,
                hit_stop: PARRY_STOP_FRAMES,
                defender_ki: PARRY_KI,
                ..base
            };
        }
        let stamina_loss = def.damage * BLOCK_STAMINA_RATIO;
        let chip = def.damage * CHIP_DAMAGE_RATIO;
        if defense.stamina - stamina_loss <= 0.0 {
            return HitResult {
                outcome: Outcome::GuardBreak,
                damage: chip,
                stun_frames: GUARD_BREAK_STUN_FRAMES,
                knockback: def.knockback * BLOCK_KNOCKBACK_RATIO,
                stamina_loss: defense.stamina,
                attacker_ki: def.ki_gain,
                ..base
            };
        }
        return HitResult {
            outcome: Outcome::Blocked,
            damage: chip,
            stun_frames: def.block_stun,
            knockback: def.knockback * BLOCK_KNOCKBACK_RATIO,
            hit_stop: BLOCK_STOP_FRAMES,
            stamina_loss,
            attacker_ki: def.ki_gain * 0.5,
            ..base
        };
    }
    let counter_bonus = if defense.counter {
        COUNTER_DAMAGE_BONUS
    } else {
        1.0
    };
    HitResult {
        damage: def.damage * combo_scale(defense.combo_hits) * counter_bonus,
        stun_frames: def.hit_stun
            + if defense.counter {
                COUNTER_EXTRA_STUN
            } else {
                0
            },
        knockback: def.knockback,
        knockdown: defense.airborne || (def.knockdown && final_hit),
        counter: defense.counter,
        attacker_ki: def.ki_gain,
        defender_ki: def.ki_gain * DEFENDER_KI_RATIO,
        ..base
    }
}

pub fn apply_damage(health: f32, damage: f32) -> f32 {
    (health - damage).clamp(0.0, MAX_HEALTH)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moves::{AttackButton, Limb, MoveContext};

    fn test_move(level: HitLevel) -> MoveDef {
        MoveDef {
            id: "test".into(),
            name: "Test".into(),
            korean: None,
            hangul: None,
            button: AttackButton::LightKick,
            context: MoveContext::Standing,
            limb: Limb::LeadFoot,
            hit_level: level,
            damage: 10.0,
            reach: 140.0,
            hitbox_width: 60.0,
            hitbox_height: 40.0,
            hitbox_y: match level {
                HitLevel::High => 150.0,
                HitLevel::Mid => 100.0,
                HitLevel::Low => 20.0,
            },
            startup: 5,
            active: 3,
            recovery: 10,
            hit_stun: 20,
            block_stun: 12,
            knockback: 200.0,
            cancel_into: vec![],
            direction: Default::default(),
            pose: None,
            stamina_cost: 5.0,
            ki_gain: 10.0,
            ki_cost: 0.0,
            knockdown: false,
            hits: 1,
            spin: false,
            travel: 0.0,
            launch: None,
            landing_lag: 0,
        }
    }

    fn guarded(guard: Guard) -> Defense {
        Defense {
            guard,
            ..Defense::default()
        }
    }

    #[test]
    fn fresh_guard_press_parries_without_damage() {
        let m = test_move(HitLevel::Mid);
        let res = resolve_hit(
            &m,
            Defense {
                parry_window: true,
                ..guarded(Guard::Standing)
            },
            true,
        );
        assert_eq!(res.outcome, Outcome::Parried);
        assert_eq!(res.damage, 0.0);
        assert!(res.stun_frames >= PARRY_STUN_FRAMES && res.defender_ki > 0.0);
        // A parry still needs the right guard height.
        let low = test_move(HitLevel::Low);
        let res = resolve_hit(
            &low,
            Defense {
                parry_window: true,
                ..guarded(Guard::Standing)
            },
            true,
        );
        assert_eq!(res.outcome, Outcome::Hit);
    }

    #[test]
    fn blocking_drains_stamina_until_guard_breaks() {
        let m = test_move(HitLevel::Mid);
        let fresh = resolve_hit(&m, guarded(Guard::Standing), true);
        assert_eq!(fresh.outcome, Outcome::Blocked);
        assert!((fresh.stamina_loss - 16.0).abs() < 0.01);
        let tired = resolve_hit(
            &m,
            Defense {
                stamina: 10.0,
                ..guarded(Guard::Standing)
            },
            true,
        );
        assert_eq!(tired.outcome, Outcome::GuardBreak);
        assert_eq!(tired.stun_frames, GUARD_BREAK_STUN_FRAMES);
    }

    #[test]
    fn combo_damage_scales_down_to_a_floor() {
        let m = test_move(HitLevel::Mid);
        let first = resolve_hit(&m, Defense::default(), true).damage;
        let third = resolve_hit(
            &m,
            Defense {
                combo_hits: 2,
                ..Defense::default()
            },
            true,
        )
        .damage;
        let tenth = resolve_hit(
            &m,
            Defense {
                combo_hits: 20,
                ..Defense::default()
            },
            true,
        )
        .damage;
        assert_eq!(first, 10.0);
        assert!((third - 8.0).abs() < 0.01);
        assert!((tenth - 10.0 * MIN_COMBO_SCALE).abs() < 0.01);
    }

    #[test]
    fn counter_hits_deal_bonus_damage_and_stun() {
        let m = test_move(HitLevel::Mid);
        let normal = resolve_hit(&m, Defense::default(), true);
        let counter = resolve_hit(
            &m,
            Defense {
                counter: true,
                ..Defense::default()
            },
            true,
        );
        assert!(
            counter.counter
                && counter.damage > normal.damage
                && counter.stun_frames > normal.stun_frames
        );
    }

    #[test]
    fn knockdown_rules() {
        let mut m = test_move(HitLevel::Mid);
        assert!(!resolve_hit(&m, Defense::default(), true).knockdown);
        // Any clean hit on an airborne fighter knocks them down.
        assert!(
            resolve_hit(
                &m,
                Defense {
                    airborne: true,
                    ..Defense::default()
                },
                true
            )
            .knockdown
        );
        m.knockdown = true;
        assert!(!resolve_hit(&m, Defense::default(), false).knockdown);
        assert!(resolve_hit(&m, Defense::default(), true).knockdown);
        assert!(!resolve_hit(&m, guarded(Guard::Standing), true).knockdown);
    }

    #[test]
    fn ki_flows_to_attacker_and_some_to_defender() {
        let m = test_move(HitLevel::Mid);
        let hit = resolve_hit(&m, Defense::default(), true);
        assert_eq!(hit.attacker_ki, 10.0);
        assert!((hit.defender_ki - 4.0).abs() < 0.01);
        assert_eq!(
            resolve_hit(&m, guarded(Guard::Standing), true).attacker_ki,
            5.0
        );
    }

    #[test]
    fn phases_follow_frame_data() {
        let m = test_move(HitLevel::Mid);
        assert_eq!(phase_at(&m, 0), AttackPhase::Startup);
        assert_eq!(phase_at(&m, 4), AttackPhase::Startup);
        assert_eq!(phase_at(&m, 5), AttackPhase::Active);
        assert_eq!(phase_at(&m, 7), AttackPhase::Active);
        assert_eq!(phase_at(&m, 8), AttackPhase::Recovery);
        assert_eq!(phase_at(&m, 17), AttackPhase::Recovery);
        assert_eq!(phase_at(&m, 18), AttackPhase::Finished);
    }

    #[test]
    fn hitbox_mirrors_with_facing() {
        let m = test_move(HitLevel::Mid);
        let right = hitbox(&m, Vec2::ZERO, 1.0);
        let left = hitbox(&m, Vec2::ZERO, -1.0);
        assert_eq!(right.max.x, 140.0);
        assert_eq!(right.min.x, 80.0);
        assert_eq!(left.min.x, -140.0);
        assert_eq!(left.max.x, -80.0);
        assert_eq!(right.center().y, 100.0);
    }

    #[test]
    fn hit_lands_only_within_reach() {
        let m = test_move(HitLevel::Mid);
        let hb = hitbox(&m, Vec2::ZERO, 1.0);
        let in_range = hurtbox(Vec2::new(150.0, 0.0), Posture::Standing);
        let out_of_range = hurtbox(Vec2::new(175.0, 0.0), Posture::Standing);
        assert!(hb.overlaps(&in_range));
        assert!(!hb.overlaps(&out_of_range));
    }

    #[test]
    fn crouching_avoids_high_and_jumping_avoids_low() {
        let target = Vec2::new(120.0, 0.0);
        let high = hitbox(&test_move(HitLevel::High), Vec2::ZERO, 1.0);
        let low = hitbox(&test_move(HitLevel::Low), Vec2::ZERO, 1.0);
        assert!(high.overlaps(&hurtbox(target, Posture::Standing)));
        assert!(!high.overlaps(&hurtbox(target, Posture::Crouching)));
        assert!(low.overlaps(&hurtbox(target, Posture::Standing)));
        assert!(!low.overlaps(&hurtbox(target, Posture::Airborne)));
    }

    #[test]
    fn guard_rules() {
        assert!(can_block(Guard::Standing, HitLevel::High));
        assert!(can_block(Guard::Standing, HitLevel::Mid));
        assert!(!can_block(Guard::Standing, HitLevel::Low));
        assert!(!can_block(Guard::Crouching, HitLevel::High));
        assert!(can_block(Guard::Crouching, HitLevel::Low));
        assert!(!can_block(Guard::None, HitLevel::Mid));
    }

    #[test]
    fn blocking_reduces_damage_stun_and_knockback() {
        let m = test_move(HitLevel::Mid);
        let hit = resolve_hit(&m, Defense::default(), true);
        let block = resolve_hit(&m, guarded(Guard::Standing), true);
        assert_eq!(
            (hit.outcome, block.outcome),
            (Outcome::Hit, Outcome::Blocked)
        );
        assert_eq!(hit.damage, 10.0);
        assert!((block.damage - 1.0).abs() < f32::EPSILON);
        assert!(block.stun_frames < hit.stun_frames);
        assert!(block.knockback < hit.knockback);
    }

    #[test]
    fn wrong_guard_takes_full_hit() {
        let low = test_move(HitLevel::Low);
        let res = resolve_hit(&low, guarded(Guard::Standing), true);
        assert_eq!(res.outcome, Outcome::Hit);
        assert_eq!(res.damage, low.damage);
    }

    #[test]
    fn health_is_clamped() {
        assert_eq!(apply_damage(5.0, 10.0), 0.0);
        assert_eq!(apply_damage(100.0, 4.0), 96.0);
        assert_eq!(apply_damage(100.0, -50.0), MAX_HEALTH);
    }
}
