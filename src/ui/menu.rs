//! Title screen / main menu.

use bevy::prelude::*;

use super::{GOLD, MUTED, TEXT, font};
use crate::ai::Difficulty;
use crate::states::AppState;

#[derive(Component)]
pub struct MenuItem(usize);

#[derive(Resource, Default)]
pub struct MenuSelection(usize);

const ITEM_COUNT: usize = 3;

const CONTROLS_TEXT: &str = "A / D  move     W  jump     S  crouch     L  block (tap just before a hit to parry)\n\
J  light punch     K  heavy punch     U  light kick     I  heavy kick     E  special (Ki)\n\
Forward / back + kick: axe, side, hook and spinning back kicks.   S + attack: low techniques.\n\
Specials: E  Iron Side Kick (25)   fwd+E  Dragon's Flight (50)   back+E  Whirlwind (50)   S+E  Five-Kick (75)";

pub fn setup_menu(mut commands: Commands) {
    commands.insert_resource(MenuSelection::default());
    commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(14),
                ..default()
            },
            BackgroundColor(Color::srgb(0.07, 0.05, 0.05)),
            DespawnOnExit(AppState::MainMenu),
        ))
        .with_children(|root| {
            root.spawn((Text::new("LEGENDARY FISTS"), font(84.0), TextColor(GOLD)));
            root.spawn((
                Text::new("T A N G   S O O   D O"),
                font(30.0),
                TextColor(TEXT),
            ));
            root.spawn((
                Node {
                    width: px(420),
                    height: px(4),
                    margin: UiRect::vertical(px(18)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.7, 0.12, 0.14)),
            ));
            for i in 0..ITEM_COUNT {
                root.spawn((Text::new(""), font(34.0), TextColor(TEXT), MenuItem(i)));
            }
            root.spawn((
                Text::new(CONTROLS_TEXT),
                font(17.0),
                TextColor(MUTED),
                TextLayout::justify(Justify::Center),
                Node {
                    margin: UiRect::top(px(40)),
                    ..default()
                },
            ));
            root.spawn((
                Text::new("W / S select     A / D change     Enter confirm"),
                font(15.0),
                TextColor(MUTED),
            ));
        });
}

pub fn update_menu(
    keys: Res<ButtonInput<KeyCode>>,
    mut selection: ResMut<MenuSelection>,
    mut difficulty: ResMut<Difficulty>,
    mut items: Query<(&MenuItem, &mut Text, &mut TextColor)>,
    mut next_state: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
) {
    let pressed = |codes: &[KeyCode]| codes.iter().any(|&k| keys.just_pressed(k));
    if pressed(&[KeyCode::KeyW, KeyCode::ArrowUp]) {
        selection.0 = (selection.0 + ITEM_COUNT - 1) % ITEM_COUNT;
    }
    if pressed(&[KeyCode::KeyS, KeyCode::ArrowDown]) {
        selection.0 = (selection.0 + 1) % ITEM_COUNT;
    }
    if selection.0 == 1 {
        if pressed(&[KeyCode::KeyA, KeyCode::ArrowLeft]) {
            *difficulty = difficulty.previous();
        }
        if pressed(&[KeyCode::KeyD, KeyCode::ArrowRight]) {
            *difficulty = difficulty.next();
        }
    }
    if pressed(&[KeyCode::Enter, KeyCode::Space, KeyCode::KeyJ]) {
        match selection.0 {
            0 => next_state.set(AppState::Fight),
            1 => *difficulty = difficulty.next(),
            _ => {
                exit.write(AppExit::Success);
            }
        }
    }

    for (item, mut text, mut color) in &mut items {
        let label = match item.0 {
            0 => "Fight vs CPU".to_string(),
            1 => format!("CPU Difficulty:  < {} >", difficulty.label()),
            _ => "Quit".to_string(),
        };
        let selected = item.0 == selection.0;
        text.0 = if selected {
            format!("> {label} <")
        } else {
            label
        };
        color.0 = if selected { GOLD } else { TEXT };
    }
}
