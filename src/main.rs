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
        app.insert_state(state);
    }
    app.run();
}
