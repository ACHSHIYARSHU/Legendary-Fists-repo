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
        Self { min: center - half, max: center + half }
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitResult {
    pub blocked: bool,
    pub damage: f32,
    pub stun_frames: u32,
    pub knockback: f32,
    pub hit_stop: u32,
}

pub fn resolve_hit(def: &MoveDef, guard: Guard) -> HitResult {
    if can_block(guard, def.hit_level) {
        HitResult {
            blocked: true,
            damage: def.damage * CHIP_DAMAGE_RATIO,
            stun_frames: def.block_stun,
            knockback: def.knockback * BLOCK_KNOCKBACK_RATIO,
            hit_stop: BLOCK_STOP_FRAMES,
        }
    } else {
        HitResult {
            blocked: false,
            damage: def.damage,
            stun_frames: def.hit_stun,
            knockback: def.knockback,
            hit_stop: HIT_STOP_FRAMES,
        }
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
        }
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
        let hit = resolve_hit(&m, Guard::None);
        let block = resolve_hit(&m, Guard::Standing);
        assert!(!hit.blocked && block.blocked);
        assert_eq!(hit.damage, 10.0);
        assert!((block.damage - 1.0).abs() < f32::EPSILON);
        assert!(block.stun_frames < hit.stun_frames);
        assert!(block.knockback < hit.knockback);
    }

    #[test]
    fn wrong_guard_takes_full_hit() {
        let low = test_move(HitLevel::Low);
        let res = resolve_hit(&low, Guard::Standing);
        assert!(!res.blocked);
        assert_eq!(res.damage, low.damage);
    }

    #[test]
    fn health_is_clamped() {
        assert_eq!(apply_damage(5.0, 10.0), 0.0);
        assert_eq!(apply_damage(100.0, 4.0), 96.0);
        assert_eq!(apply_damage(100.0, -50.0), MAX_HEALTH);
    }
}
