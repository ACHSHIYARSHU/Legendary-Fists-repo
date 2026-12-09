# Legendary Fists — Tang Soo Do

A 2D side-view martial arts fighting game written in Rust with the [Bevy](https://bevyengine.org) engine.
Milestones 1–2: one dojo arena, player vs. CPU, best-of-three rounds, with stamina, Ki, parries,
advanced kicks, special techniques, knockdowns and an adaptive CPU.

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
| L | Block (hold S + L to block low). Tap L just before a hit lands to **parry** |
| J / K | Light / heavy punch |
| U / I | Light / heavy kick |
| E | Special technique (costs Ki) |
| Forward / back + kick | Axe kick (fwd+U), side kick (fwd+I), hook kick (back+U), spinning back kick (back+I) |
| S + attack | Crouching technique (body punch, uppercut, low kicks) |
| Attack in the air | Jump front kick (U) / jump side kick (I) |
| W while knocked down | Quick rise |
| Esc | Pause (Q while paused returns to the menu) |
| F1 | Show hurtboxes (green) and hitboxes (red) |

Menu: W/S to select, A/D to change CPU difficulty, Enter to confirm.

## Combat rules

- 100 health, 60-second rounds, first to 2 round wins (max 5 rounds).
- Every move has startup / active / recovery frames at a fixed 60 Hz simulation.
- Standing block stops high and mid attacks; crouching block stops mid and low. Blocked hits deal 10% chip damage.
- Crouching ducks high attacks; jumping clears low attacks.
- Attack presses are buffered for 8 frames, so inputs entered during recovery still come out.
- A connected jab chains into reverse punch / front kick / roundhouse / hook kick; a reverse punch chains
  into side and axe kicks; a body punch chains into the low kicks. Any connected grounded normal can be
  cancelled into a special.
- Combo damage scales down 10% per hit (minimum 50%). Hitting an opponent during their attack's
  startup/active frames is a **counter hit** (+25% damage, extra stun).

### Stamina and Ki

- **Stamina** (green bar, 100): every technique costs stamina, and blocking drains it. It regenerates
  when you are not attacking (slower while guarding). Without enough stamina a technique won't come out
  (the bar flashes red). Blocking with empty stamina causes a **guard break** (long stun).
- **Ki** (blue bar, 100, notched at 25/50/75): gained by landing or blocking attacks and by parrying.
  Ki carries over between rounds of a match.

### Parry

Pressing block fresh within 6 frames of an attack landing (with the correct high/low guard) parries it:
no damage, the attacker is stunned for 30 frames, and you gain Ki and can counterattack immediately.
Parry attempts have a 30-frame cooldown, so mashing block doesn't work.

### Special techniques

| Input | Technique | Ki |
|-------|-----------|----|
| E | Iron Side Kick | 25 |
| forward + E | Dragon's Flight (leaping kick) | 50 |
| back + E | Whirlwind (two-hit spinning kick) | 50 |
| S + E | Five-Kick Combination (five hits) | 75 |

### Knockdowns

Spinning back kick, specials and clean hits on airborne fighters knock down. A downed fighter is
invulnerable, gets up after ~1 second (press W for a quicker rise), then stands through a short get-up.

## Move data

Moves live in [`assets/data/moves.ron`](assets/data/moves.ron): damage, reach, hitbox, frame data,
stun, knockback, hit level, input (button, stance, direction), combo chains, stamina cost,
Ki gain/cost, hit count, knockdown, spin, travel, launch and landing lag. Edit the file and restart to rebalance.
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
  ai/            CPU opponent: state machine, difficulty, parry/punish/anti-air, player profiling
  animation/     procedural stick-figure poses drawn with gizmos
  arena/         dojo backdrop
  ui/            main menu and fight HUD
```

Combat logic (`combat/mod.rs`, pose math in `animation/`) has no rendering dependencies and is unit-tested.
`combat/systems.rs` also has CPU-vs-CPU soak tests that run full matches through the real systems.

## CPU opponent

Difficulty sets reaction time, block/parry chance, aggression, and how often the CPU punishes whiffs,
answers jump-ins and spends Ki. During a match it tracks your habits: if you block a lot it mixes in
more low and overhead attacks; if you jump a lot it anti-airs more; if you attack low it guards low.
It plays more cautiously when low on stamina and presses an exhausted opponent.

## Current limitations

- Placeholder art: fighters are procedural stick figures; no sprites, sound or music yet.
- Hangul is not rendered (the default font has no Korean glyphs); technique labels show English + romanization.
- Keys are configurable in code (`input::Controls`) but there is no settings screen yet.
- Not yet implemented: throws, stance switch, dash/dodge, other game modes, terminology learning,
  belt progression, save data.

## Next milestone

Milestone 3 — tournament mode: multiple opponents with distinct styles, a bracket and progression.
