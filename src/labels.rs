//! Name labels over bodies (L) and a list of every body to pick from (B).

use crate::app::AppState;
use crate::camera::MainCamera;
use crate::scene::{BodyMarker, ParentBody, Selected};
use crate::ui::ViewOptions;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

pub struct LabelsPlugin;

impl Plugin for LabelsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            EguiPrimaryContextPass,
            (draw_labels, body_list).run_if(not(in_state(AppState::Menu))),
        );
    }
}

fn draw_labels(
    mut contexts: EguiContexts,
    opts: Res<ViewOptions>,
    selected: Res<Selected>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    bodies: Query<(Entity, &BodyMarker, &GlobalTransform)>,
) -> Result {
    if !opts.labels {
        return Ok(());
    }
    let Ok((camera, cam_t)) = camera.single() else {
        return Ok(());
    };
    let right = cam_t.right();
    let candidates = bodies
        .iter()
        .filter_map(|(e, body, t)| {
            let center = camera.world_to_viewport(cam_t, t.translation()).ok()?;
            let edge = camera
                .world_to_viewport(cam_t, t.translation() + right * body.radius)
                .ok()?;
            let r = center.distance(edge);
            let priority = if selected.0 == Some(e) {
                f32::MAX
            } else {
                body.radius
            };
            Some(LabelCandidate {
                text: body.name.clone(),
                screen: center + Vec2::new(r * 0.75 + 4.0, -r * 0.75 - LABEL_HEIGHT),
                priority,
            })
        })
        .collect();
    let ctx = contexts.ctx_mut()?;
    let painter = ctx.layer_painter(egui::LayerId::background());
    for label in place_labels(candidates) {
        painter.text(
            egui::pos2(label.screen.x, label.screen.y),
            egui::Align2::LEFT_TOP,
            &label.text,
            egui::FontId::proportional(13.0),
            egui::Color32::from_gray(215),
        );
    }
    Ok(())
}

fn body_list(
    mut contexts: EguiContexts,
    mut opts: ResMut<ViewOptions>,
    mut selected: ResMut<Selected>,
    bodies: Query<(Entity, &BodyMarker, Option<&ParentBody>)>,
) -> Result {
    if !opts.body_list {
        return Ok(());
    }
    let mut bodies: Vec<_> = bodies.iter().collect();
    bodies.sort_by_key(|(e, b, _)| list_key(&b.name, b.builtin, *e));
    let items: Vec<_> = bodies
        .into_iter()
        .map(|(e, b, p)| (e, b.name.clone(), p.map(|p| p.0)))
        .collect();
    let ctx = contexts.ctx_mut()?;
    let mut open = true;
    egui::Window::new("Bodies")
        .open(&mut open)
        .default_pos([12.0, 260.0])
        .resizable(false)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .max_height(380.0)
                .show(ui, |ui| {
                    for (e, name, depth) in body_tree(&items) {
                        ui.horizontal(|ui| {
                            ui.add_space(depth as f32 * 16.0);
                            if ui.selectable_label(selected.0 == Some(e), &name).clicked() {
                                selected.0 = Some(e);
                            }
                        });
                    }
                });
        });
    if !open {
        opts.body_list = false;
    }
    Ok(())
}

/// A label that wants to be drawn at a screen position.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelCandidate {
    pub text: String,
    pub screen: Vec2,
    /// Larger wins when two labels would overlap.
    pub priority: f32,
}

/// Approximate size of a label on screen, in pixels.
const CHAR_WIDTH: f32 = 7.0;
const LABEL_HEIGHT: f32 = 16.0;

/// Keep the most important labels, dropping any that would overlap one already kept.
pub fn place_labels(mut candidates: Vec<LabelCandidate>) -> Vec<LabelCandidate> {
    candidates.sort_by(|a, b| b.priority.total_cmp(&a.priority));
    let mut kept: Vec<(Rect, LabelCandidate)> = Vec::new();
    for label in candidates {
        let size = Vec2::new(label.text.chars().count() as f32 * CHAR_WIDTH, LABEL_HEIGHT);
        let rect = Rect::from_corners(label.screen, label.screen + size);
        if kept.iter().all(|(r, _)| r.intersect(rect).is_empty()) {
            kept.push((rect, label));
        }
    }
    kept.into_iter().map(|(_, l)| l).collect()
}

/// Sort key for the body list: real bodies in the order of the facts table (Sun outwards,
/// then moons), user-made bodies after them in creation order.
pub fn list_key(name: &str, builtin: bool, entity: Entity) -> (usize, Entity) {
    let rank = builtin
        .then(|| crate::scene::facts_index(name))
        .flatten()
        .unwrap_or(usize::MAX);
    (rank, entity)
}

/// Bodies in list order: each top-level body followed by its moons, with depth 0 or 1.
pub fn body_tree(items: &[(Entity, String, Option<Entity>)]) -> Vec<(Entity, String, usize)> {
    let present = |e: Entity| items.iter().any(|(x, _, _)| *x == e);
    let mut out = Vec::new();
    for (e, name, parent) in items {
        if parent.is_some_and(present) {
            continue;
        }
        out.push((*e, name.clone(), 0));
        for (m, moon, p) in items {
            if *p == Some(*e) {
                out.push((*m, moon.clone(), 1));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(text: &str, x: f32, y: f32, priority: f32) -> LabelCandidate {
        LabelCandidate {
            text: text.into(),
            screen: Vec2::new(x, y),
            priority,
        }
    }

    #[test]
    fn overlapping_labels_keep_the_bigger_body() {
        let kept = place_labels(vec![
            c("Moon", 102.0, 103.0, 1.0),
            c("Earth", 100.0, 100.0, 5.0),
            c("Mars", 400.0, 100.0, 2.0),
        ]);
        let names: Vec<_> = kept.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(names, vec!["Earth", "Mars"]);
    }

    #[test]
    fn separate_labels_are_all_kept() {
        let kept = place_labels(vec![
            c("Io", 100.0, 100.0, 1.0),
            c("Europa", 100.0, 130.0, 1.0),
        ]);
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn moons_listed_under_their_planet() {
        let e = |i| Entity::from_raw_u32(i).unwrap();
        let items = vec![
            (e(1), "Sun".to_string(), None),
            (e(2), "Earth".to_string(), None),
            (e(3), "Jupiter".to_string(), None),
            (e(4), "Moon".to_string(), Some(e(2))),
            (e(5), "Io".to_string(), Some(e(3))),
        ];
        let tree: Vec<_> = body_tree(&items)
            .into_iter()
            .map(|(_, n, d)| (n, d))
            .collect();
        let want = [
            ("Sun", 0),
            ("Earth", 0),
            ("Moon", 1),
            ("Jupiter", 0),
            ("Io", 1),
        ];
        assert_eq!(tree, want.map(|(n, d)| (n.to_string(), d)).to_vec());
    }

    #[test]
    fn list_follows_distance_from_the_sun() {
        let e = |i| Entity::from_raw_u32(i).unwrap();
        let mut names = vec![
            ("Pluto", true, 1),
            ("Rogue", false, 2),
            ("Io", true, 3),
            ("Sun", true, 9),
            ("Europa", true, 4),
            ("Earth", true, 8),
        ];
        names.sort_by_key(|&(n, b, i)| list_key(n, b, e(i)));
        let order: Vec<_> = names.iter().map(|x| x.0).collect();
        assert_eq!(
            order,
            vec!["Sun", "Earth", "Pluto", "Io", "Europa", "Rogue"]
        );
    }

    #[test]
    fn moon_of_a_missing_planet_is_listed_top_level() {
        let e = |i| Entity::from_raw_u32(i).unwrap();
        let tree = body_tree(&[(e(4), "Moon".to_string(), Some(e(99)))]);
        assert_eq!(tree, vec![(e(4), "Moon".to_string(), 0)]);
    }
}
