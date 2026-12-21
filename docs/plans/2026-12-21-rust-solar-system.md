# Solar System Simulator (Rust) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Bevy desktop app with Explorer (JPL Kepler positions by date) and Sandbox (real-unit N-body gravity) modes, porting the Unity `SolarSystem_Simulator`.

**Architecture:** A pure `physics` module (no Bevy) holds the Kepler solver, planet data and N-body integrator, fully unit-tested. A `data` module parses the reused CSVs. Bevy plugins (`menu`, `scene`, `explorer`, `sandbox`, `camera`, `ui`) are thin layers over those, switched by an `AppState` enum.

**Tech Stack:** Rust 1.100 (edition 2024), bevy 0.20.1, glam 0.33, bevy_egui 0.43.2, bevy_panorbit_camera 0.36.0, chrono 0.4.

**Spec:** `docs/specs/2026-12-21-rust-solar-system-design.md`

## Global Constraints

- Crate root: `/home/Shilahunter/Projects/games-sims/solar-system-rs`, binary name `solar-system`.
- No Unity dependency; assets are copied into `assets/` (not referenced from the Unity tree at runtime).
- All orbital/physics math in `f64`; convert to `f32` only when writing `Transform`.
- Units: Kepler output in AU; Sandbox internal state in metres, kg, seconds. G = 6.674_30e-11. 1 AU = 1.495_978_707e11 m.
- Display scale: 1 AU = `AU_TO_WORLD = 100.0` world units (constant in `src/scale.rs`).
- Planet render radius exaggerated: `render_radius = (radius_km / 6378.0).cbrt() * 2.0` world units; Sun fixed at 8.0.
- Explorer time rate range: 1 day/s .. 365.25 days/s (log slider), default 1 day/s, starts at today's UTC date.
- `physics` and `data` modules must not import `bevy`.

## Review Focus

1. **Time far from J2000 (e.g. year 1800 / 2200):** Explorer must still produce finite positions with e < 1; test `kepler_far_dates_finite` in Task 2.
2. **Mean anomaly negative or > 360°:** solver must normalise to (-180,180] before iterating (C# used `%` which keeps sign); test `solve_kepler_handles_negative_m` in Task 2.
3. **Two sandbox bodies at the same position (user-added overlap):** acceleration must not become NaN/inf; softening ε = 1e6 m; test `nbody_coincident_bodies_finite` in Task 3.
4. **CSV with BOM and stray whitespace (the real files start with U+FEFF):** parser must strip BOM and trim fields; test `parse_properties_with_bom` in Task 4.
5. **Invalid New-body form input (empty name, mass ≤ 0, diameter ≤ 0, non-numeric):** form shows an error and spawns nothing (mirrors `CelestialBodyGenerator` validation); test `validate_new_body_rejects` in Task 8.

---

### Task 1: Scaffold crate and copy assets

**Files:**
- Create: `Cargo.toml`, `src/main.rs`, `src/lib.rs`, `src/scale.rs`, `.gitignore`, `README.md`
- Create: `assets/textures/*` (copied), `assets/skybox/*`, `assets/data/PlanetProperties.csv`, `assets/data/PlanetDescriptions.csv`

**Interfaces:**
- Produces: `pub const AU_TO_WORLD: f64 = 100.0;` `pub fn render_radius(radius_km: f64) -> f32` in `src/scale.rs`; lib modules declared `pub mod physics; pub mod data; pub mod scale;` (others added by later tasks).

- [ ] **Step 1:** `git init`, `cargo init --name solar-system`; set `edition = "2024"`; add deps at exact versions above (bevy default features); add `[profile.dev.package."*"] opt-level = 3`.
- [ ] **Step 2:** Copy from `../SolarSystem_Simulator/Assets/`: `Texture/2k_*.jpg|png` → `assets/textures/`, `Real Stars Skybox/StarSkybox04/*.png` → `assets/skybox/`, `Resources/Planet*.csv` → `assets/data/`.
- [ ] **Step 3:** Test in `src/scale.rs`: `render_radius(6378.0) == 2.0`; `render_radius(69911.0)` between 4.4 and 4.5.
- [ ] **Step 4:** `cargo test` → PASS; `cargo run` opens an empty window.
- [ ] **Step 5:** Commit `scaffold crate and assets` (include `docs/`).

### Task 2: Kepler model (Explorer physics)

**Files:** Create `src/physics/mod.rs`, `src/physics/kepler.rs`, `src/physics/planets.rs`

**Interfaces:**
- Produces:
  - `pub struct KeplerElements { pub elements: [f64; 6], pub rates: [f64; 6], pub extra: Option<[f64; 4]> }` (order a, e, I, L, ϖ, Ω — as in `KeplerPlanetData.cs`)
  - `pub fn planet_table() -> &'static [(&'static str, KeplerElements)]` — Mercury..Pluto, values copied verbatim from `KeplerPlanetData.cs`.
  - `pub fn solve_kepler(m_deg: f64, e: f64) -> f64` → eccentric anomaly E in degrees.
  - `pub fn heliocentric_position(el: &KeplerElements, days_since_j2000: f64) -> DVec3` — AU, ecliptic frame mapped to Bevy Y-up as `(x, z_ecl, -y_ecl)` (equivalent to the C# 90° X rotation). `DVec3` is `glam::DVec3` from a direct `glam = "0.33"` dependency (same version Bevy 0.20.1 uses).
  - `pub fn orbital_period_days(a_au: f64) -> f64` = 365.25 · a^1.5.
  - `pub fn days_since_j2000(date: chrono::DateTime<Utc>) -> f64` (J2000 = 2000-01-01T12:00:00Z).
- Algorithm: per JPL "Keplerian Elements for Approximate Positions" (same as `ComputePlanetPosition`), T = d/36525, M = L − ϖ + bT² + c·cos(fT) + s·sin(fT), normalise M to (-180,180], Newton iterate to |ΔE| < 1e-10 (max 20 iters).

- [ ] **Step 1: Failing tests** in `kepler.rs`:
  - `solve_kepler_circular`: `solve_kepler(37.0, 0.0) == 37.0` (±1e-9).
  - `solve_kepler_handles_negative_m`: for M=-170, e=0.2, result satisfies `E - e*sin(E) == M` (degrees form, ±1e-8).
  - `earth_at_j2000`: |pos| between 0.983 and 0.984 AU at d=0 (Earth near perihelion).
  - `earth_returns_after_one_year`: distance between pos(0) and pos(365.256) < 0.002 AU.
  - `mars_radius_bounds`: over 700 days sampled, every |pos| within [1.38, 1.67] AU.
  - `kepler_far_dates_finite`: all 9 planets at d = ±73050 (±200 yr) are finite.
  - `days_since_j2000_epoch`: `2000-01-01T12:00Z` → 0.0; `2000-01-02T12:00Z` → 1.0.
- [ ] **Step 2:** `cargo test physics::kepler` → FAIL (unresolved).
- [ ] **Step 3:** Implement per Interfaces.
- [ ] **Step 4:** `cargo test physics::kepler` → PASS.
- [ ] **Step 5:** Commit `kepler model`.

### Task 3: N-body integrator (Sandbox physics)

**Files:** Create `src/physics/nbody.rs`

**Interfaces:**
- Produces:
  - `pub struct Body { pub pos: DVec3, pub vel: DVec3, pub mass: f64 }` (SI)
  - `pub const G: f64 = 6.674_30e-11; pub const SOFTENING_M: f64 = 1.0e6;`
  - `pub fn step(bodies: &mut [Body], dt: f64)` — velocity Verlet (kick-drift-kick), acceleration `G m r / (|r|² + ε²)^{3/2}`.
  - `pub fn total_energy(bodies: &[Body]) -> f64`
  - `pub fn solar_system_initial(date_days_since_j2000: f64) -> Vec<(String, Body)>` — Sun at origin, planets at Kepler positions (×AU m), velocity by central difference of Kepler positions over ±0.5 day; masses hardcoded here (kg): Sun 1.989e30, Mercury 3.301e23, Venus 4.867e24, Earth 5.972e24, Mars 6.417e23, Jupiter 1.898e27, Saturn 5.683e26, Uranus 8.681e25, Neptune 1.024e26, Pluto 1.303e22.
- [ ] **Step 1: Failing tests:**
  - `two_body_circular_orbit_stays_circular`: Sun + Earth-mass at 1 AU with v = √(GM/r), dt = 3600 s, 1 year → radius within 0.1% of 1 AU.
  - `energy_conserved_solar_system`: `solar_system_initial(0)`, dt = 3600, 10 years → |ΔE/E| < 1e-5.
  - `nbody_coincident_bodies_finite`: two bodies at same pos, one step → all finite.
  - `initial_earth_speed`: Earth speed in `solar_system_initial(0)` within 29.0–30.5 km/s.
- [ ] **Step 2:** run → FAIL. **Step 3:** implement. **Step 4:** run → PASS.
- [ ] **Step 5:** Commit `n-body integrator`.

### Task 4: CSV planet info

**Files:** Create `src/data.rs`

**Interfaces:**
- Produces: `pub struct PlanetInfo { pub name: String, pub kind: String, pub description: String, pub properties: Vec<(String, String)> }`; `pub fn parse_info(properties_csv: &str, descriptions_csv: &str) -> Vec<PlanetInfo>`. Separator `;`, header row gives property labels (skip "Planet Name"), strip leading U+FEFF, trim fields, replace `_` with space in values (`1.999E+30_kg` → `1.999E+30 kg`), `null` → `—`.
- [ ] **Step 1: Failing tests** (use `include_str!("../assets/data/…")` for the real-file test):
  - `parse_properties_with_bom`: string starting `"\u{feff}Planet Name;Mass\nSun;1_kg\n"` → one entry, name `Sun`, properties `[("Mass","1 kg")]`.
  - `real_files_have_all_bodies`: Sun + 9 planets present, Earth description non-empty.
- [ ] **Steps 2–4:** FAIL → implement → PASS. **Step 5:** Commit `planet info csv`.

### Task 5: App shell, states, main menu

**Files:** Create `src/app.rs`, `src/menu.rs`; modify `src/main.rs`

**Interfaces:**
- Produces: `#[derive(States)] pub enum AppState { #[default] Menu, Explorer, Sandbox }`; `pub fn build_app() -> App` (DefaultPlugins with window title "Solar System Simulator", EguiPlugin, all game plugins). `MenuPlugin` draws an egui centered window with buttons **Explorer**, **Sandbox**, **Quit**. `Esc` in Explorer/Sandbox returns to Menu; every mode entity gets `DespawnOnExit(state)` so leaving cleans up.
- [ ] **Step 1:** Test `menu_to_explorer_transition` using `App::new()` + `MinimalPlugins` + `StatesPlugin`: set `NextState(Explorer)`, `app.update()` twice, assert state is Explorer.
- [ ] **Steps 2–4:** FAIL → implement → PASS; `cargo run` shows menu, buttons switch state.
- [ ] **Step 5:** Commit `app shell and menu`.

### Task 6: Shared 3D scene — bodies, skybox, camera

**Files:** Create `src/scene.rs`, `src/camera.rs`

**Interfaces:**
- Consumes: `planet_table()`, `render_radius`, `AppState`.
- Produces:
  - `#[derive(Component)] pub struct BodyMarker { pub name: String }`
  - `#[derive(Resource)] pub struct Selected(pub Option<Entity>)`
  - `pub fn spawn_body(commands, meshes, materials, assets, name: &str, radius_world: f32, color: Color, texture: Option<&str>) -> Entity` — UV sphere; Sun uses emissive material + `PointLight` (shadows off, range large); Saturn additionally gets a ring quad with `2k_saturn_ring_alpha.png`, alpha-blended.
  - `pub fn spawn_skybox(...)` — cube map built from the 6 `assets/skybox/StarSkybox04*.png` faces (stack into one image with `reinterpret_stacked_2d_as_array(6)` + cube view).
  - `CameraPlugin`: `PanOrbitCamera` on a `Camera3d`; on click (MeshPickingPlugin `Pointer<Click>` on BodyMarker) set `Selected` and tween camera focus to that body over 0.5 s; while selected, focus follows the body each frame. Camera spawned per mode, despawned on exit.
- Texture mapping: name → `2k_<lowercase>.jpg`, Venus → `2k_venus_surface.jpg`, Earth → `2k_earth_daymap.jpg`.
- [ ] **Step 1:** Test `texture_path_for_names` for a `fn texture_path(name:&str)->Option<String>` helper: Venus/Earth special cases, `Custom` → None.
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** Manual check: temporary run in Explorer shows Sun + skybox, orbit/pan/zoom work. Commit `shared scene and camera`.

### Task 7: Explorer mode

**Files:** Create `src/explorer.rs`

**Interfaces:**
- Consumes: Tasks 2, 6.
- Produces: `#[derive(Resource)] pub struct SimClock { pub days_since_j2000: f64, pub days_per_sec: f64, pub paused: bool }` (also used by Sandbox for its own time readout); `pub fn advance(clock: &mut SimClock, dt_secs: f64)`.
- Behaviour: on enter, clock = now (UTC), rate 1 day/s. Each frame position = `heliocentric_position(...) * AU_TO_WORLD`. Self-rotation: rotate about local Y by `360°/sidereal_day_hours` scaled with sim time (sidereal days hard-coded per planet, hours: Mercury 1407.6, Venus −5832.5, Earth 23.93, Mars 24.62, Jupiter 9.93, Saturn 10.66, Uranus −17.24, Neptune 16.11, Pluto −153.3); axial tilt (deg): 0.03, 177.4, 23.44, 25.19, 3.13, 26.73, 97.77, 28.32, 122.53. Orbit lines: 360-point closed polyline of one `orbital_period_days(a)` drawn via `Gizmos::linestrip` in the planet's texture-average color (compute once from image on load; fallback grey).
- egui bottom bar: date (`%Y-%m-%d`), ⏯ pause, log slider 1..365.25 days/s, "Today" button, date picker text field (YYYY-MM-DD, invalid → red border, ignored).
- [ ] **Step 1:** Tests: `advance_respects_pause` (paused → unchanged), `advance_scales_by_rate` (rate 10, dt 0.5 → +5 days).
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** Manual: `cargo run`, Explorer shows 9 planets on orbits; at rate 365 Earth completes a loop in ~1 s. Commit `explorer mode`.

### Task 8: Sandbox mode

**Files:** Create `src/sandbox.rs`

**Interfaces:**
- Consumes: Tasks 3, 6, `SimClock` (Task 7).
- Produces: `#[derive(Resource)] pub struct SandboxWorld { pub names: Vec<String>, pub bodies: Vec<Body>, pub entities: Vec<Entity> }`; `pub struct NewBodyForm { name, mass_kg, diameter_km, color: [f32;3], pos_au: [f64;3], vel_kms: [f64;3] }` (all text fields as `String`); `pub fn validate_new_body(form: &NewBodyForm) -> Result<(String, Body, f64 /*diameter km*/), String>`.
- Behaviour: on enter, `solar_system_initial(now)`. Fixed substeps: dt_phys = 3600 s, run `ceil(days_per_sec*86400*frame_dt / 3600)` substeps per frame (cap 2000). Trails: ring buffer of last 2000 world positions per body sampled every 6 sim-hours, drawn with gizmos, fading alpha. egui side panel "New body" with form + **Add** button; error text in red on `Err`. Clicking a body shows mass/speed/distance-to-Sun live.
- [ ] **Step 1: Tests** — `validate_new_body_rejects`: empty name, mass "0", diameter "-1", mass "abc" each → `Err`; valid form (Earth-like at 1.5 AU) → `Ok` with pos.x == 1.5 AU in metres.
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** Manual: add a 1e29 kg body near Jupiter and see orbits perturbed. Commit `sandbox mode`.

### Task 9: Info panel and polish

**Files:** Create `src/ui.rs`; modify `README.md`

**Interfaces:** Consumes `Selected`, `Vec<PlanetInfo>` as `#[derive(Resource)] PlanetInfoDb`.
- Behaviour: when `Selected` is a known planet, right-side egui panel with name, type, description (wrapped), properties table. Unknown (sandbox-added) bodies show live stats only. Close button clears `Selected`. README: build/run instructions, controls (LMB orbit, RMB pan, wheel zoom, click select, Esc menu), credit for textures (Solar System Scope, CC BY 4.0) and JPL elements.
- [ ] **Step 1:** Test `info_lookup_case_insensitive` for `PlanetInfoDb::get(&self, name) -> Option<&PlanetInfo>`.
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** `cargo clippy -- -D warnings` clean, `cargo test` all PASS, `cargo build --release` OK. Commit `info panel and readme`.
