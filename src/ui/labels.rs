//! On-screen labels, markers and picking for celestial bodies.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::catalog::{BodyId, BodyKind, Catalog};
use crate::sim::BodyStates;
use crate::state::{CameraCommand, CameraState, MainCamera, Selection, ViewSettings};

/// Opacity of a body's label and marker, eased so that nothing pops.
#[derive(Default)]
pub struct Fade {
    label: f32,
    marker: f32,
    /// How long there has been room for the label (s). It appears only after a moment, so labels do
    /// not blink on and off while many bodies slide past each other.
    room_for: f32,
}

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
    time: Res<Time>,
    mut fades: Local<std::collections::HashMap<BodyId, Fade>>,
    (impact, impact_scene): (Res<crate::impact::ImpactSettings>, Res<crate::impact::ImpactScene>),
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
    struct ProjectedBody<'a> {
        id: BodyId,
        screen_pos: egui::Pos2,
        projected_radius_px: f64,
        distance_km: f64,
        kind: BodyKind,
        name: &'a str,
        /// Behind the disk of a nearer body.
        occluded: bool,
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

        if id >= states.pos.len() || impact_scene.destroyed.contains(&id) {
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

        // Bevy gives logical pixels; egui points are physical pixels / pixels_per_point.
        let egui_pos = viewport_pos * scale_factor / pixels_per_point;

        // Check if on screen (with margin)
        let margin = 50.0;
        if egui_pos.x < -margin || egui_pos.x > screen_size.x * scale_factor / pixels_per_point + margin {
            continue;
        }
        if egui_pos.y < -margin || egui_pos.y > screen_size.y * scale_factor / pixels_per_point + margin {
            continue;
        }

        // Calculate projected radius in pixels
        let distance_km = (states.pos[id] - camera_state.position).length();
        let projected_radius_px = if distance_km > 0.0 {
            body.mean_radius_km / distance_km / (fov_y_rad as f64 / 2.0).tan() * half_screen_height as f64
        } else {
            1e6 // Very close, use large radius
        };

        // Snap to the physical pixel grid: egui rounds text to whole pixels but not circles,
        // so an unsnapped label stepped pixel by pixel beside a smoothly gliding marker and
        // appeared to shake. Snapped, marker, label and selection ring move together.
        let snap = |v: f32| (v * pixels_per_point).round() / pixels_per_point;
        projected_bodies.push(ProjectedBody {
            id,
            screen_pos: egui::pos2(snap(egui_pos.x), snap(egui_pos.y)),
            projected_radius_px,
            distance_km,
            kind: body.kind,
            name: &body.name,
            occluded: false,
        });
    }

    // A body hidden behind the disk of a nearer one gets no label or marker (they fade out). The test works
    // on directions, not on the screen, so it also holds beside a planet whose centre is out of view.
    let min_angle = 4.0 * (fov_y_rad as f64 / 2.0).tan() / half_screen_height as f64;
    let discs: Vec<(bevy::math::DVec3, f64, f64)> = catalog
        .bodies
        .iter()
        .filter(|b| !impact_scene.destroyed.contains(&b.id))
        .filter_map(|b| {
            let to = states.pos[b.id] - camera_state.position;
            let d = to.length();
            let sine = b.mean_radius_km / d.max(b.mean_radius_km * 1.000_001);
            (sine > min_angle).then(|| (to / d.max(1e-9), (1.0 - sine * sine).sqrt(), d))
        })
        .collect();
    for pb in &mut projected_bodies {
        let to = (states.pos[pb.id] - camera_state.position).normalize_or_zero();
        pb.occluded = discs.iter().any(|&(dir, cosine, d)| d < pb.distance_km * 0.999 && dir.dot(to) > cosine);
    }

    // Labels: place them greedily by importance so none overlap, and fade them in and out
    // instead of popping, which reads as flicker when many bodies move across the screen.
    let dt = time.delta_secs().min(0.1);
    if settings.show_labels {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let font = egui::FontId::proportional(13.0);

        struct Candidate<'a> {
            pb: &'a ProjectedBody<'a>,
            rank: (u8, bool, i64),
            rect: egui::Rect,
            was_shown: bool,
            galley: std::sync::Arc<egui::Galley>,
        }

        let mut candidates: Vec<Candidate> = projected_bodies
            .iter()
            .map(|pb| {
                let tier = if selection.selected == Some(pb.id) {
                    0
                } else if selection.hovered == Some(pb.id) {
                    1
                } else {
                    match pb.kind {
                        BodyKind::Star => 2,
                        BodyKind::Planet => 3,
                        BodyKind::DwarfPlanet => 4,
                        BodyKind::Moon if catalog.body(pb.id).major => 5,
                        BodyKind::Comet => 6,
                        BodyKind::Asteroid => 7,
                        BodyKind::Moon => 8,
                    }
                };
                // Labels already on screen win ties, so the layout does not flip back and forth.
                let was_shown = fades.get(&pb.id).is_some_and(|f| f.label > 0.3);
                let label_offset = (pb.projected_radius_px as f32 / pixels_per_point + 7.0).max(10.0);
                let galley = painter.layout_no_wrap(pb.name.to_string(), font.clone(), egui::Color32::WHITE);
                // Whole-pixel offsets keep the label rigidly attached to its (snapped) marker.
                let pos = egui::pos2(
                    pb.screen_pos.x + (label_offset * pixels_per_point).round() / pixels_per_point,
                    pb.screen_pos.y - ((galley.size().y / 2.0) * pixels_per_point).round() / pixels_per_point,
                );
                let rect = egui::Rect::from_min_size(pos, galley.size());
                // Bigger on screen first within a tier.
                let size_key = -(pb.projected_radius_px * 1000.0) as i64;
                Candidate { pb, rank: (tier, !was_shown, size_key), rect, was_shown, galley }
            })
            .collect();
        candidates.sort_by_key(|c| c.rank);

        let mut placed: Vec<egui::Rect> = Vec::with_capacity(candidates.len());
        let mut visible_now = std::collections::HashSet::with_capacity(candidates.len());
        for c in &candidates {
            if c.pb.occluded {
                continue;
            }
            // A label on screen tolerates a slight touch; a new one needs clear space around it.
            let margin = if c.was_shown { egui::vec2(-2.0, -2.0) } else { egui::vec2(8.0, 3.0) };
            if c.rank.0 <= 1 || !placed.iter().any(|r| r.intersects(c.rect.expand2(margin))) {
                placed.push(c.rect);
                visible_now.insert(c.pb.id);
            }
        }

        // Ease the opacities toward their targets.
        fades.retain(|id, _| projected_bodies.iter().any(|pb| pb.id == *id));
        for c in &candidates {
            let f = fades.entry(c.pb.id).or_default();
            let fits = visible_now.contains(&c.pb.id);
            f.room_for = if fits { f.room_for + dt } else { 0.0 };
            let show = fits && (c.was_shown || f.room_for > 0.2 || c.rank.0 <= 1);
            f.label += (if show { 1.0 } else { 0.0 } - f.label) * (1.0 - (-dt * 10.0).exp());
            f.marker += (if c.pb.occluded { 0.0 } else { 1.0 } - f.marker) * (1.0 - (-dt * 14.0).exp());
        }

        for c in &candidates {
            let pb = c.pb;
            let is_selected = selection.selected == Some(pb.id);
            let is_hovered = selection.hovered == Some(pb.id);

            let marker_color = match pb.kind {
                BodyKind::Star => egui::Color32::from_rgb(255, 230, 160),
                BodyKind::Planet => egui::Color32::from_rgb(160, 196, 255),
                BodyKind::DwarfPlanet => egui::Color32::from_rgb(201, 182, 255),
                BodyKind::Moon => egui::Color32::from_rgb(159, 179, 200),
                BodyKind::Asteroid => egui::Color32::from_rgb(214, 196, 168),
                BodyKind::Comet => egui::Color32::from_rgb(142, 235, 216),
            };
            let (alpha, marker) = fades.get(&pb.id).map_or((0.0, 0.0), |f| (f.label, f.marker));
            // The marker dissolves as the body itself becomes large enough to see.
            let marker = marker * (1.0 - ((pb.projected_radius_px as f32 - 2.0) / 2.0).clamp(0.0, 1.0));
            if pb.kind == BodyKind::Comet && marker > 0.01 {
                // A little tail pointing away from the Sun tells comets from asteroids at any distance
                // and from any direction, even when the real tail is dormant or seen end-on.
                let away = crate::astro::frames::to_render(states.pos[pb.id]).as_vec3().normalize_or_zero();
                let on_screen =
                    Vec2::new(away.dot(cam_transform.right().as_vec3()), -away.dot(cam_transform.up().as_vec3()));
                let len = 6.0 + 10.0 * on_screen.length();
                let dir = on_screen.normalize_or(Vec2::NEG_Y);
                let dir = egui::vec2(dir.x, dir.y);
                const STEPS: usize = 6;
                for k in 0..STEPS {
                    let (t0, t1) = (k as f32 / STEPS as f32, (k + 1) as f32 / STEPS as f32);
                    painter.line_segment(
                        [pb.screen_pos + dir * len * t0, pb.screen_pos + dir * len * t1],
                        egui::Stroke::new(
                            3.0 * (1.0 - t0) + 0.6,
                            marker_color.gamma_multiply(marker * (1.0 - t0) * 0.7),
                        ),
                    );
                }
            }
            if marker > 0.01 {
                painter.circle_filled(pb.screen_pos, 2.5, marker_color.gamma_multiply(marker));
            }
            if alpha > 0.01 {
                let label_color = if is_selected {
                    egui::Color32::from_rgb(90, 180, 255)
                } else if is_hovered {
                    egui::Color32::WHITE
                } else {
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 200)
                };
                painter.galley_with_override_text_color(
                    c.rect.min,
                    c.galley.clone(),
                    label_color.gamma_multiply(alpha),
                );
            }

            if is_selected {
                let circle_radius = (pb.projected_radius_px as f32 / pixels_per_point + 4.0).max(8.0);
                painter.circle_stroke(
                    pb.screen_pos,
                    circle_radius,
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(90, 180, 255)),
                );
            }
        }
    } else {
        fades.clear();
    }

    // Picking: find closest body to cursor
    if let Some(cursor_pos) = ctx.input(|i| i.pointer.hover_pos()) {
        // Don't pick when over egui UI
        if !ctx.is_pointer_over_egui() {
            let mut closest_id: Option<BodyId> = None;
            let mut closest_dist = f32::MAX;

            for pb in projected_bodies.iter().filter(|pb| !pb.occluded) {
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
            // egui only reports a click when the release lands within its own
            // max click distance of the press, so drags never get here. (Its
            // press_origin is already cleared on the release frame.)
            // A click on empty space clears the selection.
            // On the target of an impact being prepared, clicks choose the impact point instead.
            if pointer.primary_clicked() && impact.hover.is_none() {
                selection.selected = selection.hovered;
                if let Some(clicked_id) = selection.hovered
                    && pointer.button_double_clicked(egui::PointerButton::Primary)
                {
                    camera_commands.write(CameraCommand::FlyTo(clicked_id));
                }
            }
        }
    }

    Ok(())
}
