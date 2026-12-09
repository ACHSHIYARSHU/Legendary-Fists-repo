//! CPU opponent: a small state machine that reads distance, health and the opponent's actions.

use bevy::prelude::*;

use crate::combat::BODY_HALF_WIDTH;
use crate::fighters::{Fighter, FighterState, Intent};
use crate::input::InputBuffer;
use crate::moves::{HitLevel, MoveContext, MoveLibrary};

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
}

#[derive(Debug, Clone, Copy)]
pub struct AiParams {
    /// Ticks before the AI reacts to an incoming attack.
    pub reaction_frames: u32,
    /// Chance to block an attack it has noticed.
    pub block_chance: f32,
    /// Chance to choose offensive options when deciding.
    pub aggression: f32,
    /// Base ticks between decisions.
    pub think_frames: u32,
}

impl Difficulty {
    pub fn params(self) -> AiParams {
        match self {
            Difficulty::Easy => AiParams { reaction_frames: 22, block_chance: 0.25, aggression: 0.35, think_frames: 30 },
            Difficulty::Normal => AiParams { reaction_frames: 12, block_chance: 0.5, aggression: 0.55, think_frames: 20 },
            Difficulty::Hard => AiParams { reaction_frames: 6, block_chance: 0.8, aggression: 0.7, think_frames: 12 },
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Normal => "Normal",
            Difficulty::Hard => "Hard",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Difficulty::Easy => Difficulty::Normal,
            Difficulty::Normal => Difficulty::Hard,
            Difficulty::Hard => Difficulty::Easy,
        }
    }

    pub fn previous(self) -> Self {
        match self {
            Difficulty::Easy => Difficulty::Hard,
            Difficulty::Normal => Difficulty::Easy,
            Difficulty::Hard => Difficulty::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiState {
    Idle,
    Approach,
    Retreat,
    Attack,
    JumpIn,
    Block,
    Recover,
}

/// Small deterministic xorshift generator so the AI needs no external RNG crate.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next_f32(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.next_f32() * n as f32) as usize).min(n.saturating_sub(1))
    }
}

#[derive(Debug, Clone, Copy)]
struct WatchedAttack {
    reaction_left: u32,
    will_block: bool,
}

#[derive(Component, Debug, Clone)]
pub struct AiBrain {
    pub state: AiState,
    timer: u32,
    rng: Rng,
    watched: Option<WatchedAttack>,
    last_move: Option<usize>,
    /// Ticks to keep crouch held so a buffered crouching attack comes out.
    hold_crouch: u32,
    /// Ticks until a queued air attack is pressed during a jump-in.
    air_attack_in: Option<u32>,
}

impl Default for AiBrain {
    fn default() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self::with_seed(seed)
    }
}

impl AiBrain {
    pub fn with_seed(seed: u64) -> Self {
        Self {
            state: AiState::Idle,
            timer: 30,
            rng: Rng::new(seed),
            watched: None,
            last_move: None,
            hold_crouch: 0,
            air_attack_in: None,
        }
    }

    pub fn reset(&mut self) {
        self.state = AiState::Idle;
        self.timer = 30;
        self.watched = None;
        self.hold_crouch = 0;
        self.air_attack_in = None;
    }

    /// Picks a ground technique that can reach the opponent, avoiding repeating the last one.
    fn choose_attack(&mut self, library: &MoveLibrary, distance: f32) -> Option<usize> {
        let candidates: Vec<usize> = library
            .iter()
            .enumerate()
            .filter(|(_, m)| m.context != MoveContext::Airborne)
            .filter(|(_, m)| m.reach + BODY_HALF_WIDTH >= distance - 5.0)
            // Don't waste slow long-range kicks at point-blank range.
            .filter(|(_, m)| distance > 70.0 || m.reach < 130.0)
            .map(|(i, _)| i)
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let mut pick = candidates[self.rng.below(candidates.len())];
        if Some(pick) == self.last_move && candidates.len() > 1 {
            pick = candidates[self.rng.below(candidates.len())];
        }
        self.last_move = Some(pick);
        Some(pick)
    }

    /// Core decision step. Returns the intent for this tick and may queue an attack press.
    pub fn think(
        &mut self,
        me: &Fighter,
        opponent: &Fighter,
        library: &MoveLibrary,
        params: AiParams,
        buffer: &mut InputBuffer,
    ) -> Intent {
        let distance = (opponent.pos.x - me.pos.x).abs();
        let toward = (opponent.pos.x - me.pos.x).signum();
        let mut intent = Intent::default();

        // Notice new opponent attacks and decide (once per attack) whether to block it.
        let incoming = match opponent.state {
            FighterState::Attack(a) if !a.has_hit => Some(library.get(a.move_index)),
            _ => None,
        };
        match (incoming, self.watched) {
            (Some(_), None) => {
                self.watched = Some(WatchedAttack {
                    reaction_left: params.reaction_frames,
                    will_block: self.rng.next_f32() < params.block_chance,
                });
            }
            (None, Some(_)) => self.watched = None,
            _ => {}
        }

        if matches!(me.state, FighterState::BlockStun { crouching, .. } if crouching) {
            return Intent { block: true, crouch: true, ..default() };
        }
        if matches!(me.state, FighterState::BlockStun { .. }) {
            return Intent { block: true, ..default() };
        }

        if let FighterState::Airborne = me.state
            && let Some(delay) = self.air_attack_in.as_mut()
        {
            if *delay == 0 {
                let air_buttons: Vec<_> = library
                    .iter()
                    .filter(|m| m.context == MoveContext::Airborne)
                    .map(|m| m.button)
                    .collect();
                if !air_buttons.is_empty() {
                    buffer.push(air_buttons[self.rng.below(air_buttons.len())]);
                }
                self.air_attack_in = None;
            } else {
                *delay -= 1;
            }
        }

        if !me.is_actionable() {
            self.state = AiState::Recover;
            return intent;
        }

        if let (Some(def), Some(watch)) = (incoming, self.watched.as_mut())
            && watch.will_block
            && distance < def.reach + BODY_HALF_WIDTH + 60.0
        {
            if watch.reaction_left > 0 {
                watch.reaction_left -= 1;
            } else {
                self.state = AiState::Block;
                self.timer = 6;
                return Intent { block: true, crouch: def.hit_level == HitLevel::Low, ..default() };
            }
        }

        if self.hold_crouch > 0 {
            self.hold_crouch -= 1;
            intent.crouch = true;
            return intent;
        }

        self.timer = self.timer.saturating_sub(1);
        if self.timer == 0 || self.state == AiState::Recover {
            self.decide(me, opponent, distance, params);
        }

        match self.state {
            AiState::Idle | AiState::Recover => {}
            AiState::Approach => {
                intent.move_x = toward;
                if distance < 110.0 {
                    self.state = AiState::Idle;
                }
            }
            AiState::Retreat => intent.move_x = -toward,
            AiState::Block => intent.block = true,
            AiState::JumpIn => {
                intent.jump = true;
                intent.move_x = toward;
                self.air_attack_in = Some(10 + self.rng.below(8) as u32);
                self.state = AiState::Idle;
            }
            AiState::Attack => {
                match self.choose_attack(library, distance) {
                    Some(index) => {
                        let def = library.get(index);
                        buffer.push(def.button);
                        if def.context == MoveContext::Crouching {
                            self.hold_crouch = 2;
                            intent.crouch = true;
                        }
                        self.state = AiState::Idle;
                    }
                    None => {
                        self.state = AiState::Approach;
                        intent.move_x = toward;
                    }
                }
            }
        }
        intent
    }

    fn decide(&mut self, me: &Fighter, opponent: &Fighter, distance: f32, params: AiParams) {
        let roll = self.rng.next_f32();
        // A fighter that is losing badly plays more cautiously.
        let caution = if me.health < opponent.health - 30.0 { 0.15 } else { 0.0 };
        let aggression = (params.aggression - caution).max(0.1);
        self.state = if distance > 260.0 {
            if roll < aggression * 0.15 {
                AiState::JumpIn
            } else if roll < aggression + 0.2 {
                AiState::Approach
            } else {
                AiState::Idle
            }
        } else if distance > 150.0 {
            if roll < aggression * 0.5 {
                AiState::Attack
            } else if roll < aggression * 0.65 && distance > 200.0 {
                AiState::JumpIn
            } else if roll < aggression {
                AiState::Approach
            } else if roll < aggression + 0.15 {
                AiState::Retreat
            } else {
                AiState::Idle
            }
        } else if roll < aggression {
            AiState::Attack
        } else if roll < aggression + 0.2 {
            AiState::Retreat
        } else if roll < aggression + 0.3 {
            AiState::Block
        } else {
            AiState::Idle
        };
        self.timer = params.think_frames + self.rng.below(params.think_frames as usize) as u32;
    }
}

pub fn ai_intent(
    mut ai: Query<(&Fighter, &mut Intent, &mut InputBuffer, &mut AiBrain)>,
    opponents: Query<&Fighter, Without<AiBrain>>,
    library: Res<MoveLibrary>,
    difficulty: Res<Difficulty>,
) {
    let Ok(opponent) = opponents.single() else { return };
    for (me, mut intent, mut buffer, mut brain) in &mut ai {
        *intent = brain.think(me, opponent, &library, difficulty.params(), &mut buffer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fighters::{ActiveAttack, Side};

    fn library() -> MoveLibrary {
        MoveLibrary::from_ron(include_str!("../../assets/data/moves.ron")).unwrap()
    }

    #[test]
    fn rng_stays_in_unit_range() {
        let mut rng = Rng::new(42);
        for _ in 0..1000 {
            let v = rng.next_f32();
            assert!((0.0..1.0).contains(&v));
        }
    }

    #[test]
    fn hard_ai_blocks_an_incoming_attack_after_reacting() {
        let lib = library();
        let mut brain = AiBrain::with_seed(7);
        let params = AiParams { block_chance: 1.0, ..Difficulty::Hard.params() };
        let mut me = Fighter::new(Side::P2);
        me.pos.x = 80.0;
        let mut opponent = Fighter::new(Side::P1);
        opponent.pos.x = 0.0;
        opponent.state = FighterState::Attack(ActiveAttack {
            move_index: lib.index_of("front_kick").unwrap(),
            frame: 0,
            has_hit: false,
        });
        let mut buffer = InputBuffer::default();
        let mut blocked = false;
        for _ in 0..=params.reaction_frames + 1 {
            let intent = brain.think(&me, &opponent, &lib, params, &mut buffer);
            blocked |= intent.block;
        }
        assert!(blocked);
    }

    #[test]
    fn ai_uses_varied_techniques() {
        let lib = library();
        let mut brain = AiBrain::with_seed(99);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            if let Some(i) = brain.choose_attack(&lib, 100.0) {
                seen.insert(i);
            }
        }
        assert!(seen.len() >= 4, "only used {} techniques", seen.len());
    }

    #[test]
    fn ai_only_picks_attacks_that_can_reach() {
        let lib = library();
        let mut brain = AiBrain::with_seed(3);
        for _ in 0..100 {
            if let Some(i) = brain.choose_attack(&lib, 180.0) {
                assert!(lib.get(i).reach + BODY_HALF_WIDTH >= 175.0);
            }
        }
        assert!(brain.choose_attack(&lib, 500.0).is_none());
    }
}
