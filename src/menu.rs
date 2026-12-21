//! Main menu: pick Explorer or Sandbox.

use crate::app::AppState;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            EguiPrimaryContextPass,
            menu_ui.run_if(in_state(AppState::Menu)),
        );
    }
}

fn menu_ui(
    mut contexts: EguiContexts,
    mut next: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("Solar System Simulator")
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                ui.heading("Solar System Simulator");
                ui.add_space(16.0);
                let size = egui::vec2(220.0, 36.0);
                if ui
                    .add_sized(size, egui::Button::new("Explorer"))
                    .on_hover_text("The real planets on any date")
                    .clicked()
                {
                    next.set(AppState::Explorer);
                }
                if ui
                    .add_sized(size, egui::Button::new("Sandbox"))
                    .on_hover_text("Real gravity; add your own bodies")
                    .clicked()
                {
                    next.set(AppState::Sandbox);
                }
                if ui.add_sized(size, egui::Button::new("Quit")).clicked() {
                    exit.write(AppExit::Success);
                }
                ui.add_space(8.0);
            });
        });
    Ok(())
}
