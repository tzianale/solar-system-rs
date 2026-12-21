use bevy::prelude::*;
use solar_system::app::{AppState, build_app};

fn main() {
    let mut app = build_app();
    // `--explorer` / `--sandbox` skip the menu.
    let start = std::env::args().skip(1).find_map(|a| match a.as_str() {
        "--explorer" => Some(AppState::Explorer),
        "--sandbox" => Some(AppState::Sandbox),
        _ => None,
    });
    if let Some(state) = start {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(state);
    }
    // `--focus NAME` selects a body on start.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--focus")
        && let Some(name) = args.get(i + 1)
    {
        app.insert_resource(solar_system::camera::StartFocus(name.clone()));
    }
    // `--speed N` starts the clock at N days per second.
    if let Some(i) = args.iter().position(|a| a == "--speed")
        && let Some(n) = args.get(i + 1).and_then(|v| v.parse::<f64>().ok())
    {
        app.insert_resource(solar_system::explorer::StartSpeed(n));
    }
    // `--drive SCRIPT` replays scripted input (see src/drive.rs).
    if let Some(i) = args.iter().position(|a| a == "--drive")
        && let Some(path) = args.get(i + 1)
    {
        let text = std::fs::read_to_string(path).expect("read drive script");
        let script = solar_system::drive::DriveScript::parse(&text).expect("valid drive script");
        app.insert_resource(script)
            .add_systems(PreUpdate, solar_system::drive::run_script);
    }
    // `--screenshot PATH` saves a screenshot after a few seconds, then quits.
    if let Some(i) = args.iter().position(|a| a == "--screenshot")
        && let Some(path) = args.get(i + 1)
    {
        app.insert_resource(AutoScreenshot {
            path: path.clone(),
            taken: false,
        })
        .add_systems(Update, auto_screenshot);
    }
    app.run();
}

#[derive(Resource)]
struct AutoScreenshot {
    path: String,
    taken: bool,
}

fn auto_screenshot(
    mut commands: Commands,
    time: Res<Time>,
    mut shot: ResMut<AutoScreenshot>,
    mut exit: MessageWriter<AppExit>,
) {
    use bevy::render::view::screenshot::{Screenshot, save_to_disk};
    let t = time.elapsed_secs();
    if !shot.taken && t > 6.0 {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(shot.path.clone()));
        shot.taken = true;
    } else if shot.taken && t > 8.0 {
        exit.write(AppExit::Success);
    }
}
