//! Saving and loading the Sandbox: one JSON file in the user's data folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Format version written into every save.
pub const SAVE_VERSION: u32 = 1;
/// Most bodies a save may hold.
pub const MAX_SAVED_BODIES: usize = crate::sandbox::MAX_BODIES;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SavedBody {
    pub name: String,
    /// A real body (gets its texture and facts) rather than a user-made one.
    pub builtin: bool,
    /// sRGB colour, 0–1.
    pub color: [f32; 3],
    pub radius_km: f64,
    pub mass_kg: f64,
    /// Position (m) and velocity (m/s), simulation axes.
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    /// Index of the planet this moon orbits, in `bodies`.
    pub parent: Option<usize>,
    /// Carries the star's light (the Sun, or whatever swallowed it). Older saves lack it:
    /// then the real Sun shines as usual.
    #[serde(default)]
    pub star: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SandboxSave {
    pub version: u32,
    pub days_since_j2000: f64,
    pub bodies: Vec<SavedBody>,
}

/// Check a save the same way the New body form checks input.
pub fn validate(save: &SandboxSave) -> Result<(), String> {
    use crate::physics::nbody::AU_M;
    use crate::sandbox::{LIGHT_SPEED_M_S, MAX_DISTANCE_AU, MAX_MASS_KG, MAX_RADIUS_KM};
    if save.version != SAVE_VERSION {
        return Err(format!(
            "Save is format {}, this app reads format {SAVE_VERSION}",
            save.version
        ));
    }
    if !save.days_since_j2000.is_finite() || save.days_since_j2000.abs() > 1e8 {
        return Err("Save has an invalid date".into());
    }
    if save.bodies.is_empty() || save.bodies.len() > MAX_SAVED_BODIES {
        return Err(format!("Save must hold 1–{MAX_SAVED_BODIES} bodies"));
    }
    let n = save.bodies.len();
    for (i, b) in save.bodies.iter().enumerate() {
        let bad = |what: &str| Err(format!("Body {} (\"{}\"): {what}", i + 1, b.name.trim()));
        let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if b.name.trim().is_empty() {
            return bad("no name");
        }
        if !(b.mass_kg.is_finite() && b.mass_kg > 0.0 && b.mass_kg <= MAX_MASS_KG) {
            return bad("mass out of range");
        }
        if !(b.radius_km.is_finite() && b.radius_km > 0.0 && b.radius_km < MAX_RADIUS_KM) {
            return bad("radius out of range");
        }
        if !b.pos.iter().all(|x| x.is_finite()) || len(b.pos) > MAX_DISTANCE_AU * AU_M {
            return bad("position out of range");
        }
        if !b.vel.iter().all(|x| x.is_finite()) || len(b.vel) >= LIGHT_SPEED_M_S {
            return bad("velocity out of range");
        }
        if !b.color.iter().all(|c| (0.0..=1.0).contains(c)) {
            return bad("invalid colour");
        }
        if b.parent.is_some_and(|p| p >= n || p == i) {
            return bad("invalid parent");
        }
        // Moons orbit planets only: a parent must not itself be a moon (no chains or loops).
        if b.parent.is_some_and(|p| save.bodies[p].parent.is_some()) {
            return bad("its parent is itself a moon");
        }
    }
    Ok(())
}

/// Where the save lives: the platform data folder, then `solar-system-sim/sandbox.json`.
pub fn default_path() -> Option<PathBuf> {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local/share")))
    }?;
    Some(base.join("solar-system-sim").join("sandbox.json"))
}

/// Write the save, refusing (and leaving any existing save alone) if Load would reject it.
pub fn write(path: &Path, save: &SandboxSave) -> Result<(), String> {
    validate(save).map_err(|e| format!("Can't save: {e}"))?;
    let json = serde_json::to_string_pretty(save).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    }
    // Write beside the target, then rename, so a crash never leaves half a save.
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Could not save {}: {e}", path.display()))
}

pub fn read(path: &Path) -> Result<SandboxSave, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err("No saved sandbox yet".into());
        }
        Err(e) => return Err(format!("Could not read {}: {e}", path.display())),
    };
    let save: SandboxSave =
        serde_json::from_str(&text).map_err(|e| format!("Save file is damaged: {e}"))?;
    validate(&save)?;
    Ok(save)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(name: &str) -> SavedBody {
        SavedBody {
            name: name.into(),
            builtin: false,
            color: [1.0, 0.5, 0.2],
            radius_km: 1000.0,
            mass_kg: 1e22,
            pos: [1e11, 0.0, 2e10],
            vel: [0.0, 0.0, -3e4],
            parent: None,
            star: false,
        }
    }

    fn save() -> SandboxSave {
        let mut moon = body("Moonlet");
        moon.parent = Some(0);
        SandboxSave {
            version: SAVE_VERSION,
            days_since_j2000: 9800.5,
            bodies: vec![body("Rogue"), moon],
        }
    }

    fn temp_file(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "solar-system-save-test-{}-{tag}/sandbox.json",
            std::process::id()
        ))
    }

    #[test]
    fn save_round_trips_through_a_file() {
        let path = temp_file("roundtrip");
        write(&path, &save()).unwrap();
        assert_eq!(read(&path).unwrap(), save());
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn awkward_floats_round_trip_exactly() {
        let mut s = save();
        s.days_since_j2000 = 9851.052556882061;
        s.bodies[0].pos = [0.1 + 0.2, 1.0 / 3.0, -2.718281828459045e11];
        let path = temp_file("floats");
        write(&path, &s).unwrap();
        assert_eq!(read(&path).unwrap(), s);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn invalid_save_is_refused_and_the_old_save_kept() {
        let path = temp_file("refuse");
        write(&path, &save()).unwrap();
        let mut bad = save();
        bad.bodies[0].mass_kg = 1.00002e35; // e.g. after merging into a 1e35 kg body
        let err = write(&path, &bad).unwrap_err();
        assert!(err.contains("mass"), "{err}");
        assert_eq!(read(&path).unwrap(), save(), "previous save untouched");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn missing_file_says_no_save_yet() {
        let err = read(&temp_file("missing")).unwrap_err();
        assert!(err.contains("No saved sandbox"), "{err}");
    }

    #[test]
    fn garbage_file_is_rejected() {
        let path = temp_file("garbage");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        assert!(read(&path).is_err());
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn bad_saves_are_rejected() {
        type Spoil = Box<dyn Fn(&mut SandboxSave)>;
        let cases: Vec<(&str, Spoil)> = vec![
            ("version", Box::new(|s| s.version = 99)),
            ("nan date", Box::new(|s| s.days_since_j2000 = f64::NAN)),
            ("no bodies", Box::new(|s| s.bodies.clear())),
            (
                "too many",
                Box::new(|s| s.bodies = vec![body("x"); MAX_SAVED_BODIES + 1]),
            ),
            ("nan pos", Box::new(|s| s.bodies[0].pos[1] = f64::NAN)),
            ("far", Box::new(|s| s.bodies[0].pos[0] = 1e30)),
            ("zero mass", Box::new(|s| s.bodies[0].mass_kg = 0.0)),
            ("huge mass", Box::new(|s| s.bodies[0].mass_kg = 1e40)),
            ("faster than light", Box::new(|s| s.bodies[0].vel[0] = 4e8)),
            ("zero radius", Box::new(|s| s.bodies[0].radius_km = 0.0)),
            ("empty name", Box::new(|s| s.bodies[0].name = "  ".into())),
            (
                "parent out of range",
                Box::new(|s| s.bodies[1].parent = Some(7)),
            ),
            ("own parent", Box::new(|s| s.bodies[1].parent = Some(1))),
            (
                "moon of a moon",
                Box::new(|s| {
                    s.bodies.push(body("Sub"));
                    s.bodies[2].parent = Some(1);
                }),
            ),
            ("parent loop", Box::new(|s| s.bodies[0].parent = Some(1))),
            ("bad colour", Box::new(|s| s.bodies[0].color[0] = f32::NAN)),
        ];
        assert!(validate(&save()).is_ok());
        for (label, spoil) in cases {
            let mut s = save();
            spoil(&mut s);
            assert!(validate(&s).is_err(), "{label} should be rejected");
        }
    }

    #[test]
    fn default_path_is_in_a_data_folder() {
        let p = default_path().expect("a data folder on this machine");
        assert!(
            p.ends_with("solar-system-sim/sandbox.json"),
            "{}",
            p.display()
        );
    }
}
