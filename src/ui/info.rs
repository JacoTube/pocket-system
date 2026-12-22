//! Information window for the selected body.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::astro::planets::{self};
use crate::catalog::{BodyId, BodyKind, Catalog, OrbitSpec, RotationSpec};
use crate::sim::{BodyStates, SimClock};
use crate::state::{CameraCommand, CameraState, Selection};

use super::format;

/// Draws the Info window for the currently selected body.
pub fn info_window_system(
    mut contexts: EguiContexts,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    clock: Option<Res<SimClock>>,
    camera_state: Option<Res<CameraState>>,
    mut selection: ResMut<Selection>,
    mut camera_commands: MessageWriter<CameraCommand>,
    mut impact: ResMut<crate::impact::ImpactSettings>,
) -> Result {
    let Some(catalog) = catalog else { return Ok(()) };
    let Some(selected_id) = selection.selected else { return Ok(()) };
    let ctx = contexts.ctx_mut()?;

    let body = catalog.body(selected_id);

    // Calculate position for right side of screen
    let screen_width = ctx.content_rect().width();
    let info_x = (screen_width - 372.0_f32).max(300.0);

    // Closing the window deselects the body.
    let mut open = true;
    egui::Window::new("Info")
        .open(&mut open)
        .default_pos([info_x, 12.0])
        .default_height(ctx.content_rect().height() - 140.0)
        .default_width(360.0)
        .resizable(true)
        .collapsible(true)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                // Title
                ui.label(egui::RichText::new(&body.name).size(22.0).strong());

                // Subtitle: kind + group
                let subtitle = format!("{} · {}", body.kind.label(), body.info.group);
                ui.label(egui::RichText::new(subtitle).color(egui::Color32::from_rgb(160, 170, 190)));

                ui.add_space(8.0);

                // Action buttons
                ui.horizontal(|ui| {
                    if ui.button("Fly to").clicked() {
                        camera_commands.write(CameraCommand::FlyTo(selected_id));
                    }

                    if crate::impact::can_target(&catalog, selected_id)
                        && ui.button("☄ Impact").on_hover_text("Throw an asteroid at it (I)").clicked()
                    {
                        impact.open = true;
                    }

                    let children = catalog.children(selected_id);
                    if !children.is_empty() && ui.button("Frame system").clicked() {
                        camera_commands.write(CameraCommand::FrameSystem(selected_id));
                    }

                    if let Some(parent_id) = body.parent
                        && ui.button("Parent").clicked()
                    {
                        // Select parent
                        // Note: We can't mutate selection here directly, but we send a command
                        // For now, just show the parent name
                        ui.label(format!("→ {}", catalog.body(parent_id).name));
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                // Summary
                if !body.info.summary.is_empty() {
                    ui.label(body.info.summary);
                    ui.add_space(8.0);
                } else {
                    // Auto-generated summary
                    let mut summary = String::new();
                    if let Some(parent_id) = body.parent {
                        let parent_name = &catalog.body(parent_id).name;
                        summary.push_str(&format!("{} of {}.", body.info.group, parent_name));
                    } else {
                        summary.push_str(&body.info.group);
                        summary.push('.');
                    }

                    if let Some(k) = body.kepler() {
                        summary.push_str(&format!(
                            " Orbits at {} with a period of {}.",
                            format::distance(k.a_km),
                            format::duration_days(k.period_days)
                        ));
                    }

                    ui.label(summary);

                    if !body.radius_known {
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("Its size is not measured; it is drawn with a nominal 2 km radius.")
                                .italics(),
                        );
                    }
                    ui.add_space(8.0);
                }

                // Physical properties
                egui::CollapsingHeader::new("Physical").default_open(true).show(ui, |ui| {
                    egui::Grid::new("physical_grid").num_columns(2).striped(true).show(ui, |ui| {
                        // Equatorial radius
                        ui.label("Equatorial radius");
                        ui.label(format::km(body.radii_km.x));
                        ui.end_row();

                        // Polar radius (if different)
                        if (body.radii_km.z - body.radii_km.x).abs() > 1.0 {
                            ui.label("Polar radius");
                            ui.label(format::km(body.radii_km.z));
                            ui.end_row();
                        }

                        // Mean radius
                        ui.label("Mean radius");
                        ui.label(format::km(body.mean_radius_km));
                        ui.end_row();

                        // Mass
                        if let Some(mass_kg) = body.mass_kg() {
                            ui.label("Mass");
                            ui.label(format::mass(mass_kg));
                            ui.end_row();
                        }

                        // Density
                        if let Some(density) = body.density_g_cm3 {
                            ui.label("Density");
                            ui.label(format!("{:.2} g/cm³", density));
                            ui.end_row();
                        }

                        // Surface gravity
                        if let Some(gravity) = body.surface_gravity() {
                            ui.label("Surface gravity");
                            ui.label(format!("{:.2} m/s²", gravity));
                            ui.end_row();
                        }

                        // Escape velocity
                        if let Some(escape) = body.escape_velocity() {
                            ui.label("Escape velocity");
                            ui.label(format!("{:.2} km/s", escape));
                            ui.end_row();
                        }

                        // Geometric albedo
                        if let Some(albedo) = body.geometric_albedo {
                            ui.label("Geometric albedo");
                            ui.label(format!("{:.3}", albedo));
                            ui.end_row();
                        }
                    });
                });

                // Observational geometry at the current instant
                if let (Some(states), Some(cam)) = (states.as_deref(), camera_state.as_deref())
                    && body.kind != BodyKind::Star
                    && states.pos.len() == catalog.bodies.len()
                {
                    right_now(ui, &catalog, states, cam, selected_id);
                }

                // Orbit information
                egui::CollapsingHeader::new("Orbit").default_open(true).show(ui, |ui| {
                    egui::Grid::new("orbit_grid").num_columns(2).striped(true).show(ui, |ui| {
                        // Parent
                        if let Some(parent_id) = body.parent {
                            ui.label("Parent");
                            ui.label(&catalog.body(parent_id).name);
                            ui.end_row();
                        }

                        // Orbit-specific data
                        match &body.orbit {
                            OrbitSpec::Kepler(k) => {
                                ui.label("Semi-major axis");
                                ui.label(format::distance(k.a_km));
                                ui.end_row();

                                ui.label("Eccentricity");
                                ui.label(format!("{:.4}", k.e));
                                ui.end_row();

                                ui.label("Inclination");
                                let frame_name = match k.frame {
                                    crate::catalog::OrbitFrame::Ecliptic => "Ecliptic",
                                    crate::catalog::OrbitFrame::Pole { .. } => "Laplace plane",
                                };
                                ui.label(format!("{:.2}° ({})", k.i_deg, frame_name));
                                ui.end_row();

                                ui.label("Period");
                                ui.label(format::duration_days(k.period_days));
                                ui.end_row();
                            }
                            OrbitSpec::Planet(p) => {
                                if let Some(jd) = clock.as_ref().map(|c| c.jd) {
                                    let elements = planets::mean_elements(*p, jd);
                                    ui.label("Semi-major axis");
                                    ui.label(format::distance(elements.a));
                                    ui.end_row();

                                    ui.label("Eccentricity");
                                    ui.label(format!("{:.4}", elements.e));
                                    ui.end_row();

                                    ui.label("Inclination");
                                    ui.label(format!("{:.2}°", elements.i.to_degrees()));
                                    ui.end_row();

                                    let period_days = 365.25636 * (elements.a / crate::astro::AU_KM).powf(1.5);
                                    ui.label("Period");
                                    ui.label(format::duration_days(period_days));
                                    ui.end_row();
                                }
                            }
                            _ => {}
                        }

                        // Current distances (if states available)
                        if let (Some(states), Some(parent_id)) = (&states, body.parent)
                            && selected_id < states.pos.len()
                            && parent_id < states.pos.len()
                        {
                            let dist_to_parent = (states.pos[selected_id] - states.pos[parent_id]).length();
                            ui.label("Distance to parent");
                            ui.label(format::distance(dist_to_parent));
                            ui.end_row();
                        }

                        // Distance from Sun
                        if let Some(states) = &states
                            && selected_id < states.pos.len()
                        {
                            let dist_from_sun = states.pos[selected_id].length();
                            ui.label("Distance from Sun");
                            ui.label(format::distance(dist_from_sun));
                            ui.end_row();

                            ui.label("Light time to Sun");
                            ui.label(format::light_time(dist_from_sun));
                            ui.end_row();
                        }

                        // Distance from Earth (if not Earth itself)
                        if body.kind != BodyKind::Star
                            && body.key != "earth"
                            && let (Some(states), Some(earth_id)) = (&states, catalog.get("earth"))
                            && selected_id < states.pos.len()
                            && earth_id < states.pos.len()
                        {
                            let dist_from_earth = (states.pos[selected_id] - states.pos[earth_id]).length();
                            ui.label("Distance from Earth");
                            ui.label(format::distance(dist_from_earth));
                            ui.end_row();

                            ui.label("Light time to Earth");
                            ui.label(format::light_time(dist_from_earth));
                            ui.end_row();
                        }
                    });
                });

                // Rotation information
                egui::CollapsingHeader::new("Rotation").default_open(true).show(ui, |ui| {
                    match body.rotation {
                        RotationSpec::Iau(ref m) => {
                            if let Some(jd) = clock.as_ref().map(|c| c.jd) {
                                // Sidereal period from W rate
                                let w_rate = m.w_rate(jd);
                                if w_rate.abs() > 1e-10 {
                                    let period_days = 360.0 / w_rate.abs();
                                    ui.label("Sidereal period");
                                    let retrograde = if w_rate < 0.0 { " (retrograde)" } else { "" };
                                    ui.label(format!("{}{}", format::duration_days(period_days), retrograde));
                                    ui.end_row();
                                }

                                // Axial tilt
                                let spin_axis = m.spin_axis(jd);
                                let orbit_normal = match &body.orbit {
                                    OrbitSpec::Planet(p) => planets::mean_elements(*p, jd).normal(),
                                    OrbitSpec::Kepler(k) => k.frame_to_ecliptic() * k.elements_at(jd).normal(),
                                    _ => bevy::math::DVec3::Z,
                                };

                                let tilt_deg = spin_axis.angle_between(orbit_normal).to_degrees();
                                ui.label("Axial tilt");
                                ui.label(format!("{:.2}°", tilt_deg));
                                ui.end_row();
                            }
                        }
                        RotationSpec::Synchronous => {
                            ui.label("Synchronous (tidally locked)");
                        }
                        RotationSpec::Uniform { period_hours, .. } => {
                            ui.label("Rotation period");
                            let hours = period_hours.abs();
                            if hours < 48.0 {
                                ui.label(format!("{:.2} hours", hours));
                            } else {
                                ui.label(format!("{:.2} days", hours / 24.0));
                            }
                            if period_hours < 0.0 {
                                ui.label("(retrograde)");
                            }
                        }
                    }
                });

                // Environment
                if !body.info.surface_temperature.is_empty() || !body.info.atmosphere.is_empty() {
                    egui::CollapsingHeader::new("Environment").default_open(false).show(ui, |ui| {
                        if !body.info.surface_temperature.is_empty() {
                            ui.label("Surface temperature");
                            ui.label(body.info.surface_temperature);
                            ui.end_row();
                        }

                        if !body.info.atmosphere.is_empty() {
                            ui.add_space(4.0);
                            ui.label("Atmosphere");
                            ui.label(body.info.atmosphere);
                        }
                    });
                }

                // Discovery & exploration
                if !body.info.discovery.is_empty() || !body.info.exploration.is_empty() {
                    egui::CollapsingHeader::new("Discovery & exploration").default_open(false).show(ui, |ui| {
                        if !body.info.discovery.is_empty() {
                            ui.label("Discovery");
                            ui.label(body.info.discovery.as_str());
                            ui.add_space(4.0);
                        }

                        if !body.info.exploration.is_empty() {
                            ui.label("Exploration");
                            ui.label(body.info.exploration);
                        }
                    });
                }

                // Features
                if !body.info.features.is_empty() {
                    egui::CollapsingHeader::new("Features").default_open(false).show(ui, |ui| {
                        for feature in &body.info.features {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(feature.name).strong());
                            ui.label(egui::RichText::new(feature.kind).color(egui::Color32::from_rgb(160, 170, 190)));

                            if let Some(size) = feature.size_km {
                                ui.label(format!("Size: {}", format::km(size)));
                            }

                            ui.label(feature.description);

                            // Fly to feature button
                            if let Some((lat, lon)) = feature.lat_lon
                                && ui.small_button("Fly to").clicked()
                            {
                                camera_commands.write(CameraCommand::FlyToFeature {
                                    body: selected_id,
                                    lat_deg: lat,
                                    lon_deg: lon,
                                });
                            }

                            ui.separator();
                        }
                    });
                }

                // Rings
                if !body.info.ring_features.is_empty() {
                    egui::CollapsingHeader::new("Rings").default_open(false).show(ui, |ui| {
                        for ring in &body.info.ring_features {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(ring.name).strong());

                            let radii_text = format!("{} – {}", format::km(ring.inner_km), format::km(ring.outer_km));
                            ui.label(radii_text);
                            ui.label(ring.description);

                            // View button
                            let mid_radius = (ring.inner_km + ring.outer_km) / 2.0;
                            if ui.small_button("View").clicked() {
                                camera_commands
                                    .write(CameraCommand::FlyToRing { body: selected_id, radius_km: mid_radius });
                            }

                            ui.separator();
                        }
                    });
                }

                // Moons
                let children = catalog.children(selected_id);
                if !children.is_empty() {
                    egui::CollapsingHeader::new(format!("Moons ({})", children.len())).default_open(false).show(
                        ui,
                        |ui| {
                            let major_moons: Vec<&crate::catalog::Body> = children
                                .iter()
                                .filter(|&&id| catalog.body(id).major)
                                .map(|&id| catalog.body(id))
                                .collect();

                            ui.horizontal_wrapped(|ui| {
                                for moon in &major_moons {
                                    if ui.button(&moon.name).clicked() {
                                        // Note: Can't directly mutate selection from here
                                        // This would need a message or resource change
                                    }
                                }

                                let minor_count = children.len() - major_moons.len();
                                if minor_count > 0 {
                                    ui.label(format!("+{} minor", minor_count));
                                }
                            });
                        },
                    );
                }

                // Footer: map credit
                if !body.info.map_credit.is_empty() {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!("Map: {}", body.info.map_credit))
                            .size(11.0)
                            .color(egui::Color32::from_rgb(120, 130, 150)),
                    );
                }
            });
        });

    if !open {
        selection.selected = None;
    }

    Ok(())
}

/// "Right now" section: apparent size, phase and eclipse state of a body at the current instant.
fn right_now(ui: &mut egui::Ui, catalog: &Catalog, states: &BodyStates, cam: &CameraState, id: BodyId) {
    use crate::astro::geometry::{
        angular_diameter, format_angle, illuminated_fraction, phase_angle, sunlight_fraction,
    };
    const SUN_RADIUS_KM: f64 = 695_700.0;

    let body = catalog.body(id);
    let pos = states.pos[id];
    let radius = body.radii_km.max_element();
    let sun =
        catalog.bodies.iter().find(|b| b.kind == BodyKind::Star).map_or(bevy::math::DVec3::ZERO, |b| states.pos[b.id]);

    // Candidate occluders: the parent, its other large moons, and this body's own large moons are
    // what can cast a shadow on it (or, for a planet, nothing but its moons' shadows matter here).
    let mut occluders: Vec<BodyId> = Vec::new();
    if let Some(parent) = body.parent.filter(|&p| catalog.body(p).kind != BodyKind::Star) {
        occluders.push(parent);
        occluders.extend(
            catalog
                .children(parent)
                .iter()
                .copied()
                .filter(|&c| c != id && catalog.body(c).radii_km.max_element() > 100.0),
        );
    }
    let eclipse = occluders
        .iter()
        .map(|&o| {
            (o, sunlight_fraction(pos, sun, SUN_RADIUS_KM, states.pos[o], catalog.body(o).radii_km.max_element()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1));

    let phase = phase_angle(pos, sun, cam.position);
    let earth = catalog.get("earth").filter(|&e| e != id);

    egui::CollapsingHeader::new("Right now").default_open(true).show(ui, |ui| {
        egui::Grid::new("now_grid").num_columns(2).striped(true).show(ui, |ui| {
            if let Some(e) = earth {
                let d = (pos - states.pos[e]).length();
                ui.label("Apparent size from Earth");
                ui.label(format_angle(angular_diameter(radius, d)));
                ui.end_row();
            }
            ui.label("Apparent size from here");
            ui.label(format_angle(angular_diameter(radius, (pos - cam.position).length())));
            ui.end_row();
            ui.label("Phase angle from here");
            ui.label(format!("{:.1}° ({:.0}% lit)", phase.to_degrees(), illuminated_fraction(phase) * 100.0));
            ui.end_row();
            ui.label("Sunlight");
            match eclipse {
                Some((o, f)) if f < 0.999 => {
                    let what = if f <= 0.0 { "total eclipse" } else { "partial eclipse" };
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 190, 90),
                        format!("{what} by {} ({:.0}% of the Sun visible)", catalog.body(o).name, f * 100.0),
                    );
                }
                _ => {
                    ui.label("full sunlight");
                }
            }
            ui.end_row();
        });
    });
}
