//! Fighting HUD: health bars, round timer, round wins, announcer banner, technique labels and pause overlay.

use bevy::prelude::*;

use super::{GOLD, MUTED, TEXT, font};
use crate::ai::Difficulty;
use crate::combat::MAX_HEALTH;
use crate::combat::systems::HitLanded;
use crate::fighters::{Fighter, Side};
use crate::game::{MatchPhase, MatchState, WINS_TO_MATCH};
use crate::moves::MoveLibrary;
use crate::states::AppState;

#[derive(Component)]
pub struct HealthFill(Side);
#[derive(Component)]
pub struct TimerText;
#[derive(Component)]
pub struct RoundText;
#[derive(Component)]
pub struct RoundPip {
    side: Side,
    index: u32,
}
#[derive(Component)]
pub struct BannerText;
#[derive(Component)]
pub struct SubBannerText;
#[derive(Component)]
pub struct TechniqueText(Side);
#[derive(Component)]
pub struct ComboText(Side);
#[derive(Component)]
pub struct PauseOverlay;

/// Seconds a technique label / combo counter stays on screen.
const FEED_SECONDS: f32 = 1.2;
/// Max seconds between hits for them to count as one combo.
const COMBO_WINDOW: f32 = 0.9;

#[derive(Resource, Default)]
pub struct HudFeed {
    technique: [(String, f32); 2],
    combo: [(u32, f32); 2],
    since_last_hit: [f32; 2],
}

fn health_bar(parent: &mut ChildSpawnerCommands, side: Side) {
    let justify = if side == Side::P1 { JustifyContent::FlexStart } else { JustifyContent::FlexEnd };
    parent
        .spawn((
            Node {
                width: percent(100),
                height: px(28),
                justify_content: justify,
                border: UiRect::all(px(3)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.35, 0.05, 0.05)),
            BorderColor::all(Color::srgb(0.1, 0.08, 0.06)),
        ))
        .with_child((
            Node { width: percent(100), height: percent(100), ..default() },
            BackgroundColor(Color::srgb(0.95, 0.75, 0.2)),
            HealthFill(side),
        ));
}

fn fighter_panel(parent: &mut ChildSpawnerCommands, side: Side, name: String) {
    let align = if side == Side::P1 { AlignItems::FlexStart } else { AlignItems::FlexEnd };
    parent
        .spawn(Node { width: percent(42), flex_direction: FlexDirection::Column, align_items: align, row_gap: px(6), ..default() })
        .with_children(|panel| {
            panel.spawn((Text::new(name), font(22.0), TextColor(TEXT)));
            health_bar(panel, side);
            panel
                .spawn(Node { column_gap: px(8), ..default() })
                .with_children(|pips| {
                    for index in 0..WINS_TO_MATCH {
                        pips.spawn((
                            Node { width: px(18), height: px(18), border: UiRect::all(px(2)), ..default() },
                            BackgroundColor(Color::srgb(0.15, 0.12, 0.1)),
                            BorderColor::all(GOLD),
                            RoundPip { side, index },
                        ));
                    }
                });
            panel.spawn((Text::new(""), font(26.0), TextColor(GOLD), ComboText(side)));
        });
}

pub fn setup_hud(mut commands: Commands, difficulty: Res<Difficulty>) {
    commands.insert_resource(HudFeed::default());
    commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                padding: UiRect::axes(px(28), px(18)),
                ..default()
            },
            DespawnOnExit(AppState::Fight),
        ))
        .with_children(|root| {
            root.spawn(Node {
                width: percent(100),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::FlexStart,
                ..default()
            })
            .with_children(|top| {
                fighter_panel(top, Side::P1, "PLAYER  -  Black Belt".into());
                top.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() })
                    .with_children(|center| {
                        center.spawn((Text::new("60"), font(52.0), TextColor(TEXT), TimerText));
                        center.spawn((Text::new("ROUND 1"), font(16.0), TextColor(MUTED), RoundText));
                    });
                fighter_panel(top, Side::P2, format!("CPU ({})  -  Red Belt", difficulty.label()));
            });

            root.spawn(Node {
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(10),
                ..default()
            })
            .with_children(|middle| {
                middle.spawn((Text::new(""), font(76.0), TextColor(GOLD), BannerText));
                middle.spawn((Text::new(""), font(24.0), TextColor(TEXT), SubBannerText));
            });

            root.spawn(Node { width: percent(100), justify_content: JustifyContent::SpaceBetween, ..default() })
                .with_children(|row| {
                    row.spawn((Text::new(""), font(22.0), TextColor(TEXT), TechniqueText(Side::P1)));
                    row.spawn((Text::new(""), font(22.0), TextColor(TEXT), TechniqueText(Side::P2)));
                });
            root.spawn(Node { width: percent(100), justify_content: JustifyContent::Center, ..default() })
                .with_child((Text::new("Esc  pause      F1  show hitboxes"), font(14.0), TextColor(MUTED)));
        });

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(16),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.65)),
            GlobalZIndex(10),
            Visibility::Hidden,
            PauseOverlay,
            DespawnOnExit(AppState::Fight),
        ))
        .with_children(|overlay| {
            overlay.spawn((Text::new("PAUSED"), font(64.0), TextColor(GOLD)));
            overlay.spawn((Text::new("Esc  resume      Q  main menu"), font(24.0), TextColor(TEXT)));
        });
}

/// Turns hit messages into technique labels (English + romanized Korean) and combo counts.
pub fn collect_hits(mut hits: MessageReader<HitLanded>, mut feed: ResMut<HudFeed>, library: Res<MoveLibrary>) {
    for hit in hits.read() {
        let i = hit.attacker.index();
        let def = library.get(hit.move_index);
        let name = match &def.korean {
            Some(korean) => format!("{}  ({korean})", def.name),
            None => def.name.clone(),
        };
        feed.technique[i] = (if hit.blocked { format!("Blocked: {name}") } else { name }, FEED_SECONDS);
        if hit.blocked {
            feed.combo[i] = (0, 0.0);
        } else {
            let count = if feed.since_last_hit[i] < COMBO_WINDOW { feed.combo[i].0 + 1 } else { 1 };
            feed.combo[i] = (count, FEED_SECONDS);
            feed.since_last_hit[i] = 0.0;
        }
        // Getting hit breaks the victim's own combo.
        feed.combo[1 - i] = (0, 0.0);
        feed.since_last_hit[1 - i] = f32::MAX;
    }
}

fn side_name(side: Option<Side>) -> &'static str {
    match side {
        Some(Side::P1) => "PLAYER",
        Some(Side::P2) => "CPU",
        None => "NOBODY",
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hud(
    time: Res<Time>,
    virtual_time: Res<Time<Virtual>>,
    state: Res<MatchState>,
    mut feed: ResMut<HudFeed>,
    fighters: Query<&Fighter>,
    mut fills: Query<(&HealthFill, &mut Node)>,
    mut pips: Query<(&RoundPip, &mut BackgroundColor)>,
    mut texts: ParamSet<(
        Query<&mut Text, With<TimerText>>,
        Query<&mut Text, With<RoundText>>,
        Query<&mut Text, With<BannerText>>,
        Query<&mut Text, With<SubBannerText>>,
        Query<(&TechniqueText, &mut Text, &mut TextColor)>,
        Query<(&ComboText, &mut Text)>,
    )>,
    mut overlay: Query<&mut Visibility, With<PauseOverlay>>,
) {
    let dt = time.delta_secs();
    for i in 0..2 {
        feed.technique[i].1 -= dt;
        feed.combo[i].1 -= dt;
        feed.since_last_hit[i] = (feed.since_last_hit[i] + dt).min(f32::MAX);
    }

    let mut health = [MAX_HEALTH; 2];
    for f in &fighters {
        health[f.side.index()] = f.health;
    }
    for (fill, mut node) in &mut fills {
        node.width = percent(health[fill.0.index()] / MAX_HEALTH * 100.0);
    }
    for (pip, mut color) in &mut pips {
        let won = state.wins[pip.side.index()] > pip.index;
        color.0 = if won { GOLD } else { Color::srgb(0.15, 0.12, 0.1) };
    }

    if let Ok(mut text) = texts.p0().single_mut() {
        text.0 = format!("{:02}", state.timer.ceil() as u32);
    }
    if let Ok(mut text) = texts.p1().single_mut() {
        text.0 = format!("ROUND {}", state.round);
    }

    let (banner, sub) = match state.phase {
        MatchPhase::Intro if state.phase_time < 0.9 => (format!("ROUND {}", state.round), String::new()),
        MatchPhase::Intro => ("JUNBI".to_string(), "Ready".to_string()),
        MatchPhase::Fighting if state.phase_time < 0.7 => ("SIJAK!".to_string(), "Begin".to_string()),
        MatchPhase::Fighting => (String::new(), String::new()),
        MatchPhase::RoundOver { winner, by_knockout } => {
            if state.phase_time < 1.3 {
                (if by_knockout { "K.O." } else { "TIME" }.to_string(), "Geuman - Stop".to_string())
            } else if winner.is_some() {
                (format!("{} WINS THE ROUND", side_name(winner)), String::new())
            } else {
                ("DRAW ROUND".to_string(), String::new())
            }
        }
        MatchPhase::MatchOver { winner } => {
            let title = if winner.is_some() { format!("{} WINS!", side_name(winner)) } else { "DRAW".to_string() };
            (title, "Enter  rematch      Esc  main menu".to_string())
        }
    };
    if let Ok(mut text) = texts.p2().single_mut() {
        text.0 = banner;
    }
    if let Ok(mut text) = texts.p3().single_mut() {
        text.0 = sub;
    }
    for (label, mut text, mut color) in &mut texts.p4() {
        let (name, remaining) = &feed.technique[label.0.index()];
        text.0 = if *remaining > 0.0 { name.clone() } else { String::new() };
        color.0 = TEXT.with_alpha(remaining.clamp(0.0, 0.4) / 0.4);
    }
    for (label, mut text) in &mut texts.p5() {
        let (count, remaining) = feed.combo[label.0.index()];
        text.0 = if count >= 2 && remaining > 0.0 { format!("{count} HIT COMBO") } else { String::new() };
    }

    if let Ok(mut visibility) = overlay.single_mut() {
        *visibility = if virtual_time.is_paused() { Visibility::Inherited } else { Visibility::Hidden };
    }
}
