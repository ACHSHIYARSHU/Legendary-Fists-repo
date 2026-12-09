//! Procedural stick-figure animation drawn with gizmos.
//!
//! Poses are computed from fighter state and move frame data in a local space
//! (x = forward, y = up from the feet), so they can later be swapped for sprite sheets
//! or skeletal animation without touching combat code.

use bevy::prelude::*;

use crate::combat::systems::{SparkKind, Sparks};
use crate::combat::{AttackPhase, hitbox, hurtbox, phase_at};
use crate::fighters::{Fighter, FighterState, GROUND_Y, Side};
use crate::moves::{Limb, MoveContext, MoveDef, MoveLibrary};

/// Toggled with F1: draws hurtboxes (green) and active hitboxes (red).
#[derive(Resource, Default)]
pub struct ShowHitboxes(pub bool);

#[derive(Debug, Clone, Copy)]
pub struct Pose {
    pub head: Vec2,
    pub neck: Vec2,
    pub hip: Vec2,
    pub lead_elbow: Vec2,
    pub lead_hand: Vec2,
    pub rear_elbow: Vec2,
    pub rear_hand: Vec2,
    pub lead_knee: Vec2,
    pub lead_foot: Vec2,
    pub rear_knee: Vec2,
    pub rear_foot: Vec2,
}

impl Pose {
    fn points(&mut self) -> [&mut Vec2; 11] {
        [
            &mut self.head,
            &mut self.neck,
            &mut self.hip,
            &mut self.lead_elbow,
            &mut self.lead_hand,
            &mut self.rear_elbow,
            &mut self.rear_hand,
            &mut self.lead_knee,
            &mut self.lead_foot,
            &mut self.rear_knee,
            &mut self.rear_foot,
        ]
    }

    fn lerp(mut self, mut other: Pose, t: f32) -> Pose {
        for (a, b) in self.points().into_iter().zip(other.points()) {
            *a = a.lerp(*b, t);
        }
        self
    }

    fn fighting_stance() -> Self {
        Self {
            head: Vec2::new(8.0, 172.0),
            neck: Vec2::new(6.0, 150.0),
            hip: Vec2::new(0.0, 95.0),
            lead_elbow: Vec2::new(26.0, 122.0),
            lead_hand: Vec2::new(42.0, 146.0),
            rear_elbow: Vec2::new(4.0, 118.0),
            rear_hand: Vec2::new(22.0, 140.0),
            lead_knee: Vec2::new(26.0, 50.0),
            lead_foot: Vec2::new(36.0, 0.0),
            rear_knee: Vec2::new(-16.0, 48.0),
            rear_foot: Vec2::new(-34.0, 0.0),
        }
    }

    fn shift_upper(&mut self, offset: Vec2) {
        for p in [
            &mut self.head,
            &mut self.neck,
            &mut self.hip,
            &mut self.lead_elbow,
            &mut self.lead_hand,
            &mut self.rear_elbow,
            &mut self.rear_hand,
        ] {
            *p += offset;
        }
    }

    fn crouching() -> Self {
        let mut pose = Self::fighting_stance();
        pose.shift_upper(Vec2::new(6.0, -38.0));
        pose.hip = Vec2::new(0.0, 58.0);
        pose.lead_knee = Vec2::new(38.0, 42.0);
        pose.rear_knee = Vec2::new(-30.0, 34.0);
        pose.lead_foot = Vec2::new(40.0, 0.0);
        pose.rear_foot = Vec2::new(-38.0, 0.0);
        pose
    }

    fn guard_arms(&mut self) {
        let base = self.neck - Vec2::new(6.0, 150.0);
        self.lead_elbow = base + Vec2::new(24.0, 128.0);
        self.lead_hand = base + Vec2::new(32.0, 162.0);
        self.rear_elbow = base + Vec2::new(18.0, 118.0);
        self.rear_hand = base + Vec2::new(30.0, 150.0);
    }

    fn knocked_down() -> Self {
        Self {
            head: Vec2::new(-142.0, 14.0),
            neck: Vec2::new(-120.0, 12.0),
            hip: Vec2::new(-60.0, 10.0),
            lead_elbow: Vec2::new(-108.0, 30.0),
            lead_hand: Vec2::new(-86.0, 8.0),
            rear_elbow: Vec2::new(-130.0, 30.0),
            rear_hand: Vec2::new(-150.0, 40.0),
            lead_knee: Vec2::new(-20.0, 26.0),
            lead_foot: Vec2::new(14.0, 6.0),
            rear_knee: Vec2::new(-26.0, 18.0),
            rear_foot: Vec2::new(8.0, 4.0),
        }
    }

    fn reeling() -> Self {
        let mut pose = Self::fighting_stance();
        pose.head = Vec2::new(-16.0, 166.0);
        pose.neck = Vec2::new(-10.0, 148.0);
        pose.lead_elbow = Vec2::new(4.0, 118.0);
        pose.lead_hand = Vec2::new(14.0, 132.0);
        pose.rear_elbow = Vec2::new(-24.0, 118.0);
        pose.rear_hand = Vec2::new(-30.0, 136.0);
        pose
    }

    /// Palm-heel parry: the lead palm pushes the attack aside, rear hand ready to counter.
    fn parrying() -> Self {
        let mut pose = Self::fighting_stance();
        pose.shift_upper(Vec2::new(10.0, 0.0));
        pose.lead_elbow = Vec2::new(44.0, 128.0);
        pose.lead_hand = Vec2::new(72.0, 150.0);
        pose.rear_elbow = Vec2::new(10.0, 112.0);
        pose.rear_hand = Vec2::new(18.0, 124.0);
        pose
    }

    /// Thrown backwards through the air after a knockdown hit.
    fn tumbling() -> Self {
        Self {
            head: Vec2::new(-70.0, 120.0),
            neck: Vec2::new(-52.0, 108.0),
            hip: Vec2::new(0.0, 70.0),
            lead_elbow: Vec2::new(-40.0, 140.0),
            lead_hand: Vec2::new(-20.0, 160.0),
            rear_elbow: Vec2::new(-74.0, 140.0),
            rear_hand: Vec2::new(-90.0, 160.0),
            lead_knee: Vec2::new(36.0, 90.0),
            lead_foot: Vec2::new(64.0, 110.0),
            rear_knee: Vec2::new(30.0, 60.0),
            rear_foot: Vec2::new(54.0, 50.0),
        }
    }

    fn airborne() -> Self {
        let mut pose = Self::fighting_stance();
        pose.lead_knee = Vec2::new(30.0, 70.0);
        pose.lead_foot = Vec2::new(14.0, 32.0);
        pose.rear_knee = Vec2::new(-4.0, 62.0);
        pose.rear_foot = Vec2::new(-22.0, 30.0);
        pose
    }
}

/// Bends a two-segment limb: the joint sits at the midpoint, pushed sideways by `bend`.
fn joint_between(root: Vec2, end: Vec2, bend: f32) -> Vec2 {
    let mid = (root + end) / 2.0;
    let dir = (end - root).normalize_or_zero();
    mid + Vec2::new(-dir.y, dir.x) * bend
}

fn apply_attack(pose: &mut Pose, def: &MoveDef, frame: u32) {
    let phase = phase_at(def, frame);
    let mut limb = def.limb;
    let (chamber, extend) = match phase {
        AttackPhase::Startup => (frame as f32 / def.startup as f32, 0.0),
        // Multi-hit techniques snap out once per hit, alternating legs.
        AttackPhase::Active if def.hits > 1 => {
            if def.hit_segment(frame) % 2 == 1 {
                limb = match limb {
                    Limb::LeadFoot => Limb::RearFoot,
                    Limb::RearFoot => Limb::LeadFoot,
                    Limb::LeadHand => Limb::RearHand,
                    Limb::RearHand => Limb::LeadHand,
                };
            }
            let t = def.segment_progress(frame);
            (1.0, (t * std::f32::consts::PI).sin().max(0.25))
        }
        AttackPhase::Active => (1.0, 1.0),
        AttackPhase::Recovery => {
            let r = (frame - def.startup - def.active) as f32 / def.recovery as f32;
            (1.0 - r, 1.0 - r)
        }
        AttackPhase::Finished => (0.0, 0.0),
    };
    let target = Vec2::new(def.reach - 12.0, def.hitbox_y);

    if limb.is_kick() {
        // Lean the torso away from high kicks for balance.
        let lean = if def.hitbox_y > 120.0 { 26.0 } else { 14.0 };
        pose.head.x -= lean * chamber;
        pose.neck.x -= lean * chamber * 0.8;
        let hip = pose.hip;
        let chamber_knee = Vec2::new(36.0, (hip.y - 5.0 + (target.y - hip.y) * 0.4).max(30.0));
        let chamber_foot = chamber_knee + Vec2::new(-20.0, -38.0);
        let extended_knee = hip.lerp(target, 0.5) + Vec2::new(0.0, 6.0);
        let (knee, foot) = match limb {
            Limb::LeadFoot => (&mut pose.lead_knee, &mut pose.lead_foot),
            _ => (&mut pose.rear_knee, &mut pose.rear_foot),
        };
        let (base_knee, base_foot) = (*knee, *foot);
        let chambered_knee = base_knee.lerp(chamber_knee, chamber);
        let chambered_foot = base_foot.lerp(chamber_foot, chamber);
        *knee = chambered_knee.lerp(extended_knee, extend);
        *foot = chambered_foot.lerp(target, extend);
    } else {
        // Punches drive the hips forward.
        let lunge = Vec2::new(18.0 * extend, 0.0);
        pose.shift_upper(lunge);
        let shoulder = pose.neck - Vec2::new(0.0, 6.0);
        let chamber_hand = Vec2::new(pose.hip.x + 4.0, pose.hip.y + 18.0);
        let (elbow, hand) = match limb {
            Limb::LeadHand => (&mut pose.lead_elbow, &mut pose.lead_hand),
            _ => (&mut pose.rear_elbow, &mut pose.rear_hand),
        };
        let chambered = hand.lerp(chamber_hand, chamber * (1.0 - extend) * 0.6);
        *hand = chambered.lerp(target, extend);
        *elbow = joint_between(shoulder, *hand, -10.0);
    }
}

pub fn pose_for(fighter: &Fighter, library: &MoveLibrary) -> Pose {
    let t = fighter.anim_time;
    match fighter.state {
        FighterState::Idle => {
            let mut pose = Pose::fighting_stance();
            let bob = (t * 5.0).sin() * 2.5;
            pose.shift_upper(Vec2::new(0.0, bob));
            pose.lead_knee.y += bob * 0.5;
            pose.rear_knee.y += bob * 0.5;
            pose
        }
        FighterState::Walk => {
            let mut pose = Pose::fighting_stance();
            let s = (t * 11.0).sin();
            pose.lead_foot += Vec2::new(s * 12.0, s.max(0.0) * 8.0);
            pose.rear_foot += Vec2::new(-s * 12.0, (-s).max(0.0) * 8.0);
            pose.lead_knee.x += s * 6.0;
            pose.rear_knee.x -= s * 6.0;
            pose.shift_upper(Vec2::new(0.0, (t * 22.0).sin().abs() * 3.0));
            pose
        }
        FighterState::Crouch => Pose::crouching(),
        FighterState::Airborne => Pose::airborne(),
        FighterState::Block { crouching } => {
            let mut pose = if crouching {
                Pose::crouching()
            } else {
                Pose::fighting_stance()
            };
            pose.guard_arms();
            pose
        }
        FighterState::BlockStun { crouching, .. } => {
            let mut pose = if crouching {
                Pose::crouching()
            } else {
                Pose::fighting_stance()
            };
            pose.guard_arms();
            pose.shift_upper(Vec2::new(-6.0, 0.0));
            pose
        }
        FighterState::HitStun(_) => Pose::reeling(),
        FighterState::Parrying(_) => Pose::parrying(),
        FighterState::Knockout | FighterState::Knockdown { .. } => {
            if fighter.grounded {
                Pose::knocked_down()
            } else {
                Pose::tumbling()
            }
        }
        FighterState::GetUp(frames) => {
            // Lying -> crouch -> stance as the get-up timer runs out.
            let t = 1.0 - frames as f32 / crate::fighters::GETUP_FRAMES as f32;
            if t < 0.5 {
                Pose::knocked_down().lerp(Pose::crouching(), t * 2.0)
            } else {
                Pose::crouching().lerp(Pose::fighting_stance(), (t - 0.5) * 2.0)
            }
        }
        FighterState::Landing(_) => Pose::crouching(),
        FighterState::Attack(attack) => {
            let def = library.get(attack.move_index);
            let mut pose = if !fighter.grounded {
                Pose::airborne()
            } else if def.base_pose() == MoveContext::Crouching {
                Pose::crouching()
            } else {
                Pose::fighting_stance()
            };
            apply_attack(&mut pose, def, attack.frame);
            pose
        }
    }
}

struct Palette {
    uniform: Color,
    shade: Color,
    belt: Color,
    skin: Color,
}

fn palette(side: Side) -> Palette {
    match side {
        // Traditional white dobok, black belt.
        Side::P1 => Palette {
            uniform: Color::srgb(0.96, 0.95, 0.9),
            shade: Color::srgb(0.72, 0.72, 0.7),
            belt: Color::srgb(0.06, 0.06, 0.06),
            skin: Color::srgb(0.87, 0.7, 0.55),
        },
        // Midnight-blue dobok, red belt.
        Side::P2 => Palette {
            uniform: Color::srgb(0.2, 0.26, 0.55),
            shade: Color::srgb(0.12, 0.16, 0.36),
            belt: Color::srgb(0.8, 0.12, 0.12),
            skin: Color::srgb(0.72, 0.53, 0.38),
        },
    }
}

pub fn draw_fighters(mut gizmos: Gizmos, fighters: Query<&Fighter>, library: Res<MoveLibrary>) {
    for fighter in &fighters {
        let colors = palette(fighter.side);
        let pose = pose_for(fighter, &library);
        // A knocked-down fighter near a wall falls the other way so the body stays on screen.
        let mut facing = fighter.facing;
        let lying = matches!(
            fighter.state,
            FighterState::Knockout | FighterState::Knockdown { .. } | FighterState::GetUp(_)
        );
        if lying && (fighter.pos.x - facing * 160.0).abs() > 630.0 {
            facing = -facing;
        }
        if let FighterState::Attack(attack) = fighter.state {
            let def = library.get(attack.move_index);
            // Spinning techniques turn the back to the opponent for the first part of the startup.
            if def.spin && attack.frame * 5 < def.startup * 3 {
                facing = -facing;
            }
            draw_technique_effects(&mut gizmos, fighter, def, attack.frame);
        }
        let to_world = |p: Vec2| Vec2::new(fighter.pos.x + p.x * facing, fighter.pos.y + p.y);
        let mut line = |a: Vec2, b: Vec2, c: Color| gizmos.line_2d(to_world(a), to_world(b), c);

        // Rear limbs first (darker) so the lead side reads as closer to the camera.
        let shoulder = pose.neck - Vec2::new(0.0, 6.0);
        line(shoulder, pose.rear_elbow, colors.shade);
        line(pose.rear_elbow, pose.rear_hand, colors.shade);
        line(pose.hip, pose.rear_knee, colors.shade);
        line(pose.rear_knee, pose.rear_foot, colors.shade);

        // Torso drawn as two parallel strokes for width.
        for dx in [-6.0, 0.0, 6.0] {
            line(
                pose.hip + Vec2::new(dx, 0.0),
                pose.neck + Vec2::new(dx * 1.2, -4.0),
                colors.uniform,
            );
        }
        let belt_y = pose.hip + Vec2::new(0.0, 4.0);
        line(
            belt_y + Vec2::new(-12.0, 0.0),
            belt_y + Vec2::new(14.0, 0.0),
            colors.belt,
        );
        line(
            belt_y + Vec2::new(8.0, 0.0),
            belt_y + Vec2::new(16.0, -16.0),
            colors.belt,
        );

        line(pose.hip, pose.lead_knee, colors.uniform);
        line(pose.lead_knee, pose.lead_foot, colors.uniform);
        line(shoulder, pose.lead_elbow, colors.uniform);
        line(pose.lead_elbow, pose.lead_hand, colors.uniform);
        line(pose.neck, pose.head, colors.skin);

        let head = to_world(pose.head);
        for radius in [4.0, 9.0] {
            gizmos.circle_2d(Isometry2d::from_translation(head), radius, colors.skin);
        }
        for hand in [pose.lead_hand, pose.rear_hand] {
            gizmos.circle_2d(
                Isometry2d::from_translation(to_world(hand)),
                3.0,
                colors.skin,
            );
        }

        let shadow_width = (60.0 - (fighter.pos.y - GROUND_Y) * 0.08).max(24.0);
        gizmos.ellipse_2d(
            Isometry2d::from_translation(Vec2::new(fighter.pos.x, GROUND_Y - 4.0)),
            Vec2::new(shadow_width / 2.0, 4.0),
            Color::srgba(0.0, 0.0, 0.0, 0.35),
        );
    }
}

/// Ki aura around special techniques and a motion arc for spinning kicks.
fn draw_technique_effects(gizmos: &mut Gizmos, fighter: &Fighter, def: &MoveDef, frame: u32) {
    let phase = phase_at(def, frame);
    let center = fighter.pos + Vec2::new(0.0, 100.0);
    if def.is_special() && matches!(phase, AttackPhase::Startup | AttackPhase::Active) {
        let pulse = (frame as f32 * 0.6).sin() * 6.0;
        let color = match fighter.side {
            Side::P1 => Color::srgba(1.0, 0.85, 0.3, 0.55),
            Side::P2 => Color::srgba(0.45, 0.7, 1.0, 0.55),
        };
        for (i, radius) in [92.0, 108.0].into_iter().enumerate() {
            let r = radius + pulse * if i == 0 { 1.0 } else { -1.0 };
            gizmos.ellipse_2d(
                Isometry2d::from_translation(center),
                Vec2::new(r * 0.62, r),
                color,
            );
        }
    }
    if def.spin && phase == AttackPhase::Active {
        let angle = frame as f32 * 0.9;
        let color = Color::srgba(1.0, 1.0, 1.0, 0.45);
        gizmos.arc_2d(
            Isometry2d::new(
                fighter.pos + Vec2::new(0.0, def.hitbox_y),
                Rot2::radians(angle),
            ),
            std::f32::consts::PI * 0.9,
            def.reach * 0.75,
            color,
        );
    }
}

pub fn draw_sparks(mut gizmos: Gizmos, sparks: Res<Sparks>) {
    for spark in &sparks.0 {
        let fade = 1.0 - spark.age / 0.3;
        let (color, scale) = match spark.kind {
            SparkKind::Block => (Color::srgba(0.6, 0.85, 1.0, fade), 1.0),
            SparkKind::Hit => (Color::srgba(1.0, 0.85, 0.2, fade), 1.0),
            SparkKind::Heavy => (Color::srgba(1.0, 0.45, 0.15, fade), 1.6),
            SparkKind::Parry => (Color::srgba(1.0, 1.0, 1.0, fade), 1.9),
        };
        let radius = (8.0 + spark.age * 140.0) * scale;
        gizmos.circle_2d(Isometry2d::from_translation(spark.position), radius, color);
        for i in 0..8 {
            let dir = Vec2::from_angle(i as f32 * std::f32::consts::TAU / 8.0);
            gizmos.line_2d(
                spark.position + dir * radius * 0.6,
                spark.position + dir * radius * 1.3,
                color,
            );
        }
    }
}

pub fn draw_hitboxes(
    mut gizmos: Gizmos,
    show: Res<ShowHitboxes>,
    fighters: Query<&Fighter>,
    library: Res<MoveLibrary>,
) {
    if !show.0 {
        return;
    }
    for fighter in &fighters {
        let hurt = hurtbox(fighter.pos, fighter.posture());
        gizmos.rect_2d(
            Isometry2d::from_translation(hurt.center()),
            hurt.size(),
            Color::srgb(0.2, 1.0, 0.3),
        );
        if let FighterState::Attack(attack) = fighter.state {
            let def = library.get(attack.move_index);
            let hb = hitbox(def, fighter.pos, fighter.facing);
            let color = match phase_at(def, attack.frame) {
                AttackPhase::Active => Color::srgb(1.0, 0.15, 0.15),
                _ => Color::srgba(1.0, 0.5, 0.5, 0.35),
            };
            gizmos.rect_2d(Isometry2d::from_translation(hb.center()), hb.size(), color);
        }
    }
}

pub fn toggle_hitboxes(keys: Res<ButtonInput<KeyCode>>, mut show: ResMut<ShowHitboxes>) {
    if keys.just_pressed(KeyCode::F1) {
        show.0 = !show.0;
    }
}

pub fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    let (config, _) = store.config_mut::<DefaultGizmoConfigGroup>();
    config.line.width = 9.0;
    config.line.joints = GizmoLineJoint::Round(6);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fighters::ActiveAttack;

    #[test]
    fn active_kick_reaches_the_hitbox() {
        let lib = MoveLibrary::from_ron(include_str!("../../assets/data/moves.ron")).unwrap();
        let index = lib.index_of("front_kick").unwrap();
        let def = lib.get(index);
        let mut fighter = Fighter::new(Side::P1);
        fighter.state = FighterState::Attack(ActiveAttack {
            move_index: index,
            frame: def.startup,
            ..default()
        });
        let pose = pose_for(&fighter, &lib);
        assert!((pose.lead_foot - Vec2::new(def.reach - 12.0, def.hitbox_y)).length() < 0.01);
    }

    #[test]
    fn spinning_and_multi_hit_kicks_animate_both_legs() {
        let lib = MoveLibrary::from_ron(include_str!("../../assets/data/moves.ron")).unwrap();
        let index = lib.index_of("five_kick_combination").unwrap();
        let def = lib.get(index);
        let mut fighter = Fighter::new(Side::P1);
        let seg_len = def.active / def.hits;
        let mut extended = |frame: u32| {
            fighter.state = FighterState::Attack(ActiveAttack {
                move_index: index,
                frame,
                ..default()
            });
            let pose = pose_for(&fighter, &lib);
            (pose.lead_foot.x, pose.rear_foot.x)
        };
        let (lead_a, rear_a) = extended(def.startup + seg_len / 2);
        let (lead_b, rear_b) = extended(def.startup + seg_len + seg_len / 2);
        assert!(lead_a > rear_a + 50.0, "first kick should use the lead leg");
        assert!(
            rear_b > lead_b + 50.0,
            "second kick should use the rear leg"
        );
    }

    #[test]
    fn getup_blends_from_floor_to_stance() {
        let lib = MoveLibrary::from_ron(include_str!("../../assets/data/moves.ron")).unwrap();
        let mut fighter = Fighter::new(Side::P1);
        fighter.state = FighterState::GetUp(crate::fighters::GETUP_FRAMES);
        let start = pose_for(&fighter, &lib);
        fighter.state = FighterState::GetUp(1);
        let end = pose_for(&fighter, &lib);
        assert!(start.head.y < 40.0 && end.head.y > 150.0);
    }
}
