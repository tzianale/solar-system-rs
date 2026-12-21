# Solar System Simulator — Rust port (design)

Approved 2026-12-21.

## Intent
Rewrite the Unity `SolarSystem_Simulator` as a standalone Rust desktop app with no Unity dependency: smaller, faster, fully owned.

## Goals
- Main menu with **Explorer** and **Sandbox** modes.
- **Explorer:** opens on today's date; textured Sun + Mercury..Pluto placed by the JPL Keplerian elements (ported verbatim from `KeplerPlanetData.cs`), computed in f64. Closed orbit lines. Pause, scrub time 1 day/s .. 1 year/s, shown date. Click a planet: camera focuses it, info panel from `PlanetProperties.csv` + `PlanetDescriptions.csv`.
- **Sandbox:** starts from the real solar system (real masses, real G, SI-ish units internally, scaled for display), N-body integration. "New body" form: name, mass, diameter, color, position, velocity. Trails instead of closed loops.
- **Camera:** mouse orbit / pan / zoom; planet sizes exaggerated for visibility.
- Star skybox and planet textures reused from the Unity project's `Assets/Texture` and `Real Stars Skybox`.

## Non-goals
Unity tests, AppVeyor/SonarQube CI, the colour-picker plugin, outline shader.

## Approaches
- **Bevy 3D app (chosen):** closest to Unity's model (entities, cameras, PBR, textures); egui via `bevy_egui` for panels.
- macroquad / raylib: simpler, but more hand-rolled 3D and UI.
- 2D top-down: ~1/3 the work, but loses the 3D look of the original.

## Constraints
- Location: `games-sims/solar-system-rs`. Rust 1.100 installed.
- Physics (Kepler solver, N-body step) lives in a pure module with unit tests, independent of Bevy.

## Left to the builder
Exact scale factors, integrator choice (velocity Verlet / leapfrog suggested), UI layout details, crate versions.
