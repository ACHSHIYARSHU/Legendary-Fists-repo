//! Legendary Fists: a 2D Tang Soo Do fighting game.

mod ai;
mod animation;
mod arena;
mod combat;
mod fighters;
mod game;
mod input;
mod moves;
mod states;
mod ui;

use bevy::camera::ScalingMode;
use bevy::prelude::*;
use bevy::window::WindowResolution;

use combat::systems::{HitLanded, HitStop, Sparks};
use states::AppState;

/// Combat runs at a fixed 60 ticks per second so frame data is exact.
const SIMULATION_HZ: f64 = 60.0;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Legendary Fists - Tang Soo Do".into(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(game_plugin)
        .run();
}

fn game_plugin(app: &mut App) {
    app.add_plugins(moves::MovesPlugin)
        .init_state::<AppState>()
        .insert_resource(Time::<Fixed>::from_hz(SIMULATION_HZ))
        .insert_resource(ClearColor(Color::srgb(0.07, 0.05, 0.05)))
        .init_resource::<input::Controls>()
        .init_resource::<ai::Difficulty>()
        .init_resource::<animation::ShowHitboxes>()
        .init_resource::<HitStop>()
        .init_resource::<Sparks>()
        .add_message::<HitLanded>()
        .add_systems(Startup, (spawn_camera, animation::configure_gizmos))
        .add_systems(Update, ui::scale_ui)
        // Main menu.
        .add_systems(OnEnter(AppState::MainMenu), ui::menu::setup_menu)
        .add_systems(
            Update,
            ui::menu::update_menu.run_if(in_state(AppState::MainMenu)),
        )
        // Fight setup / teardown.
        .add_systems(
            OnEnter(AppState::Fight),
            (
                game::start_match,
                arena::spawn_dojo,
                fighters::spawn_fighters,
                ui::hud::setup_hud,
            ),
        )
        .add_systems(OnExit(AppState::Fight), game::end_match)
        // Fixed-rate combat simulation.
        .add_systems(
            FixedUpdate,
            (
                combat::systems::tick_hit_stop,
                (
                    (input::player_intent, ai::ai_intent).run_if(game::round_active),
                    (
                        fighters::control,
                        fighters::physics,
                        combat::systems::detect_hits,
                    )
                        .chain()
                        .run_if(game::simulation_running),
                )
                    .chain()
                    .run_if(combat::systems::no_hit_stop),
            )
                .chain()
                .run_if(in_state(AppState::Fight)),
        )
        // Per-frame input, match flow, rendering and HUD.
        .add_systems(
            Update,
            (
                input::buffer_player_presses
                    .run_if(game::round_active)
                    .run_if(game::not_paused),
                game::handle_pause,
                game::update_match,
                combat::systems::age_sparks,
                animation::toggle_hitboxes,
                (
                    animation::draw_fighters,
                    animation::draw_sparks,
                    animation::draw_hitboxes,
                ),
                (ui::hud::collect_hits, ui::hud::update_hud).chain(),
            )
                .chain()
                .run_if(in_state(AppState::Fight)),
        );
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            // Always show the full 1280x720 stage, letterboxing narrower or taller windows.
            scaling_mode: ScalingMode::AutoMin {
                min_width: 1280.0,
                min_height: 720.0,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));
}
