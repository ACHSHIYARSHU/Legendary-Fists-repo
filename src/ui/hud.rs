//! Fighting HUD: health bars, round timer, round wins, announcer banner, technique labels and pause overlay.

use bevy::prelude::*;

use super::{GOLD, MUTED, TEXT, font};
use crate::ai::Difficulty;
use crate::combat::systems::HitLanded;
use crate::combat::{AttackPhase, MAX_HEALTH, MAX_KI, MAX_STAMINA, Outcome, phase_at};
use crate::fighters::{Fighter, FighterState, Side};
use crate::game::{MatchPhase, MatchState, WINS_TO_MATCH};
use crate::moves::MoveLibrary;
use crate::states::AppState;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Meter {
    Health,
    Stamina,
    Ki,
}

#[derive(Component)]
pub struct MeterFill {
    side: Side,
    meter: Meter,
}
#[derive(Component)]
pub struct EventText(Side);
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
const HEALTH_COLOR: Color = Color::srgb(0.95, 0.75, 0.2);
const STAMINA_COLOR: Color = Color::srgb(0.35, 0.8, 0.4);
const EXHAUSTED_COLOR: Color = Color::srgb(0.9, 0.25, 0.2);
const KI_COLOR: Color = Color::srgb(0.3, 0.55, 0.95);
const KI_READY_COLOR: Color = Color::srgb(0.55, 0.85, 1.0);
/// Ki needed for the cheapest special; the bar brightens once it is reached.
const KI_READY: f32 = 25.0;

#[derive(Resource, Default)]
pub struct HudFeed {
    technique: [(String, f32); 2],
    combo: [(u32, f32); 2],
    event: [(String, f32); 2],
}

fn meter_bar(parent: &mut ChildSpawnerCommands, side: Side, meter: Meter) {
    let justify = if side == Side::P1 {
        JustifyContent::FlexStart
    } else {
        JustifyContent::FlexEnd
    };
    let (width, height, border, color) = match meter {
        Meter::Health => (100, 28, 3, HEALTH_COLOR),
        Meter::Stamina => (70, 10, 2, STAMINA_COLOR),
        Meter::Ki => (70, 14, 2, KI_COLOR),
    };
    parent
        .spawn((
            Node {
                width: percent(width),
                height: px(height),
                justify_content: justify,
                border: UiRect::all(px(border)),
                ..default()
            },
            BackgroundColor(if meter == Meter::Health {
                Color::srgb(0.35, 0.05, 0.05)
            } else {
                Color::srgb(0.12, 0.1, 0.09)
            }),
            BorderColor::all(Color::srgb(0.1, 0.08, 0.06)),
        ))
        .with_children(|bar| {
            bar.spawn((
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(color),
                MeterFill { side, meter },
            ));
            if meter == Meter::Ki {
                // Notches at the special costs (25 / 50 / 75).
                for quarter in 1..4 {
                    bar.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: percent(quarter * 25),
                            width: px(2),
                            height: percent(100),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
                    ));
                }
            }
        });
}

fn labelled_meter(parent: &mut ChildSpawnerCommands, side: Side, meter: Meter, label: &str) {
    let direction = if side == Side::P1 {
        FlexDirection::Row
    } else {
        FlexDirection::RowReverse
    };
    parent
        .spawn(Node {
            width: percent(100),
            flex_direction: direction,
            align_items: AlignItems::Center,
            column_gap: px(8),
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Node {
                    width: px(28),
                    ..default()
                },
                Text::new(label),
                font(13.0),
                TextColor(MUTED),
            ));
            meter_bar(row, side, meter);
        });
}

fn fighter_panel(parent: &mut ChildSpawnerCommands, side: Side, name: String) {
    let align = if side == Side::P1 {
        AlignItems::FlexStart
    } else {
        AlignItems::FlexEnd
    };
    parent
        .spawn(Node {
            width: percent(42),
            flex_direction: FlexDirection::Column,
            align_items: align,
            row_gap: px(6),
            ..default()
        })
        .with_children(|panel| {
            panel.spawn((Text::new(name), font(22.0), TextColor(TEXT)));
            meter_bar(panel, side, Meter::Health);
            labelled_meter(panel, side, Meter::Stamina, "STA");
            labelled_meter(panel, side, Meter::Ki, "KI");
            panel
                .spawn(Node {
                    column_gap: px(8),
                    ..default()
                })
                .with_children(|pips| {
                    for index in 0..WINS_TO_MATCH {
                        pips.spawn((
                            Node {
                                width: px(18),
                                height: px(18),
                                border: UiRect::all(px(2)),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.15, 0.12, 0.1)),
                            BorderColor::all(GOLD),
                            RoundPip { side, index },
                        ));
                    }
                });
            panel.spawn((Text::new(""), font(26.0), TextColor(GOLD), ComboText(side)));
            panel.spawn((
                Text::new(""),
                font(24.0),
                TextColor(Color::srgb(1.0, 0.55, 0.3)),
                EventText(side),
            ));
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
                top.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|center| {
                    center.spawn((Text::new("60"), font(52.0), TextColor(TEXT), TimerText));
                    center.spawn((
                        Text::new("ROUND 1"),
                        font(16.0),
                        TextColor(MUTED),
                        RoundText,
                    ));
                });
                fighter_panel(
                    top,
                    Side::P2,
                    format!("CPU ({})  -  Red Belt", difficulty.label()),
                );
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

            root.spawn(Node {
                width: percent(100),
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    Text::new(""),
                    font(22.0),
                    TextColor(TEXT),
                    TechniqueText(Side::P1),
                ));
                row.spawn((
                    Text::new(""),
                    font(22.0),
                    TextColor(TEXT),
                    TechniqueText(Side::P2),
                ));
            });
            root.spawn(Node {
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            })
            .with_child((
                Text::new("Esc  pause      F1  show hitboxes      E  special      tap L to parry"),
                font(14.0),
                TextColor(MUTED),
            ));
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
            overlay.spawn((
                Text::new("Esc  resume      Q  main menu"),
                font(24.0),
                TextColor(TEXT),
            ));
        });
}

/// Turns hit messages into technique labels (English + romanized Korean), combo counts and
/// event call-outs (parry, counter, guard break, knockdown).
pub fn collect_hits(
    mut hits: MessageReader<HitLanded>,
    mut feed: ResMut<HudFeed>,
    library: Res<MoveLibrary>,
) {
    for hit in hits.read() {
        let i = hit.attacker.index();
        let def = library.get(hit.move_index);
        let name = match &def.korean {
            Some(korean) => format!("{}  ({korean})", def.name),
            None => def.name.clone(),
        };
        let label = match hit.outcome {
            Outcome::Hit => name,
            Outcome::Blocked => format!("Blocked: {name}"),
            Outcome::Parried => format!("Parried: {name}"),
            Outcome::GuardBreak => format!("Guard broken: {name}"),
        };
        feed.technique[i] = (label, FEED_SECONDS);
        feed.combo[i] = if hit.combo > 0 {
            (hit.combo, FEED_SECONDS)
        } else {
            (0, 0.0)
        };
        // Getting hit breaks the victim's own combo.
        feed.combo[1 - i] = (0, 0.0);
        let event = match hit.outcome {
            Outcome::Parried => Some((1 - i, "PARRY!")),
            Outcome::GuardBreak => Some((i, "GUARD BREAK!")),
            _ if hit.knockdown => Some((i, "KNOCKDOWN!")),
            _ if hit.counter => Some((i, "COUNTER HIT")),
            _ => None,
        };
        if let Some((side, text)) = event {
            feed.event[side] = (text.to_string(), FEED_SECONDS);
        }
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
    library: Res<MoveLibrary>,
    mut fills: Query<(&MeterFill, &mut Node, &mut BackgroundColor), Without<RoundPip>>,
    mut pips: Query<(&RoundPip, &mut BackgroundColor), Without<MeterFill>>,
    mut texts: ParamSet<(
        Query<&mut Text, With<TimerText>>,
        Query<&mut Text, With<RoundText>>,
        Query<&mut Text, With<BannerText>>,
        Query<&mut Text, With<SubBannerText>>,
        Query<(&TechniqueText, &mut Text, &mut TextColor)>,
        Query<(&ComboText, &mut Text)>,
        Query<(&EventText, &mut Text)>,
    )>,
    mut overlay: Query<&mut Visibility, With<PauseOverlay>>,
) {
    let dt = time.delta_secs();
    for i in 0..2 {
        feed.technique[i].1 -= dt;
        feed.combo[i].1 -= dt;
        feed.event[i].1 -= dt;
    }

    let mut by_side: [Option<&Fighter>; 2] = [None, None];
    for f in &fighters {
        by_side[f.side.index()] = Some(f);
    }
    for (fill, mut node, mut color) in &mut fills {
        let Some(f) = by_side[fill.side.index()] else {
            continue;
        };
        let (value, max, tint) = match fill.meter {
            Meter::Health => (f.health, MAX_HEALTH, HEALTH_COLOR),
            Meter::Stamina => {
                let tired = f.denied_flash > 0 || f.stamina < 20.0;
                (
                    f.stamina,
                    MAX_STAMINA,
                    if tired {
                        EXHAUSTED_COLOR
                    } else {
                        STAMINA_COLOR
                    },
                )
            }
            Meter::Ki => (
                f.ki,
                MAX_KI,
                if f.ki >= KI_READY {
                    KI_READY_COLOR
                } else {
                    KI_COLOR
                },
            ),
        };
        node.width = percent(value / max * 100.0);
        color.0 = tint;
    }

    // Special techniques announce their name while they are being performed.
    let mut special_names: [Option<String>; 2] = [None, None];
    for f in by_side.into_iter().flatten() {
        if let FighterState::Attack(attack) = f.state {
            let def = library.get(attack.move_index);
            if def.is_special() && phase_at(def, attack.frame) != AttackPhase::Recovery {
                special_names[f.side.index()] = Some(format!("{}!", def.name.to_uppercase()));
            }
        }
    }
    for (pip, mut color) in &mut pips {
        let won = state.wins[pip.side.index()] > pip.index;
        color.0 = if won {
            GOLD
        } else {
            Color::srgb(0.15, 0.12, 0.1)
        };
    }

    if let Ok(mut text) = texts.p0().single_mut() {
        text.0 = format!("{:02}", state.timer.ceil() as u32);
    }
    if let Ok(mut text) = texts.p1().single_mut() {
        text.0 = format!("ROUND {}", state.round);
    }

    let (banner, sub) = match state.phase {
        MatchPhase::Intro if state.phase_time < 0.9 => {
            (format!("ROUND {}", state.round), String::new())
        }
        MatchPhase::Intro => ("JUNBI".to_string(), "Ready".to_string()),
        MatchPhase::Fighting if state.phase_time < 0.7 => {
            ("SIJAK!".to_string(), "Begin".to_string())
        }
        MatchPhase::Fighting => (String::new(), String::new()),
        MatchPhase::RoundOver {
            winner,
            by_knockout,
        } => {
            if state.phase_time < 1.3 {
                (
                    if by_knockout { "K.O." } else { "TIME" }.to_string(),
                    "Geuman - Stop".to_string(),
                )
            } else if winner.is_some() {
                (
                    format!("{} WINS THE ROUND", side_name(winner)),
                    String::new(),
                )
            } else {
                ("DRAW ROUND".to_string(), String::new())
            }
        }
        MatchPhase::MatchOver { winner } => {
            let title = if winner.is_some() {
                format!("{} WINS!", side_name(winner))
            } else {
                "DRAW".to_string()
            };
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
        text.0 = if *remaining > 0.0 {
            name.clone()
        } else {
            String::new()
        };
        color.0 = TEXT.with_alpha(remaining.clamp(0.0, 0.4) / 0.4);
    }
    for (label, mut text) in &mut texts.p5() {
        let (count, remaining) = feed.combo[label.0.index()];
        text.0 = if count >= 2 && remaining > 0.0 {
            format!("{count} HIT COMBO")
        } else {
            String::new()
        };
    }
    for (label, mut text) in &mut texts.p6() {
        let i = label.0.index();
        let (event, remaining) = &feed.event[i];
        text.0 = match &special_names[i] {
            Some(name) => name.clone(),
            None if *remaining > 0.0 => event.clone(),
            None => String::new(),
        };
    }

    if let Ok(mut visibility) = overlay.single_mut() {
        *visibility = if virtual_time.is_paused() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}
