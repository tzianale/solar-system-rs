//! Info panel for the selected body, from the planet CSV files.

use crate::app::AppState;
use crate::data::{PlanetInfo, parse_info};
use crate::scene::{BodyMarker, Selected};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

/// All planet info, parsed once from the CSV files compiled into the binary.
#[derive(Resource, Debug)]
pub struct PlanetInfoDb(pub Vec<PlanetInfo>);

impl Default for PlanetInfoDb {
    fn default() -> Self {
        PlanetInfoDb(parse_info(
            include_str!("../assets/data/PlanetProperties.csv"),
            include_str!("../assets/data/PlanetDescriptions.csv"),
        ))
    }
}

impl PlanetInfoDb {
    pub fn get(&self, name: &str) -> Option<&PlanetInfo> {
        let name = name.trim();
        self.0.iter().find(|p| p.name.eq_ignore_ascii_case(name))
    }
}

impl PlanetInfoDb {
    /// Facts for a body, only if it is one of the real ones.
    pub fn for_body(&self, body: &BodyMarker) -> Option<&PlanetInfo> {
        if body.builtin {
            self.get(&body.name)
        } else {
            None
        }
    }
}

pub struct InfoPanelPlugin;

impl Plugin for InfoPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlanetInfoDb>().add_systems(
            EguiPrimaryContextPass,
            (info_panel, help_hint).run_if(not(in_state(AppState::Menu))),
        );
    }
}

fn info_panel(
    mut contexts: EguiContexts,
    db: Res<PlanetInfoDb>,
    mut selected: ResMut<Selected>,
    bodies: Query<&BodyMarker>,
) -> Result {
    let Some(marker) = selected.0.and_then(|e| bodies.get(e).ok()) else {
        return Ok(());
    };
    let Some(info) = db.for_body(marker) else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let mut open = true;
    egui::Window::new(&info.name)
        .id(egui::Id::new("planet_info"))
        .open(&mut open)
        .anchor(egui::Align2::RIGHT_TOP, [-12.0, 12.0])
        .default_width(340.0)
        .resizable(false)
        .collapsible(true)
        .show(ctx, |ui| {
            if !info.kind.is_empty() {
                ui.label(egui::RichText::new(&info.kind).italics());
            }
            if !info.description.is_empty() {
                ui.add_space(4.0);
                ui.label(&info.description);
            }
            ui.add_space(8.0);
            egui::Grid::new("planet_props")
                .num_columns(2)
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for (label, value) in &info.properties {
                        ui.label(egui::RichText::new(label).strong());
                        ui.label(value);
                        ui.end_row();
                    }
                });
        });
    if !open {
        selected.0 = None;
    }
    Ok(())
}

fn help_hint(mut contexts: EguiContexts) -> Result {
    let ctx = contexts.ctx_mut()?;
    egui::Area::new(egui::Id::new("help_hint"))
        .anchor(egui::Align2::RIGHT_BOTTOM, [-12.0, -12.0])
        .interactable(false)
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new("Left-drag orbit · Right-drag pan · Wheel zoom · Click or 0–9 select · Backspace deselect · Esc menu")
                    .small()
                    .color(egui::Color32::from_gray(150)),
            );
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_body_named_like_a_planet_gets_no_planet_facts() {
        let db = PlanetInfoDb::default();
        let real = BodyMarker {
            name: "Earth".into(),
            radius: 2.0,
            builtin: true,
        };
        let fake = BodyMarker {
            name: "Earth".into(),
            radius: 2.0,
            builtin: false,
        };
        assert!(db.for_body(&real).is_some());
        assert!(db.for_body(&fake).is_none());
    }

    #[test]
    fn info_lookup_case_insensitive() {
        let db = PlanetInfoDb::default();
        assert_eq!(db.get("earth").unwrap().name, "Earth");
        assert_eq!(db.get(" Saturn ").unwrap().name, "Saturn");
        assert!(db.get("Rogue").is_none());
    }
}
