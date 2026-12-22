//! Body explorer window with search and tree view.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::catalog::{BodyId, BodyKind, Catalog};
use crate::state::{CameraCommand, Selection};

/// Draws the Explorer window.
pub fn explorer_system(
    mut contexts: EguiContexts,
    catalog: Option<Res<Catalog>>,
    mut selection: ResMut<Selection>,
    mut camera_commands: MessageWriter<CameraCommand>,
    // The query must outlive the frame: egui is immediate mode.
    mut search_text: Local<String>,
) -> Result {
    let Some(catalog) = catalog else { return Ok(()) };
    let ctx = contexts.ctx_mut()?;

    egui::Window::new("Explorer")
        .default_pos([12.0, 12.0])
        .default_height(520.0)
        .default_width(260.0)
        .resizable(true)
        .collapsible(true)
        .show(ctx, |ui| {
            // Search box
            ui.horizontal(|ui| {
                ui.label("🔍");
                ui.add(egui::TextEdit::singleline(&mut *search_text).hint_text("Search bodies"));
                if !search_text.is_empty() && ui.small_button("✖").on_hover_text("Clear").clicked() {
                    search_text.clear();
                }
            });

            if !search_text.trim().is_empty() {
                // Search mode: flat list of matching bodies
                let query = search_text.trim().to_lowercase();
                let mut matches: Vec<&crate::catalog::Body> =
                    catalog.bodies.iter().filter(|b| b.name.to_lowercase().contains(&query)).collect();
                matches.sort_by(|a, b| a.name.cmp(&b.name));
                matches.truncate(200);

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for body in matches {
                        let is_selected = selection.selected == Some(body.id);
                        let resp = ui.selectable_label(is_selected, &body.name);
                        if resp.clicked() {
                            selection.selected = Some(body.id);
                        }
                        if resp.double_clicked() {
                            selection.selected = Some(body.id);
                            camera_commands.write(CameraCommand::FlyTo(body.id));
                        }
                    }
                });
            } else {
                // Tree mode
                egui::ScrollArea::vertical().show(ui, |ui| {
                    // Sun
                    if let Some(sun_id) = catalog.get("sun") {
                        body_row(ui, &catalog, sun_id, &mut selection, &mut camera_commands);
                    }

                    // Planets
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(2.0);
                    ui.strong("Planets");

                    let planet_ids: Vec<BodyId> =
                        catalog.bodies.iter().filter(|b| b.kind == BodyKind::Planet).map(|b| b.id).collect();

                    for &pid in &planet_ids {
                        let planet = catalog.body(pid);
                        let header_resp = egui::CollapsingHeader::new(&planet.name)
                            .id_salt(format!("planet_{}", planet.key))
                            .default_open(false)
                            .show(ui, |ui| {
                                // Planet itself as first row
                                body_row(ui, &catalog, pid, &mut selection, &mut camera_commands);

                                // Moons
                                let children = catalog.children(pid);
                                let major_moons: Vec<&crate::catalog::Body> = children
                                    .iter()
                                    .filter(|&&id| catalog.body(id).major)
                                    .map(|&id| catalog.body(id))
                                    .collect();
                                let minor_moons: Vec<&crate::catalog::Body> = children
                                    .iter()
                                    .filter(|&&id| !catalog.body(id).major)
                                    .map(|&id| catalog.body(id))
                                    .collect();

                                for moon in &major_moons {
                                    body_row(ui, &catalog, moon.id, &mut selection, &mut camera_commands);
                                }

                                // Minor moons grouped
                                if !minor_moons.is_empty() {
                                    let count = minor_moons.len();
                                    egui::CollapsingHeader::new(format!("{} minor moons", count))
                                        .id_salt(format!("minor_{}", planet.key))
                                        .default_open(false)
                                        .show(ui, |ui| {
                                            // Group by info.group
                                            let mut groups: std::collections::BTreeMap<
                                                &str,
                                                Vec<&crate::catalog::Body>,
                                            > = std::collections::BTreeMap::new();
                                            for m in &minor_moons {
                                                groups.entry(&m.info.group).or_default().push(m);
                                            }
                                            for (group_name, moons) in &groups {
                                                egui::CollapsingHeader::new(*group_name)
                                                    .id_salt(format!("group_{}_{}", planet.key, group_name))
                                                    .default_open(false)
                                                    .show(ui, |ui| {
                                                        for m in moons {
                                                            body_row(
                                                                ui,
                                                                &catalog,
                                                                m.id,
                                                                &mut selection,
                                                                &mut camera_commands,
                                                            );
                                                        }
                                                    });
                                            }
                                        });
                                }
                            });
                        // Allow selecting the planet by clicking its header area
                        if header_resp.header_response.clicked() {
                            selection.selected = Some(pid);
                        }
                    }

                    // Dwarf planets
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(2.0);
                    ui.strong("Dwarf planets");

                    let dwarf_ids: Vec<BodyId> = catalog
                        .bodies
                        .iter()
                        .filter(|b| b.kind == BodyKind::DwarfPlanet && b.parent == Some(0))
                        .map(|b| b.id)
                        .collect();

                    for &did in &dwarf_ids {
                        let dwarf = catalog.body(did);
                        egui::CollapsingHeader::new(&dwarf.name)
                            .id_salt(format!("dwarf_{}", dwarf.key))
                            .default_open(false)
                            .show(ui, |ui| {
                                body_row(ui, &catalog, did, &mut selection, &mut camera_commands);
                                let children = catalog.children(did);
                                for &cid in children {
                                    body_row(ui, &catalog, cid, &mut selection, &mut camera_commands);
                                }
                            });
                    }

                    // Asteroids & comets
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(2.0);
                    ui.strong("Asteroids & comets");

                    let asteroid_comet_ids: Vec<BodyId> = catalog
                        .bodies
                        .iter()
                        .filter(|b| b.kind == BodyKind::Asteroid || b.kind == BodyKind::Comet)
                        .map(|b| b.id)
                        .collect();

                    for &aid in &asteroid_comet_ids {
                        body_row(ui, &catalog, aid, &mut selection, &mut camera_commands);
                    }
                });
            }
        });

    Ok(())
}

/// Draw a single body row with selectable label and fly-to button.
fn body_row(
    ui: &mut egui::Ui,
    catalog: &Catalog,
    id: BodyId,
    selection: &mut Selection,
    camera_commands: &mut MessageWriter<CameraCommand>,
) {
    let body = catalog.body(id);
    let is_selected = selection.selected == Some(id);

    ui.horizontal(|ui| {
        let resp = ui.selectable_label(is_selected, &body.name);
        if resp.clicked() {
            selection.selected = Some(id);
        }
        if resp.double_clicked() {
            selection.selected = Some(id);
            camera_commands.write(CameraCommand::FlyTo(id));
        }

        // Fly-to button on the right
        if ui.small_button("🚀").on_hover_text("Fly to").clicked() {
            selection.selected = Some(id);
            camera_commands.write(CameraCommand::FlyTo(id));
        }
    });
}
