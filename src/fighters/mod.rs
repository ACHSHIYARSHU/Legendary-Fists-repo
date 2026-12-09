//! Fighter components, the state machine that turns intents into actions, and movement physics.

use bevy::prelude::*;

use crate::combat::{AttackPhase, BODY_HALF_WIDTH, Guard, MAX_HEALTH, Posture, phase_at};
use crate::input::{BUFFER_FRAMES, InputBuffer};
use crate::moves::{MoveContext, MoveLibrary};

pub const GROUND_Y: f32 = -230.0;
pub const STAGE_HALF_WIDTH: f32 = 590.0;
pub const START_OFFSET: f32 = 220.0;
const GRAVITY: f32 = 2600.0;
const JUMP_VELOCITY: f32 = 980.0;
const JUMP_HORIZONTAL: f32 = 260.0;
const WALK_FORWARD: f32 = 230.0;
const WALK_BACK: f32 = 175.0;
/// Per-tick multiplier applied to knockback velocity while stunned on the ground.
const KNOCKBACK_DECAY: f32 = 0.86;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    P1,
    P2,
}

impl Side {
    pub fn index(self) -> usize {
        match self {
            Side::P1 => 0,
            Side::P2 => 1,
        }
    }

    pub fn start_x(self) -> f32 {
        match self {
            Side::P1 => -START_OFFSET,
            Side::P2 => START_OFFSET,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveAttack {
    pub move_index: usize,
    pub frame: u32,
    pub has_hit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FighterState {
    Idle,
    Walk,
    Crouch,
    Airborne,
    Block { crouching: bool },
    Attack(ActiveAttack),
    HitStun(u32),
    BlockStun { frames: u32, crouching: bool },
    Knockout,
}

/// What a controller (keyboard or AI) wants the fighter to do this tick.
/// Attack presses go through the [`InputBuffer`] instead.
#[derive(Component, Debug, Default, Clone, Copy)]
pub struct Intent {
    /// -1.0 = left, 1.0 = right (world space).
    pub move_x: f32,
    pub jump: bool,
    pub crouch: bool,
    pub block: bool,
}

#[derive(Component, Debug, Clone)]
pub struct Fighter {
    pub side: Side,
    pub health: f32,
    /// Feet position in world space.
    pub pos: Vec2,
    pub vel: Vec2,
    /// +1.0 facing right, -1.0 facing left.
    pub facing: f32,
    pub grounded: bool,
    pub state: FighterState,
    /// Seconds spent in the current kind of state; drives idle/walk cycles.
    pub anim_time: f32,
}

impl Fighter {
    pub fn new(side: Side) -> Self {
        Self {
            side,
            health: MAX_HEALTH,
            pos: Vec2::new(side.start_x(), GROUND_Y),
            vel: Vec2::ZERO,
            facing: if side == Side::P1 { 1.0 } else { -1.0 },
            grounded: true,
            state: FighterState::Idle,
            anim_time: 0.0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.side);
    }

    pub fn posture(&self) -> Posture {
        if !self.grounded {
            return Posture::Airborne;
        }
        match self.state {
            FighterState::Crouch
            | FighterState::Block { crouching: true }
            | FighterState::BlockStun { crouching: true, .. } => Posture::Crouching,
            _ => Posture::Standing,
        }
    }

    pub fn guard(&self) -> Guard {
        match self.state {
            FighterState::Block { crouching } | FighterState::BlockStun { crouching, .. } => {
                if crouching { Guard::Crouching } else { Guard::Standing }
            }
            _ => Guard::None,
        }
    }

    /// True when the fighter can start a new action on the ground.
    pub fn is_actionable(&self) -> bool {
        self.grounded
            && matches!(
                self.state,
                FighterState::Idle | FighterState::Walk | FighterState::Crouch | FighterState::Block { .. }
            )
    }
}

#[derive(Bundle)]
pub struct FighterBundle {
    fighter: Fighter,
    intent: Intent,
    buffer: InputBuffer,
}

impl FighterBundle {
    pub fn new(side: Side) -> Self {
        Self { fighter: Fighter::new(side), intent: Intent::default(), buffer: InputBuffer::default() }
    }
}

fn start_attack(fighter: &mut Fighter, move_index: usize) {
    fighter.state = FighterState::Attack(ActiveAttack { move_index, frame: 0, has_hit: false });
    if fighter.grounded {
        fighter.vel.x = 0.0;
    }
}

/// Advances each fighter's state machine by one simulation tick.
pub fn control(mut fighters: Query<(&mut Fighter, &Intent, &mut InputBuffer)>, library: Res<MoveLibrary>) {
    for (mut f, intent, mut buffer) in &mut fighters {
        let previous = std::mem::discriminant(&f.state);
        match f.state {
            FighterState::Knockout => {}
            FighterState::HitStun(frames) => {
                f.state = if frames <= 1 { FighterState::Idle } else { FighterState::HitStun(frames - 1) };
            }
            FighterState::BlockStun { frames, crouching } => {
                f.state = if frames <= 1 {
                    FighterState::Block { crouching }
                } else {
                    FighterState::BlockStun { frames: frames - 1, crouching }
                };
            }
            FighterState::Attack(mut attack) => {
                attack.frame += 1;
                let def = library.get(attack.move_index);
                let phase = phase_at(def, attack.frame);
                // A connected attack can be cancelled into its listed follow-ups (combo chains).
                let cancel = if attack.has_hit && phase != AttackPhase::Startup {
                    buffer.take_matching(|button| {
                        library
                            .find(button, def.context)
                            .filter(|&next| library.can_cancel(attack.move_index, next))
                    })
                } else {
                    None
                };
                if let Some(next) = cancel {
                    start_attack(&mut f, next);
                } else if phase == AttackPhase::Finished {
                    f.state = if f.grounded { FighterState::Idle } else { FighterState::Airborne };
                } else {
                    f.state = FighterState::Attack(attack);
                }
            }
            FighterState::Airborne => {
                if let Some(next) = buffer.take_matching(|b| library.find(b, MoveContext::Airborne)) {
                    start_attack(&mut f, next);
                }
            }
            _ if f.is_actionable() => {
                let context = if intent.crouch { MoveContext::Crouching } else { MoveContext::Standing };
                if let Some(next) = buffer.take_matching(|b| library.find(b, context)) {
                    start_attack(&mut f, next);
                } else if intent.jump {
                    f.vel = Vec2::new(intent.move_x * JUMP_HORIZONTAL, JUMP_VELOCITY);
                    f.grounded = false;
                    f.state = FighterState::Airborne;
                } else if intent.block {
                    f.state = FighterState::Block { crouching: intent.crouch };
                    f.vel.x = 0.0;
                } else if intent.crouch {
                    f.state = FighterState::Crouch;
                    f.vel.x = 0.0;
                } else if intent.move_x != 0.0 {
                    let forward = intent.move_x.signum() == f.facing;
                    let speed = if forward { WALK_FORWARD } else { WALK_BACK };
                    f.vel.x = intent.move_x.signum() * speed;
                    f.state = FighterState::Walk;
                } else {
                    f.vel.x = 0.0;
                    f.state = FighterState::Idle;
                }
            }
            _ => {}
        }
        if std::mem::discriminant(&f.state) != previous {
            f.anim_time = 0.0;
        }
        buffer.tick(BUFFER_FRAMES);
    }
}

/// Integrates velocity, applies gravity, stage bounds, body collision and facing.
pub fn physics(mut fighters: Query<&mut Fighter>, time: Res<Time>) {
    let dt = time.delta_secs();
    for mut f in &mut fighters {
        f.anim_time += dt;
        if !f.grounded {
            f.vel.y -= GRAVITY * dt;
        } else if matches!(
            f.state,
            FighterState::HitStun(_) | FighterState::BlockStun { .. } | FighterState::Knockout
        ) {
            f.vel.x *= KNOCKBACK_DECAY;
        }
        let vel = f.vel;
        f.pos += vel * dt;
        if f.pos.y <= GROUND_Y {
            f.pos.y = GROUND_Y;
            if !f.grounded {
                f.grounded = true;
                f.vel.y = 0.0;
                // Landing ends jumps and any unfinished air attack.
                if matches!(f.state, FighterState::Airborne | FighterState::Attack(_)) {
                    f.state = FighterState::Idle;
                    f.vel.x = 0.0;
                    f.anim_time = 0.0;
                }
            }
        }
        f.pos.x = f.pos.x.clamp(-STAGE_HALF_WIDTH, STAGE_HALF_WIDTH);
    }

    let mut list: Vec<Mut<Fighter>> = fighters.iter_mut().collect();
    if list.len() != 2 {
        return;
    }
    let (a, b) = list.split_at_mut(1);
    let (a, b) = (&mut a[0], &mut b[0]);

    // Push bodies apart when they overlap (ignored if one fighter is clearly above the other).
    let min_gap = BODY_HALF_WIDTH * 2.0;
    let dx = b.pos.x - a.pos.x;
    if dx.abs() < min_gap && (a.pos.y - b.pos.y).abs() < 120.0 {
        let dir = if dx == 0.0 { -a.facing } else { dx.signum() };
        let push = (min_gap - dx.abs()) / 2.0;
        a.pos.x -= dir * push;
        b.pos.x += dir * push;
        a.pos.x = a.pos.x.clamp(-STAGE_HALF_WIDTH, STAGE_HALF_WIDTH);
        b.pos.x = b.pos.x.clamp(-STAGE_HALF_WIDTH, STAGE_HALF_WIDTH);
        // If one fighter is pinned against a wall, the other absorbs the remaining push.
        let gap = (b.pos.x - a.pos.x) * dir;
        if gap < min_gap {
            let fix = min_gap - gap;
            if a.pos.x.abs() >= STAGE_HALF_WIDTH - 0.1 {
                b.pos.x += dir * fix;
            } else {
                a.pos.x -= dir * fix;
            }
        }
    }

    // Fighters turn to face each other whenever they are free to act.
    let towards_b = (b.pos.x - a.pos.x).signum();
    for (f, dir) in [(a, towards_b), (b, -towards_b)] {
        if dir != 0.0 && f.is_actionable() {
            f.facing = dir;
        }
    }
}

pub fn spawn_fighters(mut commands: Commands) {
    use crate::ai::AiBrain;
    use crate::input::PlayerControlled;
    use crate::states::AppState;
    commands.spawn((FighterBundle::new(Side::P1), PlayerControlled, DespawnOnExit(AppState::Fight)));
    commands.spawn((FighterBundle::new(Side::P2), AiBrain::default(), DespawnOnExit(AppState::Fight)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crouch_block_is_crouching_guard() {
        let mut f = Fighter::new(Side::P1);
        f.state = FighterState::Block { crouching: true };
        assert_eq!(f.guard(), Guard::Crouching);
        assert_eq!(f.posture(), Posture::Crouching);
        f.state = FighterState::HitStun(5);
        assert_eq!(f.guard(), Guard::None);
    }

    #[test]
    fn stunned_or_airborne_fighters_cannot_act() {
        let mut f = Fighter::new(Side::P2);
        assert!(f.is_actionable());
        f.state = FighterState::HitStun(3);
        assert!(!f.is_actionable());
        f.state = FighterState::Idle;
        f.grounded = false;
        assert!(!f.is_actionable());
    }
}
