# solar-system-rs

The solar system at its real positions for any date, and a sandbox with real Newtonian gravity.
Written in Rust with [Bevy](https://bevyengine.org): a rewrite of the Unity semester project
[SolarSystem_Simulator](https://github.com/tzianale/SolarSystem_Simulator) that needs no Unity.

**Project page:** [tzialexis.ch/projects/solar-system-rs](https://tzialexis.ch/projects/solar-system-rs/)
(live orrery and a small gravity sandbox in the browser)

![The Explorer: the inner solar system with orbit lines, labels and the time bar](docs/screenshots/overview.jpg)

| | |
|---|---|
| ![The Moon's shadow on North Africa, 2 August 2027](docs/screenshots/eclipse.jpg) | ![Saturn's rings in the planet's shadow](docs/screenshots/saturn.jpg) |
| ![Jupiter and the Galilean moons](docs/screenshots/jupiter.jpg) | ![The Sandbox with the New body form](docs/screenshots/sandbox.jpg) |

## Features

- **Explorer:** the Sun, the nine planets and eight major moons (the Moon, Phobos, Deimos, Io,
  Europa, Ganymede, Callisto, Titan) at their real positions for any date, with orbit lines, a time
  bar (forward/reverse, pause, 1 day/s to 1 year/s, "Today", go to a date) and an info panel.
- **Sandbox:** real Newtonian gravity (SI units, velocity-Verlet) starting from today's solar
  system, including the Moon, the Galilean moons and Titan as real N-body bodies. Add bodies with
  any mass, size, colour, position and velocity, remove them, watch their trails, run time
  backwards, and save/load the whole sandbox. Bodies that touch merge (mass and momentum
  conserved; a swallowed Sun's light passes to whatever swallowed it). Up to 64 bodies, so saves
  from older builds with more than 64 bodies no longer load.
- **Earth** shows city lights on its night side and a drifting cloud layer. Earth, Venus, Mars
  and Titan glow with a thin atmosphere at their sunlit limb, and the Sun glows (bloom).
- **Shadows:** moons cast eclipse shadows and Saturn's rings take the planet's shadow (Enlarged
  mode; at true size bodies are far below the shadow map's resolution). Try Go to
  `2027-08-02 10:07` with Earth selected, pause, and turn the camera to the day side: the Moon's
  shadow falls on North Africa. In Enlarged mode the Moon is drawn big and far out, so its shadow is
  oversized and touches Earth at most new moons, not only real eclipses.
- **Moons** keep their near side to their planet (tidally locked).
- **Labels** name every body (overlapping labels give way to the bigger body), and the **Bodies**
  list picks any body, moons listed under their planet.

## Run

You need stable Rust (edition 2024, so 1.85 or newer) and a GPU with Vulkan, Metal or DX12.

```sh
git clone https://github.com/tzianale/solar-system-rs
cd solar-system-rs
cargo run --release
```

The first release build takes a few minutes (fat LTO). On Linux you also need the usual Bevy
system libraries (Wayland/X11 and Vulkan; see Bevy's
[Linux dependencies](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md)).

All images are compiled into the binary, so `target/release/solar-system` can be copied anywhere
and run on its own (about 73 MB).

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
| `Space` | Pause / play |
| `T` | Run time forward / backward |
| `R` | Real sizes on / off |
| `L` | Name labels on / off |
| `B` | Bodies list |
| Esc | Back to the menu |

## Scale

Distances are true to scale (1 AU = 100 world units). By default body sizes are exaggerated
(`2 × cbrt(radius / Earth radius)`), the Sun is drawn smaller than it really is, and moons are pushed
out so they clear their enlarged planet. Tick **Real sizes** (or press `R`) for true scale: bodies
and moon distances exactly to scale, with the camera reframing the selected body. The scene is
re-centred on whatever you select, so even 11 km Phobos renders crisply at true size.

## Saves

Sandbox → **Save** writes one slot to your data folder (`~/.local/share/solar-system-sim/sandbox.json`
on Linux, `%APPDATA%` on Windows, `~/Library/Application Support` on macOS). Save and Load apply the
same limits as the New body form: a sandbox that has outgrown them (say, bodies merged past the
mass limit) is not saved, and the previous save is kept. Load checks the file before replacing the
sandbox.

## Tests

```sh
cargo test
```

The tests cover the Kepler solver, planet and moon positions, the N-body integrator (energy
conservation, moons staying bound for a year, running backwards, collisions and merging), CSV parsing
and readable numbers, Sandbox form and save-file validation, save/load round trips, labels and the
body list, state switching, keys and click selection.

## Credits

- Planet and Moon textures: [Solar System Scope](https://www.solarsystemscope.com/textures/), CC BY 4.0.
- Other moon surfaces (Io, Europa, Ganymede, Callisto, Titan, Phobos, Deimos): procedurally generated, stylised.
- Orbital elements: E. M. Standish, JPL, "Keplerian Elements for Approximate Positions of the Major Planets".
- Star skybox and planet texts: carried over from the original Unity project (Team-42, ZHAW).

## License

The code is under the [MIT License](LICENSE). The planet and Moon textures in `assets/textures` keep
their own licence (Solar System Scope, CC BY 4.0, see Credits).
