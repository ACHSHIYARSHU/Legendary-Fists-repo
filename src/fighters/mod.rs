//! Fighter components, the state machine that turns intents into actions, and movement physics.

use bevy::prelude::*;

use crate::combat::{
    AttackPhase, BODY_HALF_WIDTH, Guard, MAX_HEALTH, MAX_KI, MAX_STAMINA, Posture, phase_at,
};
use crate::input::{BUFFER_FRAMES, InputBuffer};
use crate::moves::{AttackButton, Direction, MoveContext, MoveLibrary};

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
const TICK: f32 = 1.0 / 60.0;
/// Stamina regained per second while free, while guarding, and while attacking.
const STAMINA_REGEN: f32 = 16.0;
const STAMINA_REGEN_GUARDING: f32 = 6.0;
/// Ticks after a fresh block press during which a blocked attack is parried instead.
pub const PARRY_WINDOW: u32 = 6;
/// Minimum ticks between parry windows, so mashing block does not parry everything.
pub const PARRY_COOLDOWN: u32 = 30;
/// Ticks a fighter shows the parry pose; they can attack out of it immediately.
pub const PARRY_POSE_FRAMES: u32 = 12;
/// Ticks lying down after a knockdown, or after a quick rise (jump pressed while down).
pub const DOWN_FRAMES: u32 = 50;
pub const QUICK_RISE_FRAMES: u32 = 16;
pub const GETUP_FRAMES: u32 = 18;
/// Ticks the stamina/Ki bar flashes when an attack is refused for lack of resources.
pub const DENIED_FLASH_FRAMES: u32 = 24;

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

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ActiveAttack {
    pub move_index: usize,
    pub frame: u32,
    /// The move has connected at least once (enables combo cancels).
    pub has_hit: bool,
    /// Hits of a multi-hit move already resolved.
    pub hits_done: u32,
    /// Performed from a crouching posture (lower hurtbox).
    pub crouching: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FighterState {
    Idle,
    Walk,
    Crouch,
    Airborne,
    Block {
        crouching: bool,
    },
    Attack(ActiveAttack),
    HitStun(u32),
    BlockStun {
        frames: u32,
        crouching: bool,
    },
    /// Just parried an attack; can act immediately.
    Parrying(u32),
    /// Launched or lying on the floor; invulnerable. `frames` counts down once grounded.
    Knockdown {
        frames: u32,
    },
    /// Standing back up after a knockdown; invulnerable.
    GetUp(u32),
    /// Recovery after landing from a leaping technique.
    Landing(u32),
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
    /// Guard without opening a parry window (the CPU uses this when it only means to block).
    pub no_parry: bool,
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
    pub stamina: f32,
    pub ki: f32,
    pub parry_window: u32,
    pub parry_cooldown: u32,
    /// Whether block was held last tick (to detect fresh presses).
    pub block_held: bool,
    /// Unblocked hits taken since this fighter was last able to act.
    pub combo_hits: u32,
    pub pending_landing_lag: u32,
    pub denied_flash: u32,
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
            stamina: MAX_STAMINA,
            ki: 0.0,
            parry_window: 0,
            parry_cooldown: 0,
            block_held: false,
            combo_hits: 0,
            pending_landing_lag: 0,
            denied_flash: 0,
        }
    }

    /// Resets for a new round; Ki carries over between rounds of a match unless `keep_ki` is false.
    pub fn reset(&mut self, keep_ki: bool) {
        let ki = self.ki;
        *self = Self::new(self.side);
        if keep_ki {
            self.ki = ki;
        }
    }

    pub fn is_invulnerable(&self) -> bool {
        matches!(
            self.state,
            FighterState::Knockdown { .. } | FighterState::GetUp(_) | FighterState::Knockout
        )
    }

    /// Facing direction of an input relative to this fighter.
    pub fn direction_of(&self, move_x: f32) -> Direction {
        Direction::from_input(move_x, self.facing)
    }

    pub fn posture(&self) -> Posture {
        if !self.grounded {
            return Posture::Airborne;
        }
        match self.state {
            FighterState::Crouch
            | FighterState::GetUp(_)
            | FighterState::Block { crouching: true }
            | FighterState::BlockStun {
                crouching: true, ..
            } => Posture::Crouching,
            FighterState::Attack(attack) if attack.crouching => Posture::Crouching,
            _ => Posture::Standing,
        }
    }

    pub fn guard(&self) -> Guard {
        match self.state {
            FighterState::Block { crouching } | FighterState::BlockStun { crouching, .. } => {
                if crouching {
                    Guard::Crouching
                } else {
                    Guard::Standing
                }
            }
            _ => Guard::None,
        }
    }

    /// True when the fighter can start a new action on the ground.
    pub fn is_actionable(&self) -> bool {
        self.grounded
            && matches!(
                self.state,
                FighterState::Idle
                    | FighterState::Walk
                    | FighterState::Crouch
                    | FighterState::Block { .. }
                    | FighterState::Parrying(_)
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
        Self {
            fighter: Fighter::new(side),
            intent: Intent::default(),
            buffer: InputBuffer::default(),
        }
    }
}

fn start_attack(fighter: &mut Fighter, move_index: usize, library: &MoveLibrary) {
    let def = library.get(move_index);
    fighter.stamina = (fighter.stamina - def.stamina_cost).max(0.0);
    fighter.ki = (fighter.ki - def.ki_cost).max(0.0);
    fighter.state = FighterState::Attack(ActiveAttack {
        move_index,
        crouching: fighter.grounded && def.base_pose() == MoveContext::Crouching,
        ..default()
    });
    if fighter.grounded {
        fighter.vel.x = 0.0;
    }
}

/// Takes the oldest buffered press that maps to a move the fighter can afford.
/// Refused presses flash the meters so the player knows why nothing came out.
fn take_affordable(
    fighter: &mut Fighter,
    buffer: &mut InputBuffer,
    library: &MoveLibrary,
    mut lookup: impl FnMut(AttackButton) -> Option<usize>,
) -> Option<usize> {
    let (stamina, ki) = (fighter.stamina, fighter.ki);
    let mut denied = false;
    let found = buffer.take_matching(|button| {
        let index = lookup(button)?;
        let def = library.get(index);
        let affordable = stamina >= def.stamina_cost && ki >= def.ki_cost;
        denied |= !affordable;
        affordable.then_some(index)
    });
    if found.is_none() && denied {
        fighter.denied_flash = DENIED_FLASH_FRAMES;
    }
    found
}

fn tick_meters(f: &mut Fighter) {
    let regen = match f.state {
        FighterState::Attack(_) | FighterState::HitStun(_) | FighterState::Knockout => 0.0,
        FighterState::Block { .. } | FighterState::BlockStun { .. } => STAMINA_REGEN_GUARDING,
        _ => STAMINA_REGEN,
    };
    f.stamina = (f.stamina + regen * TICK).min(MAX_STAMINA);
    f.ki = f.ki.clamp(0.0, MAX_KI);
    f.parry_window = f.parry_window.saturating_sub(1);
    f.parry_cooldown = f.parry_cooldown.saturating_sub(1);
    f.denied_flash = f.denied_flash.saturating_sub(1);
}

/// Ground decision for a fighter that is free to act.
fn act(f: &mut Fighter, intent: &Intent, buffer: &mut InputBuffer, library: &MoveLibrary) {
    let context = if intent.crouch {
        MoveContext::Crouching
    } else {
        MoveContext::Standing
    };
    let direction = f.direction_of(intent.move_x);
    if let Some(next) = take_affordable(f, buffer, library, |b| library.find(b, context, direction))
    {
        start_attack(f, next, library);
    } else if let FighterState::Parrying(_) = f.state {
        // Hold the parry pose unless the player counterattacks.
    } else if intent.jump {
        f.vel = Vec2::new(intent.move_x * JUMP_HORIZONTAL, JUMP_VELOCITY);
        f.grounded = false;
        f.state = FighterState::Airborne;
    } else if intent.block {
        f.state = FighterState::Block {
            crouching: intent.crouch,
        };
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

/// Advances one fighter's state machine by one simulation tick.
pub fn step_fighter(
    f: &mut Fighter,
    intent: &Intent,
    buffer: &mut InputBuffer,
    library: &MoveLibrary,
) {
    let previous = std::mem::discriminant(&f.state);
    tick_meters(f);
    let block_pressed = intent.block && !f.block_held;
    f.block_held = intent.block;

    match f.state {
        FighterState::Knockout => {}
        FighterState::HitStun(frames) => {
            f.state = if frames <= 1 {
                FighterState::Idle
            } else {
                FighterState::HitStun(frames - 1)
            };
        }
        FighterState::BlockStun { frames, crouching } => {
            f.state = if frames <= 1 {
                FighterState::Block { crouching }
            } else {
                FighterState::BlockStun {
                    frames: frames - 1,
                    crouching,
                }
            };
        }
        FighterState::Knockdown { frames } => {
            if f.grounded {
                let frames = if intent.jump {
                    frames.min(QUICK_RISE_FRAMES)
                } else {
                    frames
                };
                f.state = if frames <= 1 {
                    FighterState::GetUp(GETUP_FRAMES)
                } else {
                    FighterState::Knockdown { frames: frames - 1 }
                };
            }
        }
        FighterState::GetUp(frames) | FighterState::Landing(frames) => {
            f.state = match (f.state, frames <= 1) {
                (_, true) => FighterState::Idle,
                (FighterState::GetUp(_), false) => FighterState::GetUp(frames - 1),
                _ => FighterState::Landing(frames - 1),
            };
        }
        FighterState::Parrying(frames) => {
            act(f, intent, buffer, library);
            if f.state == FighterState::Parrying(frames) {
                f.state = if frames <= 1 {
                    FighterState::Idle
                } else {
                    FighterState::Parrying(frames - 1)
                };
            }
        }
        FighterState::Attack(mut attack) => {
            attack.frame += 1;
            let def = library.get(attack.move_index);
            let phase = phase_at(def, attack.frame);
            // A connected attack can be cancelled into its listed follow-ups (combo chains).
            let cancel = if attack.has_hit && phase != AttackPhase::Startup {
                let direction = f.direction_of(intent.move_x);
                take_affordable(f, buffer, library, |button| {
                    library
                        .find(button, def.context, direction)
                        .filter(|&next| library.can_cancel(attack.move_index, next))
                })
            } else {
                None
            };
            if let Some(next) = cancel {
                start_attack(f, next, library);
            } else if phase == AttackPhase::Finished {
                f.state = if f.grounded {
                    FighterState::Idle
                } else {
                    FighterState::Airborne
                };
            } else {
                if let Some(launch) = def.launch
                    && attack.frame == launch.frame
                {
                    f.vel = Vec2::new(launch.x * f.facing, launch.y);
                    f.grounded = false;
                    f.pending_landing_lag = def.landing_lag;
                }
                if f.grounded && def.travel > 0.0 {
                    let moving = matches!(phase, AttackPhase::Startup | AttackPhase::Active);
                    f.vel.x = if moving { def.travel * f.facing } else { 0.0 };
                }
                f.state = FighterState::Attack(attack);
            }
        }
        FighterState::Airborne => {
            let direction = f.direction_of(intent.move_x);
            if let Some(next) = take_affordable(f, buffer, library, |b| {
                library.find(b, MoveContext::Airborne, direction)
            }) {
                start_attack(f, next, library);
            }
        }
        _ if f.is_actionable() => act(f, intent, buffer, library),
        _ => {}
    }

    if block_pressed
        && !intent.no_parry
        && matches!(f.state, FighterState::Block { .. })
        && f.parry_cooldown == 0
    {
        f.parry_window = PARRY_WINDOW;
        f.parry_cooldown = PARRY_COOLDOWN;
    }
    if f.is_actionable() {
        f.combo_hits = 0;
    }
    if std::mem::discriminant(&f.state) != previous {
        f.anim_time = 0.0;
    }
    buffer.tick(BUFFER_FRAMES);
}

pub fn control(
    mut fighters: Query<(&mut Fighter, &Intent, &mut InputBuffer)>,
    library: Res<MoveLibrary>,
) {
    for (mut f, intent, mut buffer) in &mut fighters {
        step_fighter(&mut f, intent, &mut buffer, &library);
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
            FighterState::HitStun(_)
                | FighterState::BlockStun { .. }
                | FighterState::Knockout
                | FighterState::Knockdown { .. }
                | FighterState::GetUp(_)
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
                // Landing ends jumps and any unfinished air attack; leaping techniques add recovery.
                if matches!(f.state, FighterState::Airborne | FighterState::Attack(_)) {
                    let lag = std::mem::take(&mut f.pending_landing_lag);
                    f.state = if lag > 0 {
                        FighterState::Landing(lag)
                    } else {
                        FighterState::Idle
                    };
                    f.vel.x = 0.0;
                    f.anim_time = 0.0;
                }
                f.pending_landing_lag = 0;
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
    commands.spawn((
        FighterBundle::new(Side::P1),
        PlayerControlled,
        DespawnOnExit(AppState::Fight),
    ));
    commands.spawn((
        FighterBundle::new(Side::P2),
        AiBrain::default(),
        DespawnOnExit(AppState::Fight),
    ));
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

    fn library() -> MoveLibrary {
        MoveLibrary::from_ron(include_str!("../../assets/data/moves.ron")).unwrap()
    }

    fn step(f: &mut Fighter, intent: Intent, buffer: &mut InputBuffer, lib: &MoveLibrary) {
        step_fighter(f, &intent, buffer, lib);
    }

    #[test]
    fn exhausted_fighter_cannot_attack() {
        let lib = library();
        let mut f = Fighter::new(Side::P1);
        let mut buffer = InputBuffer::default();
        f.stamina = 2.0;
        buffer.push(AttackButton::HeavyKick);
        step(&mut f, Intent::default(), &mut buffer, &lib);
        assert!(!matches!(f.state, FighterState::Attack(_)));
        assert!(f.denied_flash > 0);
        f.stamina = 50.0;
        buffer.push(AttackButton::HeavyKick);
        step(&mut f, Intent::default(), &mut buffer, &lib);
        assert!(matches!(f.state, FighterState::Attack(_)));
        assert!(f.stamina < 50.0);
    }

    #[test]
    fn specials_need_and_spend_ki() {
        let lib = library();
        let mut f = Fighter::new(Side::P1);
        let mut buffer = InputBuffer::default();
        buffer.push(AttackButton::Special);
        step(&mut f, Intent::default(), &mut buffer, &lib);
        assert!(!matches!(f.state, FighterState::Attack(_)));
        f.ki = 30.0;
        buffer.push(AttackButton::Special);
        step(&mut f, Intent::default(), &mut buffer, &lib);
        let FighterState::Attack(attack) = f.state else {
            panic!("special did not start")
        };
        assert_eq!(lib.get(attack.move_index).id, "iron_side_kick");
        assert!((f.ki - 5.0).abs() < 0.01);
    }

    #[test]
    fn directional_kick_uses_facing() {
        let lib = library();
        let mut f = Fighter::new(Side::P2); // faces left
        let mut buffer = InputBuffer::default();
        buffer.push(AttackButton::LightKick);
        step(
            &mut f,
            Intent {
                move_x: -1.0,
                ..default()
            },
            &mut buffer,
            &lib,
        );
        let FighterState::Attack(attack) = f.state else {
            panic!("no attack")
        };
        assert_eq!(lib.get(attack.move_index).id, "axe_kick");
    }

    #[test]
    fn fresh_block_press_opens_parry_window_with_cooldown() {
        let lib = library();
        let mut f = Fighter::new(Side::P1);
        let mut buffer = InputBuffer::default();
        let block = Intent {
            block: true,
            ..default()
        };
        step(&mut f, block, &mut buffer, &lib);
        assert_eq!(f.parry_window, PARRY_WINDOW);
        // Holding block does not reopen it, and re-pressing too soon is refused.
        for _ in 0..PARRY_WINDOW {
            step(&mut f, block, &mut buffer, &lib);
        }
        assert_eq!(f.parry_window, 0);
        step(&mut f, Intent::default(), &mut buffer, &lib);
        step(&mut f, block, &mut buffer, &lib);
        assert_eq!(f.parry_window, 0);
        for _ in 0..PARRY_COOLDOWN {
            step(&mut f, Intent::default(), &mut buffer, &lib);
        }
        step(&mut f, block, &mut buffer, &lib);
        assert_eq!(f.parry_window, PARRY_WINDOW);
    }

    #[test]
    fn knockdown_recovers_through_getup_and_quick_rise_is_faster() {
        let lib = library();
        let mut buffer = InputBuffer::default();
        let ticks_to_idle = |jump: bool, buffer: &mut InputBuffer| {
            let mut f = Fighter::new(Side::P1);
            f.state = FighterState::Knockdown {
                frames: DOWN_FRAMES,
            };
            let mut ticks = 0;
            while f.state != FighterState::Idle {
                assert!(f.is_invulnerable());
                step(&mut f, Intent { jump, ..default() }, buffer, &lib);
                ticks += 1;
                assert!(ticks < 200, "stuck in {:?}", f.state);
            }
            ticks
        };
        let normal = ticks_to_idle(false, &mut buffer);
        let quick = ticks_to_idle(true, &mut buffer);
        assert_eq!(normal, DOWN_FRAMES + GETUP_FRAMES);
        assert!(quick < normal);
    }

    #[test]
    fn stamina_regenerates_when_not_attacking() {
        let lib = library();
        let mut f = Fighter::new(Side::P1);
        let mut buffer = InputBuffer::default();
        f.stamina = 10.0;
        for _ in 0..60 {
            step(&mut f, Intent::default(), &mut buffer, &lib);
        }
        assert!((f.stamina - (10.0 + STAMINA_REGEN)).abs() < 0.1);
    }

    #[test]
    fn ki_survives_round_reset_but_not_match_reset() {
        let mut f = Fighter::new(Side::P1);
        f.ki = 60.0;
        f.health = 10.0;
        f.reset(true);
        assert_eq!((f.ki, f.health), (60.0, MAX_HEALTH));
        f.reset(false);
        assert_eq!(f.ki, 0.0);
    }
}
