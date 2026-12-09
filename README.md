# Legendary Fists — Tang Soo Do

A 2D side-view martial arts fighting game written in Rust with the [Bevy](https://bevyengine.org) engine.
This is **Milestone 1: playable prototype** — one dojo arena, player vs. CPU, best-of-three rounds.

## Requirements

| Tool | Version used |
|------|--------------|
| Rust (stable) | 1.100.1 (Bevy 0.20 needs ≥ 1.97.1) |
| bevy | 0.20.1 (latest stable at time of writing) |
| ron | 0.12.3 |
| serde | 1.0.230 |

Install Rust with [rustup](https://rustup.rs). On Linux, Bevy also needs the usual system packages
(`libasound2-dev`, `libudev-dev`, and a Vulkan driver); see Bevy's
[Linux dependencies](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md).

## Run

```sh
cargo run            # dev build (dependencies are optimized, so it runs at full speed)
cargo run --release  # optimized build
cargo test           # unit tests: combat rules, move data, input buffer, AI, match flow
```

The first build compiles Bevy and takes a few minutes.

## Controls

| Key | Action |
|-----|--------|
| A / D | Walk left / right |
| W | Jump (hold A/D for a directional jump) |
| S | Crouch |
| L | Block (hold S + L to block low) |
| J / K | Light / heavy punch |
| U / I | Light / heavy kick |
| S + attack | Crouching technique (body punch, uppercut, low kicks) |
| Attack in the air | Jump front kick (U) / jump side kick (I) |
| Esc | Pause (Q while paused returns to the menu) |
| F1 | Show hurtboxes (green) and hitboxes (red) |

Menu: W/S to select, A/D to change CPU difficulty, Enter to confirm.

## Combat rules

- 100 health, 60-second rounds, first to 2 round wins (max 5 rounds).
- Every move has startup / active / recovery frames at a fixed 60 Hz simulation.
- Standing block stops high and mid attacks; crouching block stops mid and low. Blocked hits deal 10% chip damage.
- Crouching ducks high attacks; jumping clears low attacks.
- Attack presses are buffered for 8 frames, so inputs entered during recovery still come out.
- A connected jab chains into reverse punch / front kick / roundhouse; a body punch chains into the low kicks.

## Move data

Moves live in [`assets/data/moves.ron`](assets/data/moves.ron): damage, reach, hitbox, frame data,
stun, knockback, hit level, input and combo chains. Edit the file and restart to rebalance.
If the file is missing or invalid, the game logs a warning and uses the copy compiled into the binary.
Korean terms (`korean`, `hangul`) are optional per move, since schools differ in terminology and romanization.

## Project layout

```
src/
  main.rs        app setup and system scheduling
  states.rs      app states (main menu, fight)
  game.rs        match flow: rounds, timer, KO/time-out, pause
  moves/         move definitions and loading/validation
  combat/        pure combat rules (phases, boxes, block/hit resolution) + hit-detection system
  fighters/      fighter components, state machine, movement physics
  input/         key bindings, input buffer, player intent
  ai/            CPU opponent state machine and difficulty levels
  animation/     procedural stick-figure poses drawn with gizmos
  arena/         dojo backdrop
  ui/            main menu and fight HUD
```

Combat logic (`combat/mod.rs`, pose math in `animation/`) has no rendering dependencies and is unit-tested.

## Current limitations

- Placeholder art: fighters are procedural stick figures; no sprites, sound or music yet.
- Hangul is not rendered (the default font has no Korean glyphs); technique labels show English + romanization.
- Keys are configurable in code (`input::Controls`) but there is no settings screen yet.
- Not yet implemented: stamina, Ki, parry, specials, knockdown/recovery, throws, stance switch, dash,
  other game modes, terminology learning, belt progression, save data.

## Next milestone

Milestone 2 — combat expansion: stamina and Ki meters, perfect parry, advanced and spinning kicks,
special techniques, knockdown/recovery, and an AI that adapts to player patterns.
