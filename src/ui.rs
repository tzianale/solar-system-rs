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
        let name = match name.trim() {
            "Moon" => "Earths Moon",
            other => other,
        };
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

/// View toggles shared by both modes.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct ViewOptions {
    /// Name labels over bodies.
    pub labels: bool,
    /// The list of bodies to pick from.
    pub body_list: bool,
}

impl Default for ViewOptions {
    fn default() -> Self {
        ViewOptions {
            labels: true,
            body_list: false,
        }
    }
}

/// Keyboard shortcuts for view options: R toggles real sizes.
pub fn view_keys(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<crate::app::TextInputFocused>,
    mut mode: ResMut<crate::scale::SizeMode>,
    mut opts: ResMut<ViewOptions>,
) {
    use crate::scale::SizeMode;
    if typing.0 {
        return;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *mode = match *mode {
            SizeMode::Enlarged => SizeMode::True,
            SizeMode::True => SizeMode::Enlarged,
        };
    }
    if keys.just_pressed(KeyCode::KeyL) {
        opts.labels = !opts.labels;
    }
    if keys.just_pressed(KeyCode::KeyB) {
        opts.body_list = !opts.body_list;
    }
}

/// View options shown in both modes' time bars.
pub fn view_controls(
    ui: &mut egui::Ui,
    mode: &mut ResMut<crate::scale::SizeMode>,
    opts: &mut ResMut<ViewOptions>,
) {
    let mut v = **opts;
    ui.checkbox(&mut v.labels, "Labels")
        .on_hover_text("L: name labels");
    ui.toggle_value(&mut v.body_list, "☰ Bodies")
        .on_hover_text("B: list of bodies");
    opts.set_if_neq(v);
    use crate::scale::SizeMode;
    let mut real = **mode == SizeMode::True;
    if ui
        .checkbox(&mut real, "Real sizes")
        .on_hover_text("R: true-scale bodies and moon distances")
        .changed()
    {
        // Only write on a real change, so change detection stays meaningful.
        mode.set_if_neq(if real {
            SizeMode::True
        } else {
            SizeMode::Enlarged
        });
    }
}

pub struct InfoPanelPlugin;

impl Plugin for InfoPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlanetInfoDb>()
            .init_resource::<ViewOptions>()
            .add_systems(
                Update,
                (view_keys, crate::explorer::clock_keys).run_if(not(in_state(AppState::Menu))),
            )
            .add_systems(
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
        .anchor(egui::Align2::CENTER_TOP, [0.0, 8.0])
        .interactable(false)
        .show(ctx, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new("Left-drag orbit · Right-drag pan · Wheel zoom · Click or 0–9 select · Backspace deselect · R real sizes · L labels · B bodies · Space pause · T reverse · Esc menu")
                        .small()
                        .color(egui::Color32::from_gray(150)),
                )
                .extend(),
            );
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_and_b_keys_toggle_labels_and_body_list() {
        use crate::app::TextInputFocused;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::scale::SizeMode>()
            .init_resource::<ViewOptions>()
            .init_resource::<TextInputFocused>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, view_keys);
        let before = *app.world().resource::<ViewOptions>();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyL);
        keys.press(KeyCode::KeyB);
        app.update();
        let after = *app.world().resource::<ViewOptions>();
        assert_eq!(after.labels, !before.labels);
        assert_eq!(after.body_list, !before.body_list);
    }

    #[test]
    fn r_key_toggles_real_sizes() {
        use crate::app::TextInputFocused;
        use crate::scale::SizeMode;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SizeMode>()
            .init_resource::<ViewOptions>()
            .init_resource::<TextInputFocused>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, view_keys);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyR);
        app.update();
        assert_eq!(*app.world().resource::<SizeMode>(), SizeMode::True);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyR);
        keys.clear();
        keys.press(KeyCode::KeyR);
        app.update();
        assert_eq!(*app.world().resource::<SizeMode>(), SizeMode::Enlarged);
    }

    #[test]
    fn user_body_named_like_a_planet_gets_no_planet_facts() {
        let db = PlanetInfoDb::default();
        let real = BodyMarker {
            name: "Earth".into(),
            radius: 2.0,
            radius_km: 6378.0,
            builtin: true,
        };
        let fake = BodyMarker {
            name: "Earth".into(),
            radius: 2.0,
            radius_km: 6378.0,
            builtin: false,
        };
        assert!(db.for_body(&real).is_some());
        assert!(db.for_body(&fake).is_none());
    }

    #[test]
    fn moons_have_info() {
        let db = PlanetInfoDb::default();
        assert_eq!(db.get("Moon").unwrap().name, "Earths Moon");
        for m in crate::physics::moons::moon_table() {
            let info = db
                .get(m.name)
                .unwrap_or_else(|| panic!("no info for {}", m.name));
            assert!(!info.description.is_empty(), "{}", m.name);
        }
    }

    #[test]
    fn info_lookup_case_insensitive() {
        let db = PlanetInfoDb::default();
        assert_eq!(db.get("earth").unwrap().name, "Earth");
        assert_eq!(db.get(" Saturn ").unwrap().name, "Saturn");
        assert!(db.get("Rogue").is_none());
    }
}
