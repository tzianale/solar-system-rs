//! Scripted input for end-to-end checks (`--drive script.txt`).
//!
//! Each line is `<seconds> <action> [args]`, run in order once that much time has passed:
//! `click X Y` (logical pixels), `type TEXT`, `key NAME [COUNT]` (Enter, Escape, Backspace,
//! Digit3, ...), `shot PATH`, `orbit YAW PITCH` (turn the camera, degrees), `quit`. The events go through the same message queues winit
//! feeds, so egui and mesh picking see them as real mouse and keyboard input.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{CursorMoved, PrimaryWindow, WindowEvent};

#[derive(Debug, Clone)]
enum Action {
    Click(Vec2),
    Release,
    Type(String),
    Key(KeyCode, Key, u32),
    /// Press (true) or release (false) a key, to hold it in between.
    Hold(KeyCode, Key, bool),
    Shot(String),
    /// Turn the camera by (yaw, pitch) degrees.
    Orbit(f32, f32),
    Quit,
}

#[derive(Resource)]
pub struct DriveScript {
    steps: Vec<(f32, Action)>,
    next: usize,
}

fn parse_key(name: &str) -> Option<(KeyCode, Key)> {
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    let letter = |code: KeyCode, c: &str| (code, Key::Character(c.into()));
    Some(match name {
        "Enter" => (KeyCode::Enter, Key::Enter),
        "Escape" => (KeyCode::Escape, Key::Escape),
        "Backspace" => (KeyCode::Backspace, Key::Backspace),
        "Space" => (KeyCode::Space, Key::Space),
        "KeyR" => letter(KeyCode::KeyR, "r"),
        "KeyT" => letter(KeyCode::KeyT, "t"),
        "KeyL" => letter(KeyCode::KeyL, "l"),
        "KeyB" => letter(KeyCode::KeyB, "b"),
        "KeyW" => letter(KeyCode::KeyW, "w"),
        "KeyA" => letter(KeyCode::KeyA, "a"),
        "KeyS" => letter(KeyCode::KeyS, "s"),
        "KeyD" => letter(KeyCode::KeyD, "d"),
        "KeyQ" => letter(KeyCode::KeyQ, "q"),
        "KeyE" => letter(KeyCode::KeyE, "e"),
        "KeyZ" => letter(KeyCode::KeyZ, "z"),
        "KeyX" => letter(KeyCode::KeyX, "x"),
        "KeyC" => letter(KeyCode::KeyC, "c"),
        "ShiftLeft" => (KeyCode::ShiftLeft, Key::Shift),
        "ControlLeft" => (KeyCode::ControlLeft, Key::Control),
        _ => {
            let d: usize = name.strip_prefix("Digit")?.parse().ok()?;
            (*DIGITS.get(d)?, Key::Character(d.to_string().into()))
        }
    })
}

impl DriveScript {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut steps = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(3, ' ');
            let bad = || format!("line {}: {line}", n + 1);
            let t: f32 = parts.next().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
            let action = parts.next().ok_or_else(bad)?;
            let rest = parts.next().unwrap_or("");
            match action {
                "click" => {
                    let xy: Vec<f32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
                    let [x, y] = xy[..] else { return Err(bad()) };
                    steps.push((t, Action::Click(Vec2::new(x, y))));
                    steps.push((t + 0.1, Action::Release));
                }
                "type" => steps.push((t, Action::Type(rest.to_string()))),
                "key" => {
                    let mut it = rest.split(' ');
                    let (code, key) = it.next().and_then(parse_key).ok_or_else(bad)?;
                    let count = it.next().and_then(|c| c.parse().ok()).unwrap_or(1);
                    steps.push((t, Action::Key(code, key, count)));
                }
                "hold" | "release" => {
                    let (code, key) = parse_key(rest).ok_or_else(bad)?;
                    steps.push((t, Action::Hold(code, key, action == "hold")));
                }
                "shot" => steps.push((t, Action::Shot(rest.to_string()))),
                "orbit" => {
                    let v: Vec<f32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
                    let [yaw, pitch] = v[..] else {
                        return Err(bad());
                    };
                    steps.push((t, Action::Orbit(yaw, pitch)));
                }
                "quit" => steps.push((t, Action::Quit)),
                _ => return Err(bad()),
            }
        }
        Ok(DriveScript { steps, next: 0 })
    }
}

fn key_event(window: Entity, code: KeyCode, key: Key, state: ButtonState) -> KeyboardInput {
    let text = match (&key, state) {
        (Key::Character(c), ButtonState::Pressed) => Some(c.clone()),
        _ => None,
    };
    KeyboardInput {
        key_code: code,
        logical_key: key,
        state,
        text,
        repeat: false,
        window,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run_script(
    mut commands: Commands,
    time: Res<Time>,
    mut script: ResMut<DriveScript>,
    window: Single<Entity, With<PrimaryWindow>>,
    mut window_events: MessageWriter<WindowEvent>,
    mut mouse: MessageWriter<MouseButtonInput>,
    mut keys: MessageWriter<KeyboardInput>,
    mut exit: MessageWriter<AppExit>,
    mut cursor: Local<Vec2>,
) {
    let window = *window;
    // One step per frame so presses and releases land in different frames.
    let Some((t, action)) = script.steps.get(script.next).cloned() else {
        return;
    };
    if time.elapsed_secs() < t {
        return;
    }
    script.next += 1;
    info!("drive: {action:?}");
    let button = |state| MouseButtonInput {
        button: MouseButton::Left,
        state,
        window,
    };
    match action {
        Action::Click(pos) => {
            *cursor = pos;
            window_events.write(WindowEvent::CursorMoved(CursorMoved {
                window,
                position: pos,
                delta: None,
            }));
            let press = button(ButtonState::Pressed);
            window_events.write(WindowEvent::MouseButtonInput(press));
            mouse.write(press);
        }
        Action::Release => {
            let release = button(ButtonState::Released);
            window_events.write(WindowEvent::MouseButtonInput(release));
            mouse.write(release);
        }
        Action::Type(text) => {
            for c in text.chars() {
                let key = Key::Character(c.to_string().into());
                keys.write(key_event(
                    window,
                    KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
                    key.clone(),
                    ButtonState::Pressed,
                ));
                keys.write(key_event(
                    window,
                    KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
                    key,
                    ButtonState::Released,
                ));
            }
        }
        Action::Key(code, key, count) => {
            for _ in 0..count {
                keys.write(key_event(window, code, key.clone(), ButtonState::Pressed));
                keys.write(key_event(window, code, key.clone(), ButtonState::Released));
            }
        }
        Action::Hold(code, key, down) => {
            let state = if down {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            };
            keys.write(key_event(window, code, key, state));
        }
        Action::Shot(path) => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        Action::Orbit(yaw, pitch) => commands.queue(move |world: &mut World| {
            use bevy_panorbit_camera::PanOrbitCamera;
            let mut q = world.query::<&mut PanOrbitCamera>();
            for mut cam in q.iter_mut(world) {
                cam.target_yaw += yaw.to_radians();
                cam.target_pitch += pitch.to_radians();
            }
        }),
        Action::Quit => {
            exit.write(AppExit::Success);
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn parses_orbit() {
        let s = DriveScript::parse("2 orbit 180 -10\n").unwrap();
        assert!(matches!(s.steps[0].1, Action::Orbit(y, p) if y == 180.0 && p == -10.0));
        assert!(DriveScript::parse("2 orbit 180\n").is_err());
    }

    use super::*;

    #[test]
    fn parses_script_and_rejects_bad_lines() {
        let s = DriveScript::parse("# comment\n1 click 10 20\n2 type 1990-01-01\n3 key Backspace 4\n4 shot a.png\n5 quit\n").unwrap();
        // A click expands to press + release.
        assert_eq!(s.steps.len(), 6);
        assert!(matches!(s.steps[2].1, Action::Type(ref t) if t == "1990-01-01"));
        assert!(matches!(
            s.steps[3].1,
            Action::Key(KeyCode::Backspace, _, 4)
        ));
        let held = DriveScript::parse("1 hold KeyW\n2 release KeyW").unwrap();
        assert!(matches!(
            held.steps[0].1,
            Action::Hold(KeyCode::KeyW, _, true)
        ));
        assert!(matches!(
            held.steps[1].1,
            Action::Hold(KeyCode::KeyW, _, false)
        ));
        assert!(DriveScript::parse("1 click 10").is_err());
        assert!(DriveScript::parse("x quit").is_err());
        assert!(DriveScript::parse("1 dance").is_err());
    }
}
