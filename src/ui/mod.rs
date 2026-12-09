//! Menus and the in-fight HUD.

pub mod hud;
pub mod menu;

use bevy::prelude::*;

pub const GOLD: Color = Color::srgb(0.95, 0.78, 0.3);
pub const TEXT: Color = Color::srgb(0.92, 0.9, 0.86);
pub const MUTED: Color = Color::srgb(0.6, 0.58, 0.55);

pub fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}

/// Scales the UI with window height so the layout matches the fixed 720-unit world view.
pub fn scale_ui(windows: Query<&Window>, mut ui_scale: ResMut<UiScale>) {
    if let Ok(window) = windows.single() {
        let scale = (window.height() / 720.0).max(0.5);
        if (ui_scale.0 - scale).abs() > 0.01 {
            ui_scale.0 = scale;
        }
    }
}
