# Solar System Simulator (Rust)

A Rust + [Bevy](https://bevyengine.org) port of the Unity Solar System Simulator. No Unity needed.

- **Explorer:** the Sun and the nine planets at their real positions for any date (JPL Keplerian
  elements), with orbit lines, a time bar (pause, 1 day/s to 1 year/s, "Today", go to a date) and
  an info panel for the selected planet.
- **Sandbox:** real Newtonian gravity (SI units, velocity-Verlet) starting from today's solar
  system. Add bodies with any mass, size, colour, position and velocity, remove them, and watch
  their trails.

## Run

```sh
cargo run --release
```

All images are compiled into the binary, so `target/release/solar-system` can be copied anywhere
and run on its own (about 100 MB).

Optional flags: `--explorer` / `--sandbox` (skip the menu), `--focus Mars` (start following a body),
`--speed 30` (days per second), `--screenshot out.png` (save a screenshot after ~6 s and quit),
`--drive script.txt` (replay scripted clicks and keys, see `src/drive.rs`).

This build turns off Bevy's audio and gamepad features, so it needs no ALSA or udev headers.

## Controls

| Input | Action |
|---|---|
| Left-drag | Orbit the camera |
| Right-drag | Pan |
| Mouse wheel | Zoom |
| Click a body / keys `0`–`9` | Select and follow (Sun, Mercury … Pluto) |
| Backspace | Stop following |
| Esc | Back to the menu |

## Scale

Distances are true to scale (1 AU = 100 world units). Body sizes are exaggerated
(`2 × cbrt(radius / Earth radius)`), and the Sun is drawn smaller than it really is, or nothing else
would be visible.

## Tests

```sh
cargo test
```

The tests cover the Kepler solver and planet positions, the N-body integrator (energy conservation,
circular orbits, coincident bodies), CSV parsing, the Sandbox form validation, state switching and
click selection.

## Credits

- Planet and Moon textures: [Solar System Scope](https://www.solarsystemscope.com/textures/), CC BY 4.0.
- Other moon surfaces (Io, Europa, Ganymede, Callisto, Titan, Phobos, Deimos): procedurally generated, stylised.
- Orbital elements: E. M. Standish, JPL, "Keplerian Elements for Approximate Positions of the Major Planets".
- Star skybox and planet texts: carried over from the original Unity project (Team-42, ZHAW).
