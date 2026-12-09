//! Keyboard controls, the attack input buffer, and the player's intent system.

use bevy::prelude::*;

use crate::fighters::Intent;
use crate::moves::AttackButton;

/// How many simulation ticks a buffered attack press stays valid (~133 ms).
pub const BUFFER_FRAMES: u32 = 8;

/// Key bindings for one player. Stored as a resource so a settings screen can rebind them later.
#[derive(Resource, Debug, Clone)]
pub struct Controls {
    pub left: KeyCode,
    pub right: KeyCode,
    pub jump: KeyCode,
    pub crouch: KeyCode,
    pub block: KeyCode,
    pub light_punch: KeyCode,
    pub heavy_punch: KeyCode,
    pub light_kick: KeyCode,
    pub heavy_kick: KeyCode,
    pub special: KeyCode,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            left: KeyCode::KeyA,
            right: KeyCode::KeyD,
            jump: KeyCode::KeyW,
            crouch: KeyCode::KeyS,
            block: KeyCode::KeyL,
            light_punch: KeyCode::KeyJ,
            heavy_punch: KeyCode::KeyK,
            light_kick: KeyCode::KeyU,
            heavy_kick: KeyCode::KeyI,
            special: KeyCode::KeyE,
        }
    }
}

impl Controls {
    pub fn attack_bindings(&self) -> [(KeyCode, AttackButton); 5] {
        [
            (self.light_punch, AttackButton::LightPunch),
            (self.heavy_punch, AttackButton::HeavyPunch),
            (self.light_kick, AttackButton::LightKick),
            (self.heavy_kick, AttackButton::HeavyKick),
            (self.special, AttackButton::Special),
        ]
    }
}

#[derive(Component)]
pub struct PlayerControlled;

/// Recent attack presses, so inputs entered slightly early (e.g. during recovery) still come out.
#[derive(Component, Debug, Default, Clone)]
pub struct InputBuffer {
    /// (button, age in ticks), oldest first.
    entries: Vec<(AttackButton, u32)>,
}

impl InputBuffer {
    pub fn push(&mut self, button: AttackButton) {
        self.entries.push((button, 0));
    }

    /// Removes and returns the result for the oldest press that `matcher` accepts.
    /// Presses the matcher rejects are left in place until they expire.
    pub fn take_matching<T>(
        &mut self,
        mut matcher: impl FnMut(AttackButton) -> Option<T>,
    ) -> Option<T> {
        let (index, result) = self
            .entries
            .iter()
            .enumerate()
            .find_map(|(i, &(button, _))| matcher(button).map(|r| (i, r)))?;
        self.entries.remove(index);
        Some(result)
    }

    /// Ages every entry by one tick and drops entries older than `max_age`.
    pub fn tick(&mut self, max_age: u32) {
        for entry in &mut self.entries {
            entry.1 += 1;
        }
        self.entries.retain(|&(_, age)| age <= max_age);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Records attack presses every rendered frame so none are lost between fixed simulation ticks.
pub fn buffer_player_presses(
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    mut buffers: Query<&mut InputBuffer, With<PlayerControlled>>,
) {
    for mut buffer in &mut buffers {
        for (key, button) in controls.attack_bindings() {
            if keys.just_pressed(key) {
                buffer.push(button);
            }
        }
    }
}

pub fn player_intent(
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    mut intents: Query<&mut Intent, With<PlayerControlled>>,
) {
    for mut intent in &mut intents {
        let mut move_x = 0.0;
        if keys.pressed(controls.left) {
            move_x -= 1.0;
        }
        if keys.pressed(controls.right) {
            move_x += 1.0;
        }
        *intent = Intent {
            move_x,
            jump: keys.pressed(controls.jump),
            crouch: keys.pressed(controls.crouch),
            block: keys.pressed(controls.block),
            no_parry: false,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_expire_after_window() {
        let mut buffer = InputBuffer::default();
        buffer.push(AttackButton::LightKick);
        for _ in 0..BUFFER_FRAMES {
            buffer.tick(BUFFER_FRAMES);
        }
        assert!(!buffer.is_empty());
        buffer.tick(BUFFER_FRAMES);
        assert!(buffer.is_empty());
    }

    #[test]
    fn take_matching_returns_oldest_accepted_press() {
        let mut buffer = InputBuffer::default();
        buffer.push(AttackButton::LightPunch);
        buffer.push(AttackButton::HeavyKick);
        buffer.push(AttackButton::LightKick);
        let kick = buffer.take_matching(|b| (b != AttackButton::LightPunch).then_some(b));
        assert_eq!(kick, Some(AttackButton::HeavyKick));
        let next = buffer.take_matching(Some);
        assert_eq!(next, Some(AttackButton::LightPunch));
        assert_eq!(buffer.take_matching(Some), Some(AttackButton::LightKick));
        assert_eq!(buffer.take_matching(Some), None::<AttackButton>);
    }
}
