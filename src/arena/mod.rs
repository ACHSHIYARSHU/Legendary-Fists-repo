//! The dojo arena, built from simple coloured shapes until final art is available.

use bevy::prelude::*;

use crate::fighters::GROUND_Y;
use crate::states::AppState;

fn rect(commands: &mut Commands, color: Color, size: Vec2, pos: Vec2, z: f32) {
    commands.spawn((
        Sprite::from_color(color, size),
        Transform::from_xyz(pos.x, pos.y, z),
        DespawnOnExit(AppState::Fight),
    ));
}

pub fn spawn_dojo(mut commands: Commands) {
    let c = &mut commands;
    let dark_wood = Color::srgb(0.32, 0.2, 0.11);
    let wall_top = 360.0;
    let wall_height = wall_top - GROUND_Y;

    // Plaster wall.
    rect(
        c,
        Color::srgb(0.83, 0.75, 0.6),
        Vec2::new(1600.0, wall_height),
        Vec2::new(0.0, GROUND_Y + wall_height / 2.0),
        0.0,
    );

    // Shoji-style paper panels with wooden frames.
    for i in -3..=3 {
        let x = i as f32 * 190.0;
        rect(
            c,
            dark_wood,
            Vec2::new(150.0, 250.0),
            Vec2::new(x, 90.0),
            1.0,
        );
        rect(
            c,
            Color::srgb(0.95, 0.92, 0.82),
            Vec2::new(138.0, 238.0),
            Vec2::new(x, 90.0),
            2.0,
        );
        rect(c, dark_wood, Vec2::new(4.0, 238.0), Vec2::new(x, 90.0), 3.0);
        for row in [-1.0, 1.0] {
            rect(
                c,
                dark_wood,
                Vec2::new(138.0, 4.0),
                Vec2::new(x, 90.0 + row * 60.0),
                3.0,
            );
        }
    }

    // Pillars and ceiling beam.
    for x in [-570.0, -285.0, 285.0, 570.0] {
        rect(
            c,
            dark_wood,
            Vec2::new(36.0, wall_height),
            Vec2::new(x, GROUND_Y + wall_height / 2.0),
            4.0,
        );
    }
    rect(
        c,
        dark_wood,
        Vec2::new(1600.0, 44.0),
        Vec2::new(0.0, 338.0),
        5.0,
    );

    // Red and blue banners (taegeuk colours).
    for (x, color) in [
        (-428.0, Color::srgb(0.75, 0.12, 0.15)),
        (428.0, Color::srgb(0.1, 0.22, 0.58)),
    ] {
        rect(
            c,
            Color::srgb(0.85, 0.7, 0.3),
            Vec2::new(84.0, 8.0),
            Vec2::new(x, 292.0),
            6.0,
        );
        rect(c, color, Vec2::new(70.0, 200.0), Vec2::new(x, 190.0), 6.0);
        rect(
            c,
            Color::srgb(0.95, 0.92, 0.85),
            Vec2::new(36.0, 36.0),
            Vec2::new(x, 210.0),
            7.0,
        );
    }

    // Wainscot and wooden floor with boards.
    rect(
        c,
        Color::srgb(0.45, 0.3, 0.18),
        Vec2::new(1600.0, 70.0),
        Vec2::new(0.0, GROUND_Y + 35.0),
        4.5,
    );
    let floor_height = 140.0;
    rect(
        c,
        Color::srgb(0.62, 0.43, 0.25),
        Vec2::new(1600.0, floor_height),
        Vec2::new(0.0, GROUND_Y - floor_height / 2.0),
        8.0,
    );
    for i in 0..5 {
        let y = GROUND_Y - 28.0 - i as f32 * 26.0;
        rect(
            c,
            Color::srgb(0.52, 0.35, 0.2),
            Vec2::new(1600.0, 2.0),
            Vec2::new(0.0, y),
            9.0,
        );
    }

    // Blue sparring mat with a red boundary stripe.
    rect(
        c,
        Color::srgb(0.7, 0.14, 0.14),
        Vec2::new(1240.0, 22.0),
        Vec2::new(0.0, GROUND_Y - 11.0),
        10.0,
    );
    rect(
        c,
        Color::srgb(0.2, 0.3, 0.55),
        Vec2::new(1200.0, 22.0),
        Vec2::new(0.0, GROUND_Y - 11.0),
        11.0,
    );
}
