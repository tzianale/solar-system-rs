# Solar System Simulator (Rust)

A Rust + [Bevy](https://bevyengine.org) port of the Unity Solar System Simulator. No Unity needed.

- **Explorer:** the Sun, the nine planets and eight major moons (the Moon, Phobos, Deimos, Io,
  Europa, Ganymede, Callisto, Titan) at their real positions for any date, with orbit lines, a time
  bar (forward/reverse, pause, real time up to 1 year/s, "Today", go to a date and time) and an
  info panel.
- **Sandbox:** real Newtonian gravity (SI units, velocity-Verlet) starting from today's solar
  system, including the Moon, the Galilean moons and Titan as real N-body bodies. Add bodies with
  any mass, size, colour, position and velocity, remove them, watch their trails, run time
  backwards, and save/load the whole sandbox. Bodies that touch merge (mass and momentum
  conserved; a swallowed Sun's light passes to whatever swallowed it). Up to 64 bodies, so saves
  from older builds with more than 64 bodies no longer load.
- **Spaceship (Sandbox):** fly it yourself from the cockpit. It moves under the real gravity of
  every body (it pulls on nothing itself), and its engine obeys the rocket equation: burning fuel
  makes it lighter, so it pushes harder as the tank empties. **Launch** puts it in a low orbit
  around the selected planet or moon (Earth if none), in the cockpit, with the clock at real time.
  Two engines: a realistic *chemical rocket* (about 7 km/s of Δv: plan burns, then speed up time)
  and a science-fiction *fusion torch* that can push for days. The cockpit shows your nose (centre),
  where you are going (⊕) and coming from (×) relative to the nearest body, and its direction (◇);
  the panel gives fuel, Δv left, altitude, speed and the orbit's low and high points, and can hold
  the nose prograde, retrograde, radial or normal. Press `C` for the outside view, which draws the
  path you will coast along (red dot: where it hits something). Touching a body destroys the ship.
  Real sizes (`R`) give the true view from orbit. The ship isn't saved with the sandbox.
- **Earth** shows city lights on its night side and a drifting cloud layer. Earth, Venus, Mars
  and Titan glow with a thin atmosphere at their sunlit limb, and the Sun glows (bloom).
- **Shadows:** moons cast eclipse shadows and Saturn's rings take the planet's shadow (Enlarged
  mode; at true size bodies are far below the shadow map's resolution). Try Go to
  `2027-08-02 10:07` with Earth selected, pause, and turn the camera to the day side: the Moon's
  shadow falls on North Africa. In Enlarged mode the Moon is drawn big and far out, so its shadow is
  oversized and touches Earth at most new moons, not only real eclipses.
- **Asteroid belt:** 3,000 asteroids between Mars and Jupiter on Kepler orbits, with the Kirkwood
  gaps Jupiter clears. They are decorative: no gravity either way.
- **Moons** keep their near side to their planet (tidally locked).
- **Labels** name every body (overlapping labels give way to the bigger body), and the **Bodies**
  list picks any body, moons listed under their planet.

## Run

```sh
cargo run --release
```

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

Flying the ship (Sandbox, after **Launch**):

| Input | Action |
|---|---|
| `W` / `S` | Pitch nose down / up |
| `A` / `D` | Yaw left / right |
| `Q` / `E` | Roll left / right |
| `Shift` / `Ctrl` | Throttle up / down |
| `Z` / `X` | Full throttle / cut engine |
| `C` | Cockpit / outside view |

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
