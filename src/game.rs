//! Match flow: round intro, timer, KO/time-out detection, round and match results, pausing.

use bevy::prelude::*;

use crate::ai::AiBrain;
use crate::combat::systems::{HitStop, Sparks};
use crate::fighters::{Fighter, Intent, Side};
use crate::input::InputBuffer;
use crate::states::AppState;

pub const ROUND_SECONDS: f32 = 60.0;
pub const WINS_TO_MATCH: u32 = 2;
pub const MAX_ROUNDS: u32 = 5;
pub const INTRO_SECONDS: f32 = 1.8;
pub const ROUND_OVER_SECONDS: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchPhase {
    Intro,
    Fighting,
    RoundOver {
        winner: Option<Side>,
        by_knockout: bool,
    },
    MatchOver {
        winner: Option<Side>,
    },
}

#[derive(Resource, Debug, Clone)]
pub struct MatchState {
    pub round: u32,
    pub wins: [u32; 2],
    pub timer: f32,
    pub phase: MatchPhase,
    /// Seconds since the current phase began.
    pub phase_time: f32,
}

impl Default for MatchState {
    fn default() -> Self {
        Self {
            round: 1,
            wins: [0, 0],
            timer: ROUND_SECONDS,
            phase: MatchPhase::Intro,
            phase_time: 0.0,
        }
    }
}

impl MatchState {
    fn set_phase(&mut self, phase: MatchPhase) {
        self.phase = phase;
        self.phase_time = 0.0;
    }
}

/// Winner of a round from remaining health; equal health is a draw.
pub fn round_winner(health: [f32; 2]) -> Option<Side> {
    if health[0] > health[1] {
        Some(Side::P1)
    } else if health[1] > health[0] {
        Some(Side::P2)
    } else {
        None
    }
}

/// `Some(result)` once the match is decided; the inner `None` means a drawn match.
pub fn match_result(wins: [u32; 2], rounds_played: u32) -> Option<Option<Side>> {
    if wins[0] >= WINS_TO_MATCH {
        Some(Some(Side::P1))
    } else if wins[1] >= WINS_TO_MATCH {
        Some(Some(Side::P2))
    } else if rounds_played >= MAX_ROUNDS {
        Some(round_winner([wins[0] as f32, wins[1] as f32]))
    } else {
        None
    }
}

/// Player/AI input is only accepted while a round is live.
pub fn round_active(state: Option<Res<MatchState>>) -> bool {
    state.is_some_and(|s| s.phase == MatchPhase::Fighting)
}

/// Physics keeps running after a KO so the defeated fighter can fall.
pub fn simulation_running(state: Option<Res<MatchState>>) -> bool {
    state.is_some_and(|s| matches!(s.phase, MatchPhase::Fighting | MatchPhase::RoundOver { .. }))
}

pub fn not_paused(time: Res<Time<Virtual>>) -> bool {
    !time.is_paused()
}

pub fn start_match(mut commands: Commands) {
    commands.insert_resource(MatchState::default());
    commands.insert_resource(HitStop::default());
    commands.insert_resource(Sparks::default());
}

pub fn end_match(mut commands: Commands, mut time: ResMut<Time<Virtual>>) {
    commands.remove_resource::<MatchState>();
    time.unpause();
}

type FighterQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Fighter,
        &'static mut Intent,
        &'static mut InputBuffer,
        Option<&'static mut AiBrain>,
    ),
>;

fn reset_fighters(
    fighters: &mut FighterQuery,
    hit_stop: &mut HitStop,
    sparks: &mut Sparks,
    keep_ki: bool,
) {
    for (mut fighter, mut intent, mut buffer, brain) in fighters.iter_mut() {
        fighter.reset(keep_ki);
        *intent = Intent::default();
        buffer.clear();
        if let Some(mut brain) = brain {
            brain.reset();
        }
    }
    hit_stop.0 = 0;
    sparks.0.clear();
}

pub fn update_match(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<MatchState>,
    mut fighters: FighterQuery,
    mut hit_stop: ResMut<HitStop>,
    mut sparks: ResMut<Sparks>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    state.phase_time += time.delta_secs();
    match state.phase {
        MatchPhase::Intro => {
            if state.phase_time >= INTRO_SECONDS {
                state.set_phase(MatchPhase::Fighting);
            }
        }
        MatchPhase::Fighting => {
            state.timer = (state.timer - time.delta_secs()).max(0.0);
            let mut health = [0.0; 2];
            for (fighter, ..) in fighters.iter() {
                health[fighter.side.index()] = fighter.health;
            }
            let knockout = health.iter().any(|&h| h <= 0.0);
            if knockout || state.timer <= 0.0 {
                let winner = round_winner(health);
                if let Some(side) = winner {
                    state.wins[side.index()] += 1;
                }
                state.set_phase(MatchPhase::RoundOver {
                    winner,
                    by_knockout: knockout,
                });
                for (_, mut intent, mut buffer, _) in fighters.iter_mut() {
                    *intent = Intent::default();
                    buffer.clear();
                }
            }
        }
        MatchPhase::RoundOver { .. } => {
            if state.phase_time >= ROUND_OVER_SECONDS {
                if let Some(winner) = match_result(state.wins, state.round) {
                    state.set_phase(MatchPhase::MatchOver { winner });
                } else {
                    state.round += 1;
                    state.timer = ROUND_SECONDS;
                    reset_fighters(&mut fighters, &mut hit_stop, &mut sparks, true);
                    state.set_phase(MatchPhase::Intro);
                }
            }
        }
        MatchPhase::MatchOver { .. } => {
            if keys.just_pressed(KeyCode::Enter) {
                *state = MatchState::default();
                reset_fighters(&mut fighters, &mut hit_stop, &mut sparks, false);
            } else if keys.just_pressed(KeyCode::Escape) {
                next_state.set(AppState::MainMenu);
            }
        }
    }
}

/// Esc pauses/resumes a match; Q while paused returns to the main menu.
pub fn handle_pause(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<MatchState>,
    mut time: ResMut<Time<Virtual>>,
    mut next_state: ResMut<NextState<AppState>>,
    mut buffers: Query<&mut InputBuffer>,
) {
    if matches!(state.phase, MatchPhase::MatchOver { .. }) {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        if time.is_paused() {
            time.unpause();
            for mut buffer in &mut buffers {
                buffer.clear();
            }
        } else {
            time.pause();
        }
    } else if time.is_paused() && keys.just_pressed(KeyCode::KeyQ) {
        next_state.set(AppState::MainMenu);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_goes_to_higher_health() {
        assert_eq!(round_winner([40.0, 0.0]), Some(Side::P1));
        assert_eq!(round_winner([10.0, 55.0]), Some(Side::P2));
        assert_eq!(round_winner([30.0, 30.0]), None);
    }

    #[test]
    fn match_is_best_of_three_with_round_cap() {
        assert_eq!(match_result([1, 0], 1), None);
        assert_eq!(match_result([1, 1], 2), None);
        assert_eq!(match_result([2, 1], 3), Some(Some(Side::P1)));
        assert_eq!(match_result([0, 2], 2), Some(Some(Side::P2)));
        assert_eq!(match_result([1, 1], MAX_ROUNDS), Some(None));
    }
}
