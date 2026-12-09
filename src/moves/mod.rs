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
}

impl MoveDef {
    pub fn total_frames(&self) -> u32 {
        self.startup + self.active + self.recovery
    }

    fn validate(&self) -> Result<(), String> {
        let positive = [
            ("startup", self.startup),
            ("active", self.active),
            ("recovery", self.recovery),
        ];
        for (field, value) in positive {
            if value == 0 {
                return Err(format!("move '{}': {field} must be at least 1 frame", self.id));
            }
        }
        if self.damage < 0.0 || self.reach <= 0.0 || self.hitbox_width <= 0.0 || self.hitbox_height <= 0.0 {
            return Err(format!(
                "move '{}': damage must be >= 0 and hitbox dimensions > 0",
                self.id
            ));
        }
        if self.hitbox_width > self.reach {
            return Err(format!("move '{}': hitbox_width cannot exceed reach", self.id));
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
            if self.moves[..i]
                .iter()
                .any(|other| other.button == m.button && other.context == m.context)
            {
                return Err(format!(
                    "move '{}' reuses the {:?} + {:?} input of another move",
                    m.id, m.context, m.button
                ));
            }
            for target in &m.cancel_into {
                if !self.moves.iter().any(|other| &other.id == target) {
                    return Err(format!("move '{}' cancels into unknown move '{target}'", m.id));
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
                        info!("Loaded {} moves from {}", library.moves.len(), path.display());
                        return library;
                    }
                    Err(err) => {
                        warn!("Invalid move data in {}: {err}. Using built-in moves.", path.display());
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

    pub fn find(&self, button: AttackButton, context: MoveContext) -> Option<usize> {
        self.moves
            .iter()
            .position(|m| m.button == button && m.context == context)
    }

    pub fn can_cancel(&self, from: usize, into: usize) -> bool {
        let target = &self.moves[into].id;
        self.moves[from].cancel_into.iter().any(|id| id == target)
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
                assert!(lib.find(button, context).is_some(), "{button:?} {context:?}");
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
        let bad_cancel = EMBEDDED_MOVES.replacen("\"reverse_punch\", \"front_kick\"", "\"missing\"", 1);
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
}
