//! On-screen labels, markers and picking for celestial bodies.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::catalog::{BodyId, BodyKind, Catalog};
use crate::sim::BodyStates;
use crate::state::{CameraCommand, CameraState, MainCamera, Selection, ViewSettings};

/// Draws labels and markers for visible bodies, handles hover and click picking.
pub fn label_and_pick_system(
    mut contexts: EguiContexts,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    camera_state: Res<CameraState>,
    settings: Res<ViewSettings>,
    mut selection: ResMut<Selection>,
    cam_query: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    window_query: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut camera_commands: MessageWriter<CameraCommand>,
) -> Result {
    let Some(catalog) = catalog else { return Ok(()) };
    let Some(states) = states else { return Ok(()) };

    if states.pos.len() != catalog.bodies.len() {
        return Ok(());
    }

    let ctx = contexts.ctx_mut()?;
    let Ok((camera, cam_transform)) = cam_query.single() else { return Ok(()) };
    let Ok(window) = window_query.single() else { return Ok(()) };

    let screen_size = Vec2::new(window.width(), window.height());
    let pixels_per_point = ctx.pixels_per_point();
    let scale_factor = window.scale_factor();

    // Calculate camera forward direction for behind-camera culling
    let cam_forward = cam_transform.forward().as_vec3();

    // Collect projected positions and radii for all visible bodies
    struct ProjectedBody {
        id: BodyId,
        screen_pos: egui::Pos2,
        projected_radius_px: f64,
        distance_km: f64,
        kind: BodyKind,
        name: String,
    }

    let mut projected_bodies = Vec::new();
    let fov_y_rad = camera_state.fov_y;
    let half_screen_height = screen_size.y * scale_factor / 2.0;

    for body in &catalog.bodies {
        let id = body.id;

        // Skip non-major moons unless show_minor_moons is enabled
        if body.kind == BodyKind::Moon && !body.major && !settings.show_minor_moons {
            continue;
        }

        // Skip asteroids/comets based on settings
        if body.kind == BodyKind::Asteroid && !settings.show_asteroids {
            continue;
        }

        if id >= states.pos.len() {
            continue;
        }

        // Calculate render-space position
        let render_pos = crate::astro::frames::to_render(states.pos[id] - camera_state.position).as_vec3();

        // Check if behind camera
        if cam_forward.dot(render_pos) <= 0.0 {
            continue;
        }

        // Project to screen
        let Ok(viewport_pos) = camera.world_to_viewport(cam_transform, render_pos) else {
            continue;
        };

        // Convert to egui coordinates (logical pixels)
        let egui_pos = viewport_pos / pixels_per_point;

        // Check if on screen (with margin)
        let margin = 50.0;
        if egui_pos.x < -margin || egui_pos.x > screen_size.x / pixels_per_point + margin {
            continue;
        }
        if egui_pos.y < -margin || egui_pos.y > screen_size.y / pixels_per_point + margin {
            continue;
        }

        // Calculate projected radius in pixels
        let distance_km = (states.pos[id] - camera_state.position).length();
        let projected_radius_px = if distance_km > 0.0 {
            body.mean_radius_km / distance_km / (fov_y_rad as f64 / 2.0).tan() * half_screen_height as f64
        } else {
            1e6 // Very close, use large radius
        };

        projected_bodies.push(ProjectedBody {
            id,
            screen_pos: egui::pos2(egui_pos.x, egui_pos.y),
            projected_radius_px,
            distance_km,
            kind: body.kind,
            name: body.name.clone(),
        });
    }

    // A body hidden behind the disk of a nearer one gets no label or marker.
    let discs: Vec<(egui::Pos2, f32, f64)> = projected_bodies
        .iter()
        .filter(|p| p.projected_radius_px > 4.0)
        .map(|p| (p.screen_pos, p.projected_radius_px as f32 / pixels_per_point, p.distance_km))
        .collect();
    projected_bodies
        .retain(|pb| !discs.iter().any(|&(c, r, d)| d < pb.distance_km * 0.999 && (pb.screen_pos - c).length() < r));

    // Draw labels and markers (only if show_labels is enabled)
    if settings.show_labels {
        let painter = ctx.layer_painter(egui::LayerId::background());

        for pb in &projected_bodies {
            let is_selected = selection.selected == Some(pb.id);
            let is_hovered = selection.hovered == Some(pb.id);

            // Determine marker color based on kind
            let marker_color = match pb.kind {
                BodyKind::Star => egui::Color32::from_rgb(255, 230, 160),
                BodyKind::Planet => egui::Color32::from_rgb(160, 196, 255),
                BodyKind::DwarfPlanet => egui::Color32::from_rgb(201, 182, 255),
                BodyKind::Moon => egui::Color32::from_rgb(159, 179, 200),
                BodyKind::Asteroid => egui::Color32::from_rgb(214, 196, 168),
                BodyKind::Comet => egui::Color32::from_rgb(142, 235, 216),
            };

            // Draw marker dot if projected radius is small
            if pb.projected_radius_px < 3.0 {
                painter.circle_filled(pb.screen_pos, 2.5, marker_color);
            }

            // Declutter: skip moon labels if too close to parent
            let should_draw_label = match pb.kind {
                BodyKind::Moon => {
                    // Check distance to parent's projected position
                    if let Some(parent_id) = catalog.body(pb.id).parent {
                        if let Some(parent_pb) = projected_bodies.iter().find(|p| p.id == parent_id) {
                            let dist = (pb.screen_pos - parent_pb.screen_pos).length();
                            dist > 40.0
                        } else {
                            true // Parent not visible, draw anyway
                        }
                    } else {
                        true
                    }
                }
                BodyKind::Star | BodyKind::Planet | BodyKind::DwarfPlanet => true,
                _ => true,
            };

            if should_draw_label {
                // Label color: accent for selected, white for others
                let label_color = if is_selected {
                    egui::Color32::from_rgb(90, 180, 255) // Accent #5AB4FF
                } else if is_hovered {
                    egui::Color32::WHITE
                } else {
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 200)
                };

                // Offset label to the right of the body
                let label_offset = if pb.projected_radius_px < 3.0 {
                    10.0
                } else {
                    pb.projected_radius_px as f32 / pixels_per_point + 8.0
                };

                let label_pos = egui::pos2(pb.screen_pos.x + label_offset, pb.screen_pos.y);

                painter.text(
                    label_pos,
                    egui::Align2::LEFT_CENTER,
                    &pb.name,
                    egui::FontId::proportional(13.0),
                    label_color,
                );
            }

            // Draw selection circle
            if is_selected {
                let circle_radius = (pb.projected_radius_px as f32 / pixels_per_point + 4.0).max(8.0);
                painter.circle_stroke(
                    pb.screen_pos,
                    circle_radius,
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(90, 180, 255)),
                );
            }
        }
    }

    // Picking: find closest body to cursor
    if let Some(cursor_pos) = ctx.input(|i| i.pointer.hover_pos()) {
        // Don't pick when over egui UI
        if !ctx.is_pointer_over_egui() {
            let mut closest_id: Option<BodyId> = None;
            let mut closest_dist = f32::MAX;

            for pb in &projected_bodies {
                let dist_to_cursor = (cursor_pos - pb.screen_pos).length();
                let pick_radius = pb.projected_radius_px.max(10.0) as f32 / pixels_per_point;

                if dist_to_cursor < pick_radius && dist_to_cursor < closest_dist {
                    closest_dist = dist_to_cursor;
                    closest_id = Some(pb.id);
                }
            }

            selection.hovered = closest_id;

            // Handle clicks
            let pointer = ctx.input(|i| i.pointer.clone());
            if pointer.primary_clicked() {
                // Check if this was a drag (moved more than 4 pixels)
                if let Some(press_origin) = pointer.press_origin() {
                    let drag_distance = (cursor_pos - press_origin).length();
                    if drag_distance < 4.0 / pixels_per_point {
                        // This was a click, not a drag
                        if let Some(clicked_id) = selection.hovered {
                            selection.selected = Some(clicked_id);

                            // Check for double-click
                            if pointer.button_double_clicked(egui::PointerButton::Primary) {
                                camera_commands.write(CameraCommand::FlyTo(clicked_id));
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(())
}
