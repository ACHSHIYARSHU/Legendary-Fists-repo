//! CPU opponent: a small state machine that reads distance, health and the opponent's actions.

use bevy::prelude::*;

use crate::combat::{AttackPhase, BODY_HALF_WIDTH, phase_at};
use crate::fighters::{Fighter, FighterState, Intent};
use crate::input::InputBuffer;
use crate::moves::{Direction, HitLevel, MoveContext, MoveDef, MoveLibrary};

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
    /// Chance to parry (time a fresh block press) instead of holding block early.
    pub parry_chance: f32,
    /// Chance to punish a whiffed attack, a landing, or a parried opponent.
    pub punish_chance: f32,
    /// Chance to answer a jump-in with an anti-air attack.
    pub anti_air_chance: f32,
    /// Chance to spend Ki on a special technique when choosing an attack.
    pub special_chance: f32,
    /// Quick-rises from knockdowns.
    pub quick_rise: bool,
}

impl Difficulty {
    pub fn params(self) -> AiParams {
        match self {
            Difficulty::Easy => AiParams {
                reaction_frames: 22,
                block_chance: 0.25,
                aggression: 0.35,
                think_frames: 30,
                parry_chance: 0.0,
                punish_chance: 0.2,
                anti_air_chance: 0.1,
                special_chance: 0.25,
                quick_rise: false,
            },
            Difficulty::Normal => AiParams {
                reaction_frames: 12,
                block_chance: 0.5,
                aggression: 0.55,
                think_frames: 20,
                parry_chance: 0.12,
                punish_chance: 0.5,
                anti_air_chance: 0.35,
                special_chance: 0.5,
                quick_rise: false,
            },
            Difficulty::Hard => AiParams {
                reaction_frames: 6,
                block_chance: 0.8,
                aggression: 0.7,
                think_frames: 12,
                parry_chance: 0.35,
                punish_chance: 0.85,
                anti_air_chance: 0.7,
                special_chance: 0.8,
                quick_rise: true,
            },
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

    pub fn chance(&mut self, p: f32) -> bool {
        self.next_f32() < p
    }
}

/// What the AI has learned about the opponent's habits this match.
#[derive(Debug, Clone, Default)]
pub struct PlayerProfile {
    /// Opponent attacks seen, by hit level (high, mid, low).
    pub attacks_by_level: [u32; 3],
    pub jumps: u32,
    /// The AI's attacks that the opponent blocked / that hit.
    pub blocked: u32,
    pub got_hit: u32,
}

impl PlayerProfile {
    /// Share of the AI's connecting attacks that were blocked (0.5 with no data).
    pub fn block_rate(&self) -> f32 {
        let total = self.blocked + self.got_hit;
        if total < 4 {
            0.5
        } else {
            self.blocked as f32 / total as f32
        }
    }

    /// Share of the opponent's actions that were jumps.
    pub fn jump_rate(&self) -> f32 {
        let attacks: u32 = self.attacks_by_level.iter().sum();
        let total = attacks + self.jumps;
        if total < 4 {
            0.2
        } else {
            self.jumps as f32 / total as f32
        }
    }

    /// The opponent mostly attacks low, so the AI should favour crouching guard.
    pub fn favours_low(&self) -> bool {
        let [high, mid, low] = self.attacks_by_level;
        low >= 3 && low > high + mid
    }
}

#[derive(Debug, Clone, Copy)]
struct WatchedAttack {
    reaction_left: u32,
    will_block: bool,
    parry: bool,
}

/// Classification of the opponent's state, used to notice transitions once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    Neutral,
    Attacking,
    Airborne,
    Blocking,
    Hurt,
}

fn classify(f: &Fighter) -> Seen {
    match f.state {
        FighterState::Attack(_) => Seen::Attacking,
        FighterState::Airborne => Seen::Airborne,
        FighterState::BlockStun { .. } => Seen::Blocking,
        FighterState::HitStun(_) | FighterState::Knockdown { .. } => Seen::Hurt,
        _ => Seen::Neutral,
    }
}

/// The opponent cannot defend right now: a whiffed attack's recovery, a landing, or a stagger.
fn is_punishable(opponent: &Fighter, library: &MoveLibrary) -> bool {
    match opponent.state {
        FighterState::Attack(a) => {
            !a.has_hit
                && phase_at(library.get(a.move_index), a.frame) == AttackPhase::Recovery
                && opponent.grounded
        }
        FighterState::Landing(_) => true,
        _ => false,
    }
}

#[derive(Component, Debug, Clone)]
pub struct AiBrain {
    pub state: AiState,
    timer: u32,
    rng: Rng,
    watched: Option<WatchedAttack>,
    last_move: Option<usize>,
    /// Ticks to keep holding `hold_intent` so a buffered directional/crouching attack comes out.
    hold: u32,
    hold_intent: Intent,
    /// Ticks until a queued air attack is pressed during a jump-in.
    air_attack_in: Option<u32>,
    /// Roll made once per opportunity (punish window or opponent jump).
    opportunity: Option<bool>,
    seen: Seen,
    pub profile: PlayerProfile,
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
            hold: 0,
            hold_intent: Intent::default(),
            air_attack_in: None,
            opportunity: None,
            seen: Seen::Neutral,
            profile: PlayerProfile::default(),
        }
    }

    /// Resets per-round state; the learned profile is kept for the whole match.
    pub fn reset(&mut self) {
        self.state = AiState::Idle;
        self.timer = 30;
        self.watched = None;
        self.hold = 0;
        self.air_attack_in = None;
        self.opportunity = None;
        self.seen = Seen::Neutral;
    }

    /// Picks an affordable technique that can reach the opponent, avoiding repeating the last one.
    /// Against an opponent who blocks a lot, low attacks and the overhead axe kick are favoured.
    fn choose_attack(
        &mut self,
        library: &MoveLibrary,
        me: &Fighter,
        distance: f32,
        allow_special: bool,
    ) -> Option<usize> {
        let reachable = |m: &MoveDef| {
            m.context != MoveContext::Airborne
                && m.reach + BODY_HALF_WIDTH >= distance - 5.0
                // Don't waste slow long-range kicks at point-blank range.
                && (distance > 70.0 || m.reach < 130.0)
                && me.stamina >= m.stamina_cost
                && me.ki >= m.ki_cost
        };
        let candidates: Vec<usize> = library
            .iter()
            .enumerate()
            .filter(|(_, m)| reachable(m) && m.is_special() == allow_special)
            .map(|(i, _)| i)
            .collect();
        if candidates.is_empty() {
            return if allow_special {
                self.choose_attack(library, me, distance, false)
            } else {
                None
            };
        }
        let mixups: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|&i| {
                let m = library.get(i);
                m.hit_level == HitLevel::Low
                    || (m.hit_level == HitLevel::High && m.hitbox_height > 80.0)
            })
            .collect();
        let pool = if !mixups.is_empty() && self.rng.chance(self.profile.block_rate() - 0.3) {
            mixups
        } else {
            candidates
        };
        let mut pick = pool[self.rng.below(pool.len())];
        if Some(pick) == self.last_move && pool.len() > 1 {
            pick = pool[self.rng.below(pool.len())];
        }
        self.last_move = Some(pick);
        Some(pick)
    }

    /// Queues the button press and holds the direction/crouch the move needs.
    fn perform(&mut self, def: &MoveDef, me: &Fighter, buffer: &mut InputBuffer) -> Intent {
        buffer.push(def.button);
        let intent = Intent {
            crouch: def.context == MoveContext::Crouching,
            move_x: match def.direction {
                Direction::Neutral => 0.0,
                Direction::Forward => me.facing,
                Direction::Back => -me.facing,
            },
            ..default()
        };
        self.hold = 2;
        self.hold_intent = intent;
        self.state = AiState::Idle;
        intent
    }

    fn observe(&mut self, opponent: &Fighter, library: &MoveLibrary) {
        let seen = classify(opponent);
        if seen != self.seen {
            match seen {
                Seen::Attacking => {
                    if let FighterState::Attack(a) = opponent.state {
                        let level = match library.get(a.move_index).hit_level {
                            HitLevel::High => 0,
                            HitLevel::Mid => 1,
                            HitLevel::Low => 2,
                        };
                        self.profile.attacks_by_level[level] += 1;
                    }
                }
                Seen::Airborne => self.profile.jumps += 1,
                Seen::Blocking => self.profile.blocked += 1,
                Seen::Hurt => self.profile.got_hit += 1,
                Seen::Neutral => {}
            }
            self.seen = seen;
        }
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
        self.observe(opponent, library);

        // Notice new opponent attacks and decide (once per attack) whether to block or parry it.
        let incoming = match opponent.state {
            FighterState::Attack(a)
                if !a.has_hit
                    && phase_at(library.get(a.move_index), a.frame) != AttackPhase::Recovery =>
            {
                Some((library.get(a.move_index), a.frame))
            }
            _ => None,
        };
        match (incoming, self.watched) {
            (Some(_), None) => {
                let will_block = self.rng.chance(params.block_chance);
                self.watched = Some(WatchedAttack {
                    reaction_left: params.reaction_frames,
                    will_block,
                    parry: will_block && self.rng.chance(params.parry_chance),
                });
            }
            (None, Some(_)) => self.watched = None,
            _ => {}
        }

        match me.state {
            FighterState::BlockStun { crouching, .. } => {
                return Intent {
                    block: true,
                    crouch: crouching,
                    no_parry: true,
                    ..default()
                };
            }
            FighterState::Knockdown { .. } => {
                return Intent {
                    jump: params.quick_rise,
                    ..default()
                };
            }
            _ => {}
        }

        if let FighterState::Airborne = me.state
            && let Some(delay) = self.air_attack_in.as_mut()
        {
            if *delay == 0 {
                let air_buttons: Vec<_> = library
                    .iter()
                    .filter(|m| m.context == MoveContext::Airborne && me.stamina >= m.stamina_cost)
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

        if let (Some((def, frame)), Some(watch)) = (incoming, self.watched.as_mut())
            && watch.will_block
            && distance < def.reach + BODY_HALF_WIDTH + 60.0
        {
            let crouch = def.hit_level == HitLevel::Low;
            if watch.parry {
                // Press block fresh just before the attack becomes active, opening the parry window.
                if frame + 3 >= def.startup {
                    self.state = AiState::Block;
                    self.timer = 6;
                    return Intent {
                        block: true,
                        crouch,
                        ..default()
                    };
                }
                return Intent {
                    crouch,
                    ..default()
                };
            }
            if watch.reaction_left > 0 {
                watch.reaction_left -= 1;
            } else {
                self.state = AiState::Block;
                self.timer = 6;
                return Intent {
                    block: true,
                    crouch,
                    no_parry: true,
                    ..default()
                };
            }
        }

        if self.hold > 0 {
            self.hold -= 1;
            return self.hold_intent;
        }

        // Don't attack a fighter who is down; wait at mid range for them to stand.
        if opponent.is_invulnerable() {
            self.opportunity = None;
            if distance > 190.0 {
                intent.move_x = toward;
            } else if distance < 130.0 {
                intent.move_x = -toward;
            }
            return intent;
        }

        // Punish whiffs, landings and parried attackers.
        let parried_them = matches!(me.state, FighterState::Parrying(_));
        if parried_them || is_punishable(opponent, library) {
            let take = *self
                .opportunity
                .get_or_insert_with(|| parried_them || self.rng.chance(params.punish_chance));
            if take && let Some(index) = self.choose_attack(library, me, distance, me.ki >= 25.0) {
                self.opportunity = None;
                return self.perform(library.get(index), me, buffer);
            }
        } else if opponent.state == FighterState::Airborne
            && (opponent.vel.x == 0.0 || opponent.vel.x.signum() == -toward)
            && distance < 200.0
            && opponent.vel.y < 150.0
        {
            // Anti-air: more likely against an opponent who jumps a lot.
            let chance = (params.anti_air_chance + self.profile.jump_rate() * 0.5).min(0.95);
            let take = *self
                .opportunity
                .get_or_insert_with(|| self.rng.chance(chance));
            if take {
                self.opportunity = None;
                if let Some(index) = library.find(
                    crate::moves::AttackButton::HeavyPunch,
                    MoveContext::Crouching,
                    Direction::Neutral,
                ) && me.stamina >= library.get(index).stamina_cost
                {
                    return self.perform(library.get(index), me, buffer);
                }
            }
        } else {
            self.opportunity = None;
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
            AiState::Block => {
                intent.block = true;
                intent.no_parry = true;
                intent.crouch = self.profile.favours_low();
            }
            AiState::JumpIn => {
                intent.jump = true;
                intent.move_x = toward;
                self.air_attack_in = Some(10 + self.rng.below(8) as u32);
                self.state = AiState::Idle;
            }
            AiState::Attack => {
                let special = self.rng.chance(params.special_chance);
                match self.choose_attack(library, me, distance, special) {
                    Some(index) => return self.perform(library.get(index), me, buffer),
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
        // A fighter that is losing badly or is out of breath plays more cautiously;
        // an exhausted opponent invites pressure.
        let mut caution = if me.health < opponent.health - 30.0 {
            0.15
        } else {
            0.0
        };
        if me.stamina < 25.0 {
            caution += 0.3;
        }
        let pressure = if opponent.stamina < 25.0 { 0.2 } else { 0.0 };
        let aggression = (params.aggression - caution + pressure).clamp(0.1, 0.95);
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
    let Ok(opponent) = opponents.single() else {
        return;
    };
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

    fn attack(lib: &MoveLibrary, id: &str, frame: u32) -> FighterState {
        FighterState::Attack(ActiveAttack {
            move_index: lib.index_of(id).unwrap(),
            frame,
            ..default()
        })
    }

    fn pair(distance: f32) -> (Fighter, Fighter) {
        let mut me = Fighter::new(Side::P2);
        me.pos.x = distance;
        let mut opponent = Fighter::new(Side::P1);
        opponent.pos.x = 0.0;
        (me, opponent)
    }

    fn pressed(buffer: &mut InputBuffer) -> Vec<crate::moves::AttackButton> {
        let mut out = vec![];
        while let Some(b) = buffer.take_matching(Some) {
            out.push(b);
        }
        out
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
        let params = AiParams {
            block_chance: 1.0,
            parry_chance: 0.0,
            ..Difficulty::Hard.params()
        };
        let (me, mut opponent) = pair(80.0);
        opponent.state = attack(&lib, "front_kick", 0);
        let mut buffer = InputBuffer::default();
        let mut blocked = false;
        for _ in 0..=params.reaction_frames + 1 {
            let intent = brain.think(&me, &opponent, &lib, params, &mut buffer);
            blocked |= intent.block;
        }
        assert!(blocked);
    }

    #[test]
    fn parrying_ai_presses_block_fresh_just_before_the_hit() {
        let lib = library();
        let mut brain = AiBrain::with_seed(11);
        let params = AiParams {
            block_chance: 1.0,
            parry_chance: 1.0,
            ..Difficulty::Hard.params()
        };
        let (me, mut opponent) = pair(90.0);
        let def = lib.get(lib.index_of("roundhouse_kick").unwrap());
        let mut buffer = InputBuffer::default();
        let mut first_block = None;
        for frame in 0..def.startup {
            opponent.state = attack(&lib, "roundhouse_kick", frame);
            if brain.think(&me, &opponent, &lib, params, &mut buffer).block && first_block.is_none()
            {
                first_block = Some(frame);
            }
        }
        let first = first_block.expect("never blocked");
        assert!(
            first + crate::fighters::PARRY_WINDOW > def.startup,
            "pressed too early at frame {first}"
        );
    }

    #[test]
    fn ai_punishes_a_whiffed_attack() {
        let lib = library();
        let mut brain = AiBrain::with_seed(5);
        let params = AiParams {
            punish_chance: 1.0,
            ..Difficulty::Hard.params()
        };
        let (me, mut opponent) = pair(110.0);
        let def = lib.get(lib.index_of("roundhouse_kick").unwrap());
        opponent.state = attack(&lib, "roundhouse_kick", def.startup + def.active + 2);
        let mut buffer = InputBuffer::default();
        brain.think(&me, &opponent, &lib, params, &mut buffer);
        assert!(!pressed(&mut buffer).is_empty());
    }

    #[test]
    fn ai_spends_ki_on_specials() {
        let lib = library();
        let mut brain = AiBrain::with_seed(21);
        let params = AiParams {
            aggression: 0.95,
            special_chance: 1.0,
            ..Difficulty::Hard.params()
        };
        let (mut me, opponent) = pair(140.0);
        me.ki = 100.0;
        let mut buffer = InputBuffer::default();
        let mut presses = vec![];
        for _ in 0..300 {
            brain.think(&me, &opponent, &lib, params, &mut buffer);
            presses.extend(pressed(&mut buffer));
        }
        assert!(presses.contains(&crate::moves::AttackButton::Special));
        // Without Ki it never tries one.
        me.ki = 0.0;
        let mut brain = AiBrain::with_seed(21);
        for _ in 0..300 {
            brain.think(&me, &opponent, &lib, params, &mut buffer);
            assert!(!pressed(&mut buffer).contains(&crate::moves::AttackButton::Special));
        }
    }

    #[test]
    fn ai_waits_while_the_opponent_is_down() {
        let lib = library();
        let mut brain = AiBrain::with_seed(8);
        let params = AiParams {
            aggression: 0.95,
            ..Difficulty::Hard.params()
        };
        let (me, mut opponent) = pair(100.0);
        opponent.state = FighterState::Knockdown { frames: 30 };
        let mut buffer = InputBuffer::default();
        for _ in 0..120 {
            brain.think(&me, &opponent, &lib, params, &mut buffer);
        }
        assert!(pressed(&mut buffer).is_empty());
    }

    #[test]
    fn ai_mixes_up_an_opponent_who_blocks_everything() {
        let lib = library();
        let (me, _) = pair(120.0);
        let count_mixups = |profile: PlayerProfile| {
            let mut brain = AiBrain::with_seed(17);
            brain.profile = profile;
            (0..400)
                .filter_map(|_| brain.choose_attack(&lib, &me, 120.0, false))
                .filter(|&i| {
                    let m = lib.get(i);
                    m.hit_level == HitLevel::Low || m.hitbox_height > 80.0
                })
                .count()
        };
        let turtle = PlayerProfile {
            blocked: 20,
            got_hit: 1,
            ..default()
        };
        let open = PlayerProfile {
            blocked: 1,
            got_hit: 20,
            ..default()
        };
        assert!(count_mixups(turtle) > count_mixups(open) + 60);
    }

    #[test]
    fn ai_uses_varied_techniques() {
        let lib = library();
        let (me, _) = pair(100.0);
        let mut brain = AiBrain::with_seed(99);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            if let Some(i) = brain.choose_attack(&lib, &me, 100.0, false) {
                seen.insert(i);
            }
        }
        assert!(seen.len() >= 6, "only used {} techniques", seen.len());
    }

    #[test]
    fn ai_only_picks_attacks_that_can_reach() {
        let lib = library();
        let (me, _) = pair(180.0);
        let mut brain = AiBrain::with_seed(3);
        for _ in 0..100 {
            if let Some(i) = brain.choose_attack(&lib, &me, 180.0, false) {
                assert!(lib.get(i).reach + BODY_HALF_WIDTH >= 175.0);
            }
        }
        assert!(brain.choose_attack(&lib, &me, 500.0, false).is_none());
    }
}
