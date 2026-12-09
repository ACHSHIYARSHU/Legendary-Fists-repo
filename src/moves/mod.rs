//! Data-driven move definitions loaded from `assets/data/moves.ron`.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use serde::Deserialize;

const MOVES_RELATIVE_PATH: &str = "assets/data/moves.ron";
/// Compiled-in copy of the move data, used when the file on disk is missing or invalid.
const EMBEDDED_MOVES: &str = include_str!("../../assets/data/moves.ron");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum AttackButton {
    LightPunch,
    HeavyPunch,
    LightKick,
    HeavyKick,
    /// Ki-powered special technique (E).
    Special,
}

/// Direction held with the attack button, relative to the way the fighter faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub enum Direction {
    #[default]
    Neutral,
    Forward,
    Back,
}

impl Direction {
    /// `move_x` is the world-space horizontal input, `facing` is +1 (right) or -1 (left).
    pub fn from_input(move_x: f32, facing: f32) -> Self {
        if move_x == 0.0 {
            Direction::Neutral
        } else if move_x.signum() == facing.signum() {
            Direction::Forward
        } else {
            Direction::Back
        }
    }
}

/// Leaping techniques launch the fighter on `frame` with velocity (x forward, y up).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Launch {
    pub frame: u32,
    pub x: f32,
    pub y: f32,
}

fn one() -> u32 {
    1
}

/// The fighter posture a move is performed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum MoveContext {
    Standing,
    Crouching,
    Airborne,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum HitLevel {
    High,
    Mid,
    Low,
}

/// Which limb delivers the technique; drives the procedural animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Limb {
    LeadHand,
    RearHand,
    LeadFoot,
    RearFoot,
}

impl Limb {
    pub fn is_kick(self) -> bool {
        matches!(self, Limb::LeadFoot | Limb::RearFoot)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct MoveDef {
    pub id: String,
    pub name: String,
    /// Romanized Korean term, when the school's terminology defines one.
    #[serde(default)]
    pub korean: Option<String>,
    /// Hangul spelling; rendering it needs a Korean font (planned with the terminology milestone).
    #[serde(default)]
    #[allow(dead_code)]
    pub hangul: Option<String>,
    pub button: AttackButton,
    pub context: MoveContext,
    #[serde(default)]
    pub direction: Direction,
    /// Body posture while performing the move; defaults to `context`.
    #[serde(default)]
    pub pose: Option<MoveContext>,
    pub limb: Limb,
    pub hit_level: HitLevel,
    pub damage: f32,
    pub reach: f32,
    pub hitbox_width: f32,
    pub hitbox_height: f32,
    pub hitbox_y: f32,
    pub startup: u32,
    pub active: u32,
    pub recovery: u32,
    pub hit_stun: u32,
    pub block_stun: u32,
    pub knockback: f32,
    #[serde(default)]
    pub cancel_into: Vec<String>,
    #[serde(default)]
    pub stamina_cost: f32,
    /// Ki the attacker gains when the move connects (half on block).
    #[serde(default)]
    pub ki_gain: f32,
    /// Ki spent to perform the move; any cost > 0 makes it a special technique.
    #[serde(default)]
    pub ki_cost: f32,
    /// Knocks the opponent down on a clean hit (on the final hit for multi-hit moves).
    #[serde(default)]
    pub knockdown: bool,
    /// Number of hits, spread evenly over the active frames.
    #[serde(default = "one")]
    pub hits: u32,
    /// The fighter turns its back during startup (spinning techniques).
    #[serde(default)]
    pub spin: bool,
    /// Forward speed during startup and active frames.
    #[serde(default)]
    pub travel: f32,
    #[serde(default)]
    pub launch: Option<Launch>,
    /// Frames of recovery after landing from a launched move.
    #[serde(default)]
    pub landing_lag: u32,
}

impl MoveDef {
    pub fn total_frames(&self) -> u32 {
        self.startup + self.active + self.recovery
    }

    pub fn is_special(&self) -> bool {
        self.ki_cost > 0.0
    }

    pub fn base_pose(&self) -> MoveContext {
        self.pose.unwrap_or(self.context)
    }

    /// Index of the hit that a given active frame belongs to (0-based).
    pub fn hit_segment(&self, frame: u32) -> u32 {
        let into_active = frame.saturating_sub(self.startup).min(self.active - 1);
        into_active * self.hits / self.active
    }

    /// Normalised progress (0..1) through the current hit segment of an active frame.
    pub fn segment_progress(&self, frame: u32) -> f32 {
        let into_active = frame.saturating_sub(self.startup).min(self.active - 1) as f32;
        let len = self.active as f32 / self.hits as f32;
        ((into_active - self.hit_segment(frame) as f32 * len) / len).clamp(0.0, 1.0)
    }

    fn validate(&self) -> Result<(), String> {
        let positive = [
            ("startup", self.startup),
            ("active", self.active),
            ("recovery", self.recovery),
        ];
        for (field, value) in positive {
            if value == 0 {
                return Err(format!(
                    "move '{}': {field} must be at least 1 frame",
                    self.id
                ));
            }
        }
        if self.damage < 0.0
            || self.reach <= 0.0
            || self.hitbox_width <= 0.0
            || self.hitbox_height <= 0.0
        {
            return Err(format!(
                "move '{}': damage must be >= 0 and hitbox dimensions > 0",
                self.id
            ));
        }
        if self.hitbox_width > self.reach {
            return Err(format!(
                "move '{}': hitbox_width cannot exceed reach",
                self.id
            ));
        }
        if self.hits == 0 || self.hits > self.active {
            return Err(format!(
                "move '{}': hits must be between 1 and the active frame count",
                self.id
            ));
        }
        if !(0.0..=100.0).contains(&self.ki_cost) || self.stamina_cost < 0.0 || self.ki_gain < 0.0 {
            return Err(format!(
                "move '{}': ki_cost must be 0-100; stamina_cost and ki_gain >= 0",
                self.id
            ));
        }
        if let Some(launch) = self.launch
            && launch.frame >= self.startup + self.active
        {
            return Err(format!(
                "move '{}': launch frame must come before the end of the active frames",
                self.id
            ));
        }
        Ok(())
    }
}

#[derive(Resource, Debug, Clone)]
pub struct MoveLibrary {
    moves: Vec<MoveDef>,
}

impl MoveLibrary {
    pub fn from_ron(source: &str) -> Result<Self, String> {
        let moves: Vec<MoveDef> = ron::from_str(source).map_err(|e| e.to_string())?;
        let library = Self { moves };
        library.validate()?;
        Ok(library)
    }

    fn validate(&self) -> Result<(), String> {
        if self.moves.is_empty() {
            return Err("move list is empty".into());
        }
        for (i, m) in self.moves.iter().enumerate() {
            m.validate()?;
            if self.moves[..i].iter().any(|other| other.id == m.id) {
                return Err(format!("duplicate move id '{}'", m.id));
            }
            if self.moves[..i].iter().any(|other| {
                other.button == m.button
                    && other.context == m.context
                    && other.direction == m.direction
            }) {
                return Err(format!(
                    "move '{}' reuses the {:?} + {:?} + {:?} input of another move",
                    m.id, m.context, m.direction, m.button
                ));
            }
            for target in &m.cancel_into {
                if !self.moves.iter().any(|other| &other.id == target) {
                    return Err(format!(
                        "move '{}' cancels into unknown move '{target}'",
                        m.id
                    ));
                }
            }
        }
        Ok(())
    }

    /// Loads moves from disk, falling back to the compiled-in data if the file is missing or invalid.
    pub fn load() -> Self {
        for path in candidate_paths() {
            match std::fs::read_to_string(&path) {
                Ok(source) => match Self::from_ron(&source) {
                    Ok(library) => {
                        info!(
                            "Loaded {} moves from {}",
                            library.moves.len(),
                            path.display()
                        );
                        return library;
                    }
                    Err(err) => {
                        warn!(
                            "Invalid move data in {}: {err}. Using built-in moves.",
                            path.display()
                        );
                        break;
                    }
                },
                Err(_) => continue,
            }
        }
        warn!("Move data file not found; using built-in moves.");
        Self::from_ron(EMBEDDED_MOVES).expect("embedded move data must be valid")
    }

    pub fn get(&self, index: usize) -> &MoveDef {
        &self.moves[index]
    }

    #[cfg(test)]
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.moves.iter().position(|m| m.id == id)
    }

    /// Finds the move for an input. A directional input falls back to the neutral version.
    pub fn find(
        &self,
        button: AttackButton,
        context: MoveContext,
        direction: Direction,
    ) -> Option<usize> {
        let lookup = |dir: Direction| {
            self.moves
                .iter()
                .position(|m| m.button == button && m.context == context && m.direction == dir)
        };
        lookup(direction).or_else(|| lookup(Direction::Neutral))
    }

    /// Listed chains, plus any connected grounded normal into a special technique.
    pub fn can_cancel(&self, from: usize, into: usize) -> bool {
        let (source, target) = (&self.moves[from], &self.moves[into]);
        if target.is_special() && !source.is_special() && source.context != MoveContext::Airborne {
            return true;
        }
        source.cancel_into.iter().any(|id| id == &target.id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &MoveDef> {
        self.moves.iter()
    }
}

fn candidate_paths() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(MOVES_RELATIVE_PATH)];
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        paths.push(dir.join(MOVES_RELATIVE_PATH));
    }
    paths.push(Path::new(env!("CARGO_MANIFEST_DIR")).join(MOVES_RELATIVE_PATH));
    paths
}

pub struct MovesPlugin;

impl Plugin for MovesPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(MoveLibrary::load());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_moves_parse_and_validate() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        assert!(lib.iter().count() >= 8);
    }

    #[test]
    fn every_ground_button_has_a_move() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        for button in [
            AttackButton::LightPunch,
            AttackButton::HeavyPunch,
            AttackButton::LightKick,
            AttackButton::HeavyKick,
        ] {
            for context in [MoveContext::Standing, MoveContext::Crouching] {
                assert!(
                    lib.find(button, context, Direction::Neutral).is_some(),
                    "{button:?} {context:?}"
                );
            }
        }
    }

    #[test]
    fn kicks_outrange_punches() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        let reach = |id: &str| lib.get(lib.index_of(id).unwrap()).reach;
        assert!(reach("front_kick") > reach("jab"));
        assert!(reach("roundhouse_kick") > reach("reverse_punch"));
    }

    #[test]
    fn heavy_attacks_trade_speed_for_damage() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        let jab = lib.get(lib.index_of("jab").unwrap());
        let roundhouse = lib.get(lib.index_of("roundhouse_kick").unwrap());
        assert!(roundhouse.damage > jab.damage);
        assert!(roundhouse.recovery > jab.recovery);
        assert!(roundhouse.startup > jab.startup);
    }

    #[test]
    fn rejects_invalid_data() {
        let zero_startup = EMBEDDED_MOVES.replacen("startup: 4", "startup: 0", 1);
        assert!(MoveLibrary::from_ron(&zero_startup).is_err());
        let bad_cancel =
            EMBEDDED_MOVES.replacen("\"reverse_punch\", \"front_kick\"", "\"missing\"", 1);
        assert!(MoveLibrary::from_ron(&bad_cancel).is_err());
        assert!(MoveLibrary::from_ron("not ron").is_err());
    }

    #[test]
    fn cancel_rules_follow_data() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        let jab = lib.index_of("jab").unwrap();
        let reverse = lib.index_of("reverse_punch").unwrap();
        assert!(lib.can_cancel(jab, reverse));
        assert!(!lib.can_cancel(reverse, jab));
    }

    #[test]
    fn directional_input_falls_back_to_neutral() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        let id = |i: Option<usize>| lib.get(i.unwrap()).id.clone();
        use AttackButton::*;
        use MoveContext::*;
        assert_eq!(
            id(lib.find(LightKick, Standing, Direction::Neutral)),
            "front_kick"
        );
        assert_eq!(
            id(lib.find(LightKick, Standing, Direction::Forward)),
            "axe_kick"
        );
        assert_eq!(
            id(lib.find(HeavyKick, Standing, Direction::Back)),
            "spinning_back_kick"
        );
        assert_eq!(
            id(lib.find(LightPunch, Standing, Direction::Forward)),
            "jab"
        );
        assert_eq!(Direction::from_input(1.0, -1.0), Direction::Back);
        assert_eq!(Direction::from_input(-1.0, -1.0), Direction::Forward);
        assert_eq!(Direction::from_input(0.0, 1.0), Direction::Neutral);
    }

    #[test]
    fn four_special_techniques_cost_ki() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        for id in [
            "iron_side_kick",
            "dragons_flight",
            "whirlwind",
            "five_kick_combination",
        ] {
            let m = lib.get(lib.index_of(id).unwrap());
            assert!(m.is_special() && m.button == AttackButton::Special, "{id}");
            assert!(m.knockdown, "{id} should knock down");
        }
        let five = lib.get(lib.index_of("five_kick_combination").unwrap());
        assert_eq!(five.hits, 5);
        assert_eq!(five.base_pose(), MoveContext::Standing);
    }

    #[test]
    fn multi_hit_segments_cover_the_active_window() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        let m = lib.get(lib.index_of("five_kick_combination").unwrap());
        let segments: Vec<u32> = (m.startup..m.startup + m.active)
            .map(|f| m.hit_segment(f))
            .collect();
        assert_eq!(segments.first(), Some(&0));
        assert_eq!(segments.last(), Some(&(m.hits - 1)));
        assert!(segments.windows(2).all(|w| w[1] >= w[0]));
        let single = lib.get(lib.index_of("jab").unwrap());
        assert_eq!(single.hit_segment(single.startup + single.active - 1), 0);
    }

    #[test]
    fn spinning_and_leaping_kicks_are_punishable() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        let get = |id: &str| lib.get(lib.index_of(id).unwrap());
        let front = get("front_kick");
        for id in ["spinning_back_kick", "whirlwind"] {
            let m = get(id);
            assert!(
                m.spin && m.damage > front.damage && m.recovery > front.recovery,
                "{id}"
            );
        }
        assert!(get("dragons_flight").landing_lag >= 15);
    }

    #[test]
    fn grounded_normals_cancel_into_specials() {
        let lib = MoveLibrary::from_ron(EMBEDDED_MOVES).unwrap();
        let idx = |id: &str| lib.index_of(id).unwrap();
        assert!(lib.can_cancel(idx("reverse_punch"), idx("iron_side_kick")));
        assert!(!lib.can_cancel(idx("jump_side_kick"), idx("iron_side_kick")));
        assert!(!lib.can_cancel(idx("iron_side_kick"), idx("whirlwind")));
    }

    #[test]
    fn rejects_too_many_hits() {
        let bad = EMBEDDED_MOVES.replacen("hits: 5", "hits: 500", 1);
        assert!(MoveLibrary::from_ron(&bad).is_err());
    }
}
