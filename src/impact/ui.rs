//! The Impact window (target, impactor, playback, report) and the aim marker.

use bevy::math::DVec3;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::aftermath::{self, DAY, YEAR};
use super::geography::{self, LandMask};
use super::physics::{self, CraterKind, Fate, Impactor, Outcome, Surface, Target, blast_damage, ignition};
use super::{
    ImpactScene, ImpactSettings, LaunchImpact, Report, ResetImpacts, can_target, dir_from_lat_lon, is_gas_giant,
    target_of,
};
use crate::SimClock;
use crate::astro::frames;
use crate::camera::CameraRig;
use crate::catalog::{BodyId, Catalog};
use crate::sim::BodyStates;
use crate::state::{CameraCommand, CameraState, MainCamera, Selection, ViewSettings};

/// Energy of the Hiroshima bomb (15 kt), J.
const HIROSHIMA_J: f64 = 15.0 * physics::KILOTON_J;
/// Fastest arrival at Earth's distance for something bound to the Sun, km/s.
const MAX_SPEED_KM_S: f64 = 72.0;
const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 80, 60);

/// Impactor of a preset, and where on Earth it fell (latitude, longitude, water depth m).
struct Preset {
    name: &'static str,
    note: &'static str,
    diameter_m: f64,
    density: f64,
    velocity_km_s: f64,
    angle_deg: f64,
    place: Option<(f64, f64, f64)>,
}

const PRESETS: [Preset; 6] = [
    Preset {
        name: "Chelyabinsk",
        note: "Russia, 2013: airburst that shattered windows across a city",
        diameter_m: 19.0,
        density: 3300.0,
        velocity_km_s: 19.0,
        angle_deg: 18.0,
        place: Some((54.8, 61.1, 0.0)),
    },
    Preset {
        name: "Tunguska",
        note: "Siberia, 1908: airburst that flattened 2 000 km² of forest",
        diameter_m: 60.0,
        density: 2000.0,
        velocity_km_s: 20.0,
        angle_deg: 45.0,
        place: Some((60.9, 101.9, 0.0)),
    },
    Preset {
        name: "Barringer",
        note: "Arizona, 50 000 years ago: iron meteorite, 1.2 km crater",
        diameter_m: 40.0,
        density: 7800.0,
        velocity_km_s: 20.0,
        angle_deg: 45.0,
        place: Some((35.03, -111.02, 0.0)),
    },
    Preset {
        name: "Chicxulub",
        note: "Yucatán, 66 million years ago: the end of the dinosaurs",
        diameter_m: 12_000.0,
        density: 2700.0,
        velocity_km_s: 20.0,
        angle_deg: 60.0,
        place: Some((21.3, -89.5, 100.0)),
    },
    Preset {
        name: "Theia",
        note: "4.5 billion years ago: the giant impact that made the Moon",
        diameter_m: 6_000_000.0,
        density: 3500.0,
        velocity_km_s: 11.2,
        angle_deg: 45.0,
        place: None,
    },
    Preset {
        name: "Planet killer",
        note: "Enough energy to shatter the Earth for good",
        diameter_m: 9_000_000.0,
        density: 5000.0,
        velocity_km_s: 40.0,
        angle_deg: 60.0,
        place: None,
    },
];

const COMPOSITIONS: [(&str, f64); 4] =
    [("Comet (ice)", 600.0), ("Carbonaceous", 1500.0), ("Stony", 3000.0), ("Iron", 7800.0)];

/// Draws the Impact window.
#[allow(clippy::too_many_arguments)]
pub fn impact_window(
    mut contexts: EguiContexts,
    mut settings: ResMut<ImpactSettings>,
    mut scene: ResMut<ImpactScene>,
    selection: Res<Selection>,
    mut clock: ResMut<SimClock>,
    (land, mut rig): (Res<LandMask>, ResMut<CameraRig>),
    mut camera: MessageWriter<CameraCommand>,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    mut launch: MessageWriter<LaunchImpact>,
    mut reset: MessageWriter<ResetImpacts>,
    keys: Res<ButtonInput<KeyCode>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let immersive = super::is_immersive_now(&settings, &scene);
    if !ctx.egui_wants_keyboard_input() && keys.just_pressed(KeyCode::KeyI) {
        if immersive {
            // The window is hidden, not closed: bring everything back.
            settings.immersive = false;
            settings.open = true;
            return Ok(());
        }
        settings.open = !settings.open;
    }
    if immersive {
        control_bar(ctx, &mut settings, &mut scene, &mut rig);
        return Ok(());
    }
    let (Some(catalog), Some(states)) = (catalog, states) else { return Ok(()) };
    if !settings.open || states.pos.len() != catalog.bodies.len() {
        settings.hover = None;
        return Ok(());
    }
    if let Some(id) = selection.selected
        && can_target(&catalog, id)
        && settings.target != Some(id)
    {
        settings.target = Some(id);
        settings.ocean_depth_m = 0.0;
    }

    let mut open = true;
    egui::Window::new("☄ Impact")
        .id(egui::Id::new("impact_window"))
        .open(&mut open)
        .default_pos([320.0, 12.0])
        .default_width(350.0)
        .default_height(680.0)
        .vscroll(true)
        .show(ctx, |ui| {
            let s = &mut *settings;
            let Some(id) = s.target else {
                ui.weak("Select a planet, moon or asteroid to hit.");
                return;
            };
            let body = catalog.body(id);
            ui.heading(format!("Target: {}", body.name));
            if is_gas_giant(&catalog, id) {
                ui.weak("No solid surface: the impactor explodes in the atmosphere.");
            }

            ui.horizontal_wrapped(|ui| {
                for p in &PRESETS {
                    if ui.small_button(p.name).on_hover_text(p.note).clicked() {
                        s.diameter_m = p.diameter_m;
                        s.density = p.density;
                        s.velocity_km_s = p.velocity_km_s;
                        s.angle_deg = p.angle_deg;
                        if let Some((lat, lon, depth)) = p.place.filter(|_| body.key == "earth") {
                            (s.lat_deg, s.lon_deg, s.ocean_depth_m) = (lat, lon, depth);
                            camera.write(CameraCommand::FlyToFeature { body: id, lat_deg: lat, lon_deg: lon });
                        }
                    }
                }
            });
            ui.separator();
            place_controls(ui, s, id, &catalog, &land, &mut camera);
            ui.separator();
            impactor_controls(ui, s, body.escape_velocity().unwrap_or(0.0));
            ui.separator();

            // What these settings would do, before launching.
            let preview = target_of(&catalog, &states, id, clock.jd, s.ocean_depth_m).map(|target| {
                let impactor = Impactor {
                    diameter: s.diameter_m,
                    density: s.density,
                    velocity: s.velocity_km_s * 1000.0,
                    angle_deg: s.angle_deg,
                };
                physics::simulate(&impactor, &target)
            });
            if let Some(o) = &preview {
                ui.label(headline(o, is_gas_giant(&catalog, id)));
            }

            let destroyed = scene.destroyed.contains(&id);
            let button = egui::Button::new(egui::RichText::new("☄  LAUNCH").strong().size(16.0))
                .fill(egui::Color32::from_rgb(170, 40, 30));
            ui.add_enabled_ui(!destroyed, |ui| {
                if ui.add_sized([ui.available_width(), 32.0], button).clicked() {
                    launch.write(LaunchImpact);
                }
            });
            if destroyed {
                ui.weak("This body no longer exists. Reset to bring it back.");
            }

            playback_controls(ui, s, &mut scene, &mut rig);
            aftermath_panel(ui, &mut scene, id, &mut clock);

            let touched = !scene.scars.is_empty() || !scene.global.is_empty() || !scene.destroyed.is_empty();
            if (touched || scene.active.is_some()) && ui.button("Reset all impacts").clicked() {
                reset.write(ResetImpacts);
            }
            ui.collapsing("Advanced", |ui| {
                ui.checkbox(&mut s.immersive, "Hide the panels while it plays");
                ui.checkbox(&mut s.auto_camera, "Automatic camera")
                    .on_hover_text("Follows the action until you move the camera yourself");
                ui.checkbox(&mut s.show_aftermath, "Continue into the aftermath")
                    .on_hover_text("After the explosion, run through the following days, years and decades");
                ui.add(egui::Slider::new(&mut s.particle_budget, 20_000..=400_000).logarithmic(true).text("Particles"));
            });
            if let Some(report) = &scene.last {
                ui.separator();
                egui::CollapsingHeader::new(format!("Results: {}", catalog.body(report.body).name))
                    .default_open(true)
                    .show(ui, |ui| show_report(ui, report, &mut s.observer_km));
            }
        });
    settings.open = open;
    Ok(())
}

fn impactor_controls(ui: &mut egui::Ui, s: &mut ImpactSettings, escape_km_s: f64) {
    egui::Grid::new("impactor_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
        ui.label("Diameter");
        ui.add(
            egui::Slider::new(&mut s.diameter_m, 1.0..=10_000_000.0)
                .logarithmic(true)
                .custom_formatter(|v, _| fmt_len(v))
                .custom_parser(parse_len),
        )
        .on_hover_text("Click the value to type it, e.g. \"350 m\" or \"12 km\"");
        ui.end_row();

        ui.label("Composition");
        ui.horizontal(|ui| {
            let name = COMPOSITIONS.iter().find(|c| (c.1 - s.density).abs() < 1.0).map_or("Custom", |c| c.0);
            egui::ComboBox::from_id_salt("composition").selected_text(name).show_ui(ui, |ui| {
                for (name, density) in COMPOSITIONS {
                    ui.selectable_value(&mut s.density, density, name);
                }
            });
            ui.add(egui::DragValue::new(&mut s.density).range(100.0..=20_000.0).speed(20.0).suffix(" kg/m³"));
        });
        ui.end_row();

        let v_min = escape_km_s.clamp(0.1, MAX_SPEED_KM_S - 1.0);
        s.velocity_km_s = s.velocity_km_s.clamp(v_min, MAX_SPEED_KM_S);
        ui.label("Velocity");
        ui.add(egui::Slider::new(&mut s.velocity_km_s, v_min..=MAX_SPEED_KM_S).suffix(" km/s")).on_hover_text(
            "Arrival speed. The minimum is the escape velocity of the target; at Earth's distance, \
             72 km/s is the most a body bound to the Sun can reach.",
        );
        ui.end_row();

        ui.label("Angle");
        ui.add(egui::Slider::new(&mut s.angle_deg, 5.0..=90.0).suffix("°"))
            .on_hover_text("Above the horizon. 45° is the most likely angle.");
        ui.end_row();

        ui.label("Comes from");
        ui.add(egui::Slider::new(&mut s.azimuth_deg, 0.0..=360.0).suffix("°"))
            .on_hover_text("Compass direction, clockwise from north (90° = east)");
        ui.end_row();
    });
}

fn place_controls(
    ui: &mut egui::Ui,
    s: &mut ImpactSettings,
    id: BodyId,
    catalog: &Catalog,
    land: &LandMask,
    camera: &mut MessageWriter<CameraCommand>,
) {
    let earth = catalog.body(id).key == "earth";
    ui.label(egui::RichText::new("🎯 Click on the globe to choose where it falls").strong().color(ACCENT));
    ui.weak("Shift+click launches at once. Drag to turn the globe.");
    egui::Grid::new("place_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
        if earth {
            ui.label("Place");
            egui::ComboBox::from_id_salt("impact_place")
                .selected_text(geography::describe(s.lat_deg, s.lon_deg, land))
                .width(210.0)
                .show_ui(ui, |ui| {
                    for (name, lat, lon) in geography::PLACES {
                        if ui.selectable_label(false, name).clicked() {
                            s.aim_at(lat, lon, Some(catalog), land);
                            camera.write(CameraCommand::FlyToFeature { body: id, lat_deg: lat, lon_deg: lon });
                        }
                    }
                });
            ui.end_row();
        }
        let (lat, lon) = (s.lat_deg, s.lon_deg);
        ui.label("Latitude");
        ui.add(egui::Slider::new(&mut s.lat_deg, -90.0..=90.0).suffix("°").max_decimals(2));
        ui.end_row();
        ui.label("Longitude");
        ui.add(egui::Slider::new(&mut s.lon_deg, -180.0..=180.0).suffix("°").max_decimals(2));
        ui.end_row();
        if (lat, lon) != (s.lat_deg, s.lon_deg) {
            let (lat, lon) = (s.lat_deg, s.lon_deg);
            s.aim_at(lat, lon, Some(catalog), land);
        }
        if earth {
            ui.label("Ocean");
            ui.horizontal(|ui| {
                let mut on = s.ocean_depth_m > 0.0;
                if ui.checkbox(&mut on, "").changed() {
                    s.ocean_depth_m = if on { 4000.0 } else { 0.0 };
                }
                if on {
                    ui.add(
                        egui::DragValue::new(&mut s.ocean_depth_m).range(1.0..=11_000.0).speed(20.0).suffix(" m deep"),
                    );
                }
            });
            ui.end_row();
        }
    });
    if ui.small_button("Show the target point").clicked() {
        camera.write(CameraCommand::FlyToFeature { body: id, lat_deg: s.lat_deg, lon_deg: s.lon_deg });
    }
}

/// The state of the planet after its impacts, and jumps ahead in time.
fn aftermath_panel(ui: &mut egui::Ui, scene: &mut ImpactScene, id: BodyId, clock: &mut SimClock) {
    if scene.scars.get(&id).is_none_or(|s| s.is_empty()) || scene.active_time().is_some_and(|t| t < 0.0) {
        return;
    }
    ui.separator();
    ui.strong("Aftermath");
    if let Some((c, scar, age)) = scene.climate(id) {
        let a = scar.aftermath.as_ref().expect("climate needs an aftermath");
        ui.label(format!("{} after the impact", fmt_span(age)));
        ui.label(aftermath::describe(&c, a, age));
        egui::Grid::new("climate_grid").num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            row(ui, "Sunlight at the ground", format!("{:.0} %", c.sunlight * 100.0));
            if a.living {
                row(ui, "Global temperature", fmt_change(c.temperature));
                row(ui, "Vegetation lost", format!("{:.0} %", c.dead * 100.0));
                row(ui, "Cities still lit", format!("{:.0} %", c.lights * 100.0));
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Skip ahead:");
        for (name, span) in [
            ("1 day", DAY),
            ("1 week", 7.0 * DAY),
            ("1 month", 30.0 * DAY),
            ("1 year", YEAR),
            ("10 years", 10.0 * YEAR),
            ("100 years", 100.0 * YEAR),
        ] {
            if ui.small_button(name).clicked() {
                scene.skip(span, clock);
            }
        }
    });
}

/// The controls left on screen while an impact plays in the immersive mode.
fn control_bar(ctx: &egui::Context, s: &mut ImpactSettings, scene: &mut ImpactScene, rig: &mut CameraRig) {
    egui::Area::new(egui::Id::new("impact_controls")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -18.0]).show(
        ctx,
        |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_black_alpha(140))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_width(560.0);
                    ui.horizontal(|ui| {
                        if ui.button(if scene.playing { "⏸" } else { "▶" }).on_hover_text("Space").clicked() {
                            scene.playing = !scene.playing;
                        }
                        ui.add(egui::Slider::new(&mut s.cinematic_pace, 0.1..=3.0).text("Pace").show_value(false));
                        if scene.active_time().is_some_and(|t| t > 0.0) {
                            for (name, span) in
                                [("+1 h", 3600.0), ("+1 day", DAY), ("+1 month", 30.0 * DAY), ("+1 year", YEAR)]
                            {
                                if ui.small_button(name).clicked() {
                                    scene.skip(span, &mut SimClock::default());
                                }
                            }
                        }
                        if ui.small_button("End").on_hover_text("Jump to the end and explore").clicked() {
                            scene.skip(f64::MAX, &mut SimClock::default());
                        }
                        if ui.small_button("Panels").on_hover_text("Bring the panels back").clicked() {
                            s.immersive = false;
                        }
                        if s.auto_camera && rig.is_touched() && ui.small_button("🎥 Auto").clicked() {
                            rig.release();
                        }
                    });
                    progress_bar(ui, scene);
                });
        },
    );
}

/// Progress on the same exponential scale as the cinematic clock, so the bar advances evenly.
fn progress_bar(ui: &mut egui::Ui, scene: &ImpactScene) {
    let (Some(t), Some(a)) = (scene.active_time(), scene.active.as_ref()) else { return };
    let scale = |t: f64| (t.abs() + 1.0).ln() * t.signum();
    let progress = (scale(t) - scale(a.start)) / (scale(a.end) - scale(a.start)).max(1e-9);
    ui.add(egui::ProgressBar::new(progress.clamp(0.0, 1.0) as f32).desired_height(6.0));
}

fn playback_controls(ui: &mut egui::Ui, s: &mut ImpactSettings, scene: &mut ImpactScene, rig: &mut CameraRig) {
    let Some(t) = scene.active_time() else { return };
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button(if scene.playing { "⏸" } else { "▶" }).clicked() {
            scene.playing = !scene.playing;
        }
        ui.label(if t < 0.0 { format!("Impact in {}", fmt_time(-t)) } else { format!("{} after impact", fmt_span(t)) });
        if ui.small_button("Skip to the end").clicked() {
            scene.skip(f64::MAX, &mut SimClock::default());
        }
    });
    if s.auto_camera && rig.is_touched() && ui.small_button("🎥 Back to the automatic camera").clicked() {
        rig.release();
    }
    ui.checkbox(&mut s.cinematic, "Cinematic time")
        .on_hover_text("Slow motion around the impact, then faster and faster as things get slower");
    if s.cinematic {
        ui.add(egui::Slider::new(&mut s.cinematic_pace, 0.2..=3.0).text("Pace"));
    } else {
        ui.add(egui::Slider::new(&mut s.rate, 0.01..=10_000.0).logarithmic(true).suffix("×").text("Speed"));
    }
    progress_bar(ui, scene);
}

/// One-line summary of what an impact does.
fn headline(o: &Outcome, gas_giant: bool) -> String {
    let energy = fmt_tnt(o.entry_energy);
    match (o.fate, o.entry.airburst_altitude, &o.crater) {
        (Fate::Disrupted, ..) => format!("{energy}: the target is shattered"),
        (Fate::StronglyDisturbed, ..) => format!("{energy}: giant impact, the surface melts"),
        _ if gas_giant => format!("{energy}: explosion in the cloud tops"),
        (_, Some(z), _) => format!("{energy}: airburst at {}", fmt_len(z)),
        (_, None, Some(c)) => format!("{energy}: crater {} wide", fmt_len(c.final_diameter)),
        _ => energy,
    }
}

/// Energy as TNT equivalent.
fn fmt_tnt(j: f64) -> String {
    let mt = j / physics::MEGATON_J;
    if mt < 1.0 {
        format!("{:.3} kt TNT", mt * 1000.0)
    } else if mt < 1.0e5 {
        format!("{mt:.0} Mt TNT")
    } else {
        format!("{} Mt TNT", fmt_sci(mt))
    }
}

/// Reads "350", "350 m" or "12 km" as metres.
fn parse_len(text: &str) -> Option<f64> {
    let t = text.trim().replace(['\u{202F}', ' '], "").to_lowercase();
    let (number, unit) = match t.strip_suffix("km") {
        Some(n) => (n, 1000.0),
        None => (t.strip_suffix('m').unwrap_or(&t), 1.0),
    };
    number.parse::<f64>().ok().map(|v| v * unit)
}

/// A change of temperature, without a "-0.0".
fn fmt_change(kelvin: f64) -> String {
    format!("{:+.1} °C", (kelvin * 10.0).round() / 10.0 + 0.0)
}

fn row(ui: &mut egui::Ui, name: &str, value: String) {
    ui.label(name);
    ui.label(value);
    ui.end_row();
}

fn show_report(ui: &mut egui::Ui, report: &Report, observer_km: &mut f64) {
    let (o, target) = (&report.outcome, &report.target);
    egui::Grid::new("report_grid").num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
        row(ui, "Energy", fmt_energy(o.entry_energy));
        row(ui, "", fmt_tnt(o.entry_energy));
        row(ui, "", format!("{} × Hiroshima", fmt_count(o.entry_energy / HIROSHIMA_J)));
        row(ui, "Impactor mass", format!("{} kg", fmt_sci(o.impactor_mass)));
        if let Some(z) = o.entry.breakup_altitude {
            row(ui, "Breaks up at", fmt_len(z));
        }
        if let Some(z) = o.entry.airburst_altitude {
            row(ui, "Airburst at", fmt_len(z));
        } else if !report.gas_giant {
            row(ui, "Speed at the ground", format!("{:.1} km/s", o.entry.surface_velocity / 1000.0));
        }
        if let Some(c) = &o.crater {
            let kind = match c.kind {
                CraterKind::Simple => "simple bowl",
                CraterKind::Complex => "complex",
                CraterKind::MeltProvince => "melt province",
            };
            row(ui, "Crater", format!("{} wide, {kind}", fmt_len(c.final_diameter)));
            row(ui, "Crater depth", fmt_len(c.final_depth));
            row(ui, "Transient cavity", fmt_len(c.transient_diameter));
            row(ui, "Opens in", fmt_time(c.formation_time));
            row(ui, "Molten rock", fmt_volume(c.melt_volume));
        }
        if let Some(r) = o.fireball_radius {
            row(ui, "Fireball radius", fmt_len(r));
        }
        if let Some(t) = o.irradiation_time {
            row(ui, "Heat lasts", fmt_time(t));
        }
        if let Some(m) = o.richter {
            row(ui, "Earthquake", format!("magnitude {m:.1}"));
        }
    });

    if o.fate == Fate::Intact && !report.gas_giant {
        let reach = damage_radii(o, target);
        if !reach.is_empty() {
            ui.add_space(6.0);
            ui.strong("Reach of the damage");
            egui::Grid::new("damage_grid").num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
                for (what, r) in reach {
                    row(ui, what, fmt_len(r));
                }
            });
        }
    }

    if o.fate == Fate::Intact && !report.gas_giant {
        ui.add_space(6.0);
        observer(ui, o, target, observer_km);
    }

    ui.add_space(6.0);
    ui.strong("The planet");
    ui.label(match o.fate {
        Fate::Disrupted => "Shattered: the energy exceeds what holds it together.",
        Fate::StronglyDisturbed => "Giant impact: the crust melts into a magma ocean and debris reaches orbit.",
        Fate::Intact if report.gas_giant => "Dark scars in the clouds, gone within weeks or months.",
        Fate::Intact if target.atmosphere.is_none() => "One more crater; nothing else changes.",
        Fate::Intact if o.surface_energy > 1.0e23 => {
            "Global catastrophe: falling ejecta heat the sky and start fires, dust and soot block the Sun for months."
        }
        Fate::Intact if o.surface_energy > 1.0e20 => "Regional catastrophe, with possible effects on the climate.",
        Fate::Intact => "Local effects only.",
    });
    ui.label(format!("Energy / binding energy: {}", fmt_sci(o.entry_energy / o.binding_energy)));
    // Collins et al. (2005), Table 5.
    ui.label(match o.momentum_ratio {
        r if r < 1.0e-3 => "Orbit: no noticeable change",
        r if r < 1.0e-2 => "Orbit: noticeable change",
        r if r < 0.1 => "Orbit: substantial change",
        _ => "Orbit: completely changed",
    });
    ui.label(match o.angular_momentum_ratio {
        r if r < 1.0e-2 => "Rotation: no noticeable change",
        r if r < 0.1 => "Rotation: day length and tilt change noticeably",
        r if r < 1.0 => "Rotation: substantial change",
        _ => "Rotation: completely changed",
    });
    ui.add_space(4.0);
    ui.weak("Model: Collins, Melosh & Marcus (2005). Its calibration is for Earth; elsewhere it is an estimate.");
}

/// What someone standing at a chosen distance goes through, in order of arrival.
fn observer(ui: &mut egui::Ui, o: &Outcome, target: &Target, km: &mut f64) {
    ui.strong("If you were standing at…");
    let farthest = std::f64::consts::PI * target.radius / 1000.0;
    *km = km.clamp(0.1, farthest);
    ui.add(egui::Slider::new(km, 0.1..=farthest).logarithmic(true).custom_formatter(|v, _| fmt_len(v * 1000.0)));
    let r = *km * 1000.0;
    if o.crater.is_some_and(|c| r < c.final_diameter / 2.0) {
        ui.label("You are inside the crater: vaporised or buried.");
        return;
    }

    let mut events: Vec<(f64, String)> = Vec::new();
    let heat = o.thermal_exposure(r, target);
    if heat.is_infinite() {
        events.push((0.0, "engulfed by the fireball".into()));
    } else if heat > 0.0 {
        let reaches = |mj| heat >= physics::ignition_exposure(mj, o.blast_energy);
        let effect = if reaches(ignition::CLOTHING) {
            "clothes and buildings catch fire"
        } else if reaches(ignition::THIRD_DEGREE_BURNS) {
            "third-degree burns, grass and paper burn"
        } else if reaches(ignition::SECOND_DEGREE_BURNS) {
            "second-degree burns, trees ignite"
        } else if reaches(ignition::FIRST_DEGREE_BURNS) {
            "first-degree burns"
        } else {
            "a warm flash of light"
        };
        events.push((0.0, format!("Heat: {effect}")));
    }
    if let Some(m) = o.effective_magnitude(r, target).filter(|&m| m > 0.0) {
        events.push((o.seismic_arrival(r), format!("Quake: Mercalli {}", physics::mercalli(m))));
    }
    if let Some(t) = o.ejecta_arrival(r, target) {
        let depth = o.ejecta_thickness(r);
        if depth > 1.0e-6 {
            let depth = if depth >= 1.0 {
                fmt_len(depth)
            } else if depth >= 0.01 {
                format!("{:.0} cm", depth * 100.0)
            } else {
                "a dusting".into()
            };
            events.push((t, format!("Falling debris: {depth}")));
        }
    }
    if let Some(t) = o.blast_arrival(r, target) {
        let p = o.overpressure(r, target);
        let effect = if p >= blast_damage::VEHICLES_DISPLACED {
            "everything is swept away"
        } else if p >= blast_damage::STEEL_BUILDINGS_COLLAPSE {
            "steel buildings collapse"
        } else if p >= blast_damage::TRUSS_BRIDGES_COLLAPSE {
            "bridges collapse"
        } else if p >= blast_damage::WALL_BUILDINGS_COLLAPSE {
            "brick buildings collapse"
        } else if p >= blast_damage::WOOD_BUILDINGS_COLLAPSE {
            "wooden houses collapse"
        } else if p >= blast_damage::WINDOWS_SHATTER {
            "windows shatter"
        } else {
            "a loud boom"
        };
        if p > 100.0 {
            let wind = o.peak_wind(r, target) * 3.6;
            events.push((t, format!("Blast: {effect}, wind {} km/h", fmt_count(wind))));
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    if events.is_empty() {
        ui.weak("You notice nothing.");
    }
    egui::Grid::new("observer_grid").num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
        for (t, what) in events {
            ui.label(if t < 0.5 { "at once".into() } else { fmt_time(t) });
            ui.add(egui::Label::new(what).wrap());
            ui.end_row();
        }
    });
}

/// How far each kind of damage reaches, metres along the surface.
fn damage_radii(o: &Outcome, target: &Target) -> Vec<(&'static str, f64)> {
    let mut out = Vec::new();
    // Heat and blast thresholds were measured in Earth's air; they mean nothing without one.
    if target.atmosphere.is_some() {
        for (what, mj) in [
            ("Clothing ignites", ignition::CLOTHING),
            ("Third-degree burns", ignition::THIRD_DEGREE_BURNS),
            ("Trees ignite", ignition::DECIDUOUS_TREES),
        ] {
            let threshold = physics::ignition_exposure(mj, o.blast_energy);
            if let Some(r) = o.radius_where(target, threshold, |o, r, t| o.thermal_exposure(r, t)) {
                out.push((what, r));
            }
        }
        for (what, pa) in [
            ("Steel buildings collapse", blast_damage::STEEL_BUILDINGS_COLLAPSE),
            ("Wooden houses collapse", blast_damage::WOOD_BUILDINGS_COLLAPSE),
            ("Windows shatter", blast_damage::WINDOWS_SHATTER),
        ] {
            if let Some(r) = o.radius_where(target, pa, |o, r, t| o.overpressure(r, t)) {
                out.push((what, r));
            }
        }
    }
    let shaking = |o: &Outcome, r: f64, t: &Target| o.effective_magnitude(r, t).unwrap_or(f64::MIN);
    if let Some(r) = o.radius_where(target, 6.0, shaking) {
        out.push(("Buildings damaged by the quake", r));
    }
    out
}

/// Screen position (egui points) of a surface point of a body, if it faces the camera and the body is
/// large enough on screen.
fn project(
    normal_local: DVec3,
    id: BodyId,
    catalog: &Catalog,
    states: &BodyStates,
    cam_state: &CameraState,
    (camera, cam_tf): (&Camera, &GlobalTransform),
    points_per_pixel: f32,
) -> Option<egui::Pos2> {
    let normal = states.orient[id] * normal_local;
    let radius = (normal_local / catalog.body(id).radii_km).length().recip();
    let to_point = states.pos[id] + normal * radius - cam_state.position;
    if normal.dot(to_point) > 0.0 || radius / to_point.length() < 0.02 {
        return None;
    }
    let p = camera.world_to_viewport(cam_tf, frames::to_render(to_point).as_vec3()).ok()? * points_per_pixel;
    Some(egui::pos2(p.x, p.y))
}

/// Marks the chosen impact point and the one under the mouse.
#[allow(clippy::too_many_arguments)]
pub fn aim_marker(
    mut contexts: EguiContexts,
    settings: Res<ImpactSettings>,
    scene: Res<ImpactScene>,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    cam_state: Res<CameraState>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    land: Res<LandMask>,
    time: Res<Time<Real>>,
) -> Result {
    if !settings.open || scene.active.is_some() {
        return Ok(());
    }
    let (Some(id), Some(catalog), Some(states)) = (settings.target, catalog, states) else { return Ok(()) };
    let (Ok(cam), Ok(window)) = (cam_q.single(), windows.single()) else { return Ok(()) };
    if states.pos.len() != catalog.bodies.len() || scene.destroyed.contains(&id) {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let scale = window.scale_factor() / ctx.pixels_per_point();
    let at = |lat, lon| project(dir_from_lat_lon(lat, lon), id, &catalog, &states, &cam_state, cam, scale);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("impact_aim")));
    let crosshair = |p: egui::Pos2, radius: f32, stroke: egui::Stroke| {
        painter.circle_stroke(p, radius, stroke);
        for d in [egui::vec2(0.0, -1.0), egui::vec2(0.0, 1.0), egui::vec2(-1.0, 0.0), egui::vec2(1.0, 0.0)] {
            painter.line_segment([p + d * radius * 0.65, p + d * radius * 1.7], stroke);
        }
    };
    // Once something has fallen there, the crater itself marks the spot.
    let aimed = dir_from_lat_lon(settings.lat_deg, settings.lon_deg);
    let hit = scene.scars.get(&id).is_some_and(|s| s.iter().any(|s| s.center.dot(aimed) > 0.9999));
    if !hit && let Some(p) = at(settings.lat_deg, settings.lon_deg) {
        let pulse = (time.elapsed_secs() * 1.2).fract();
        painter.circle_stroke(p, 11.0 + 22.0 * pulse, egui::Stroke::new(1.5, ACCENT.gamma_multiply(1.0 - pulse)));
        painter.circle_filled(p, 2.5, ACCENT);
        crosshair(p, 11.0, egui::Stroke::new(2.0, ACCENT));
        for (offset, color) in [(1.0, egui::Color32::from_black_alpha(200)), (0.0, ACCENT)] {
            painter.text(
                p + egui::vec2(offset, 22.0 + offset),
                egui::Align2::CENTER_TOP,
                "impact point",
                egui::FontId::proportional(12.0),
                color,
            );
        }
    }
    if let Some((lat, lon)) = settings.hover
        && let Some(p) = at(lat, lon)
    {
        crosshair(p, 8.0, egui::Stroke::new(1.0, egui::Color32::WHITE));
        let place = if catalog.body(id).key == "earth" {
            format!("\n{}", geography::describe(lat, lon, &land))
        } else {
            String::new()
        };
        let (ns, ew) = (if lat >= 0.0 { 'N' } else { 'S' }, if lon >= 0.0 { 'E' } else { 'W' });
        let text = format!("{:.1}° {ns}, {:.1}° {ew}{place}\nclick to aim here", lat.abs(), lon.abs());
        let font = egui::FontId::proportional(12.0);
        let galley = painter.layout_no_wrap(text, font, egui::Color32::WHITE);
        let rect = egui::Rect::from_min_size(p + egui::vec2(18.0, 10.0), galley.size());
        painter.rect_filled(rect.expand(5.0), 5.0, egui::Color32::from_black_alpha(170));
        painter.galley(rect.min, galley, egui::Color32::WHITE);
    }
    Ok(())
}

/// Labels the scars of past impacts, so that even a crater far smaller than a pixel can be found again.
pub fn scar_markers(
    mut contexts: EguiContexts,
    scene: Res<ImpactScene>,
    catalog: Option<Res<Catalog>>,
    states: Option<Res<BodyStates>>,
    cam_state: Res<CameraState>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    view: Res<ViewSettings>,
) -> Result {
    let (Some(catalog), Some(states)) = (catalog, states) else { return Ok(()) };
    let (Ok(cam), Ok(window)) = (cam_q.single(), windows.single()) else { return Ok(()) };
    if !view.show_labels || scene.active.is_some() || scene.scars.is_empty() || states.pos.len() != catalog.bodies.len()
    {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let scale = window.scale_factor() / ctx.pixels_per_point();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("impact_scars")));
    for (&id, scars) in &scene.scars {
        if scene.destroyed.contains(&id) {
            continue;
        }
        for s in scars.iter().filter(|s| scene.clock > s.t0) {
            let Some(p) = project(s.center, id, &catalog, &states, &cam_state, cam, scale) else { continue };
            let color = egui::Color32::from_rgb(255, 170, 120);
            let distance = (states.pos[id] - cam_state.position).length() - catalog.body(id).mean_radius_km;
            // Right above the crater there is nothing to point out.
            if distance < s.final_radius_km as f64 * 12.0 {
                continue;
            }
            let tip = p + egui::vec2(14.0, -14.0);
            painter.circle_filled(p, 2.0, color);
            painter.line_segment([p, tip], egui::Stroke::new(1.0, color));
            let what = if s.final_radius_km > 0.01 {
                format!("crater {}", fmt_len(s.final_radius_km as f64 * 2000.0))
            } else {
                format!("airburst of a {} body", fmt_len(s.diameter_m))
            };
            painter.text(
                tip + egui::vec2(3.0, 0.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{what}, {} ago", fmt_span(scene.clock - s.t0)),
                egui::FontId::proportional(12.0),
                color,
            );
        }
    }
    Ok(())
}

/// The flash of the explosion, and captions telling what is happening.
pub fn show_captions(mut contexts: EguiContexts, scene: Res<ImpactScene>) -> Result {
    let ctx = contexts.ctx_mut()?;
    if scene.flash > 0.004 {
        let white = egui::Color32::from_white_alpha((scene.flash.min(1.0) * 235.0) as u8);
        ctx.layer_painter(egui::LayerId::background()).rect_filled(ctx.content_rect(), 0.0, white);
    }
    let (Some(t), Some(a)) = (scene.active_time(), scene.active.as_ref()) else { return Ok(()) };
    let climate = scene.climate(a.body).filter(|_| t > DAY);
    let caption = if let Some((c, s, age)) = &climate {
        s.aftermath.as_ref().map(|m| aftermath::describe(c, m, *age).to_string())
    } else {
        a.story.iter().rev().find(|(at, _)| t >= *at).map(|(_, text)| text.clone())
    };
    egui::Area::new(egui::Id::new("impact_captions"))
        .anchor(egui::Align2::CENTER_TOP, [0.0, 26.0])
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_black_alpha(130))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(18, 8))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(560.0);
                        let sign = if t < 0.0 { "\u{2212}" } else { "+" };
                        ui.label(
                            egui::RichText::new(format!("T {sign} {}", fmt_span(t.abs())))
                                .size(24.0)
                                .color(egui::Color32::WHITE),
                        );
                        if let Some(text) = caption {
                            ui.label(egui::RichText::new(text).size(15.0).color(egui::Color32::from_gray(225)));
                        }
                        if let Some((c, s, _)) = &climate
                            && s.aftermath.as_ref().is_some_and(|a| a.living)
                            && (c.temperature < -0.1 || c.sunlight < 0.99)
                        {
                            ui.label(
                                egui::RichText::new(format!(
                                    "sunlight {:.0} %   ·   {}   ·   vegetation lost {:.0} %",
                                    c.sunlight * 100.0,
                                    fmt_change(c.temperature),
                                    c.dead * 100.0,
                                ))
                                .size(13.0)
                                .color(egui::Color32::from_rgb(255, 190, 140)),
                            );
                        }
                    });
                });
        });
    Ok(())
}

/// Captions for an impact: when each thing happens (impact time, s) and what it is.
pub fn tell_story(o: &Outcome, target: &Target, gas_giant: bool, reentry: bool, fires: bool) -> Vec<(f64, String)> {
    let mut story = vec![(f64::MIN, format!("Approaching: {}", fmt_tnt(o.entry_energy)))];
    let mut tell = |t: f64, text: String| story.push((t, text));
    let quake = o.richter.unwrap_or(0.0);
    let reach =
        |pa: f64| o.radius_where(target, pa, |o, r, t| o.overpressure(r, t)).filter(|_| target.atmosphere.is_some());
    match (o.fate, &o.crater, o.entry.airburst_altitude) {
        (Fate::Disrupted, ..) => {
            tell(0.0, "The impact carries more energy than what holds the planet together".into());
            tell(300.0, "The planet comes apart".into());
            return story;
        }
        (Fate::StronglyDisturbed, ..) => {
            tell(0.0, "Giant impact: the crust melts and rock vapour wraps the globe".into());
            tell(3600.0, "Debris settles into a disc in orbit, where a moon may form".into());
            return story;
        }
        _ if gas_giant => {
            tell(0.0, "The impactor explodes under the cloud tops".into());
            tell(120.0, "A plume rises thousands of kilometres above the clouds".into());
            tell(1200.0, "The plume falls back, leaving a dark stain".into());
            return story;
        }
        (_, _, Some(z)) => {
            tell(0.0, format!("Airburst at {}: the body shatters before reaching the ground", fmt_len(z)))
        }
        (_, Some(c), _) => {
            tell(0.0, format!("Impact at {:.0} km/s: rock turns to vapour", o.entry.surface_velocity / 1000.0));
            tell(
                (0.15 * c.formation_time).max(1.0),
                format!(
                    "The ground opens: a cavity {} wide and a magnitude {quake:.1} quake",
                    fmt_len(c.transient_diameter)
                ),
            );
            tell(
                1.5 * c.formation_time,
                format!("The walls collapse: the final crater is {} wide", fmt_len(c.final_diameter)),
            );
        }
        _ => {}
    }
    if let Some(r) = reach(blast_damage::WOOD_BUILDINGS_COLLAPSE)
        && let Some(t) = o.blast_arrival(r, target)
    {
        tell(t * 0.25, "The shock wave flattens everything in its path".into());
        tell(t, format!("Houses have collapsed as far as {} away", fmt_len(r)));
    }
    if let Some(r) = reach(blast_damage::WINDOWS_SHATTER)
        && let Some(t) = o.blast_arrival(r, target)
    {
        tell(t, format!("Windows shatter {} away", fmt_len(r)));
    }
    if let Surface::Water { depth_m } = target.surface {
        tell(900.0, format!("A tsunami races outward at {:.0} km/h", (target.gravity * depth_m).sqrt() * 3.6));
    }
    if reentry {
        tell(2400.0, "Ejecta fall back all over the world: the sky glows like a furnace".into());
    }
    if fires {
        tell(4.0 * 3600.0, "Forests are burning on every continent".into());
    }
    story.sort_by(|a, b| a.0.total_cmp(&b.0));
    story
}

/// A length of time in the largest natural unit, from seconds to centuries.
pub(crate) fn fmt_span(s: f64) -> String {
    if s < 2.0 * DAY {
        fmt_time(s)
    } else if s < 60.0 * DAY {
        format!("{:.0} days", s / DAY)
    } else if s < 2.0 * YEAR {
        format!("{:.0} months", s / (YEAR / 12.0))
    } else {
        format!("{:.0} years", s / YEAR)
    }
}

/// Format a length in metres into a human-readable string.
///
/// - `< 1 km` → `"{:.0} m"`
/// - `< 100 km` → `"{:.1} km"`
/// - else → `"{:.0} km"` with thin-space thousands separators (`\u{202F}`).
pub(crate) fn fmt_len(m: f64) -> String {
    let km = m / 1000.0;
    if m < 1000.0 {
        format!("{:.0} m", m)
    } else if km < 100.0 {
        format!("{:.1} km", km)
    } else {
        let int_part = km.round() as i64;
        let s = int_part.abs().to_string();
        // Insert thin-space separators every 3 digits from the right.
        let bytes: Vec<u8> = s.into_bytes();
        let n = bytes.len();
        let mut out = String::new();
        if int_part < 0 {
            out.push('-');
        }
        for (i, &b) in bytes.iter().enumerate() {
            if i > 0 && (n - i).is_multiple_of(3) {
                out.push('\u{202F}');
            }
            out.push(b as char);
        }
        format!("{out} km")
    }
}

/// Format a duration in seconds into a human-readable string.
///
/// Negative values get a leading minus sign (U+2212).
pub(crate) fn fmt_time(s: f64) -> String {
    let neg = s < 0.0;
    let abs = s.abs();
    let prefix = if neg { "\u{2212}" } else { "" };

    if abs < 1.0 {
        format!("{prefix}{:.2} s", abs)
    } else if abs < 60.0 {
        format!("{prefix}{:.1} s", abs)
    } else if abs < 3600.0 {
        let (m, sec) = (abs as u32 / 60, abs as u32 % 60);
        format!("{prefix}{m} min {sec:02} s")
    } else if abs < 86400.0 {
        let h = (abs / 3600.0).floor() as u32;
        let m = ((abs % 3600.0) / 60.0).floor() as u32;
        format!("{prefix}{h} h {m:02} min")
    } else {
        format!("{prefix}{:.1} days", abs / 86400.0)
    }
}

/// Map a digit `0..9` to its Unicode superscript character.
fn super_digit(d: u32) -> &'static str {
    match d {
        0 => "\u{2070}",
        1 => "\u{00B9}",
        2 => "\u{00B2}",
        3 => "\u{00B3}",
        4 => "\u{2074}",
        5 => "\u{2075}",
        6 => "\u{2076}",
        7 => "\u{2077}",
        8 => "\u{2078}",
        _ => "\u{2079}",
    }
}

/// Build a superscript string from an `i32` exponent (e.g. `-7` → `"⁻⁷"`).
fn super_exp(e: i32) -> String {
    if e < 0 {
        let mut s = String::from("\u{207B}"); // ⁻
        for c in (-e).to_string().chars() {
            s.push_str(super_digit(c.to_digit(10).unwrap_or(0)));
        }
        s
    } else {
        e.to_string().chars().map(|c| super_digit(c.to_digit(10).unwrap_or(0))).collect()
    }
}

/// Format an energy value in joules with a superscript exponent.
///
/// Example: `1.5e21` → `"1.50 × 10²¹ J"`.
pub(crate) fn fmt_energy(j: f64) -> String {
    if j == 0.0 {
        return "0.00 × 10\u{2070} J".to_string();
    }
    let exp = j.abs().log10().floor() as i32;
    let mantissa = j / 10f64.powi(exp);
    format!("{:.2} × 10{} J", mantissa, super_exp(exp))
}

/// Format a number in scientific notation with superscript exponent (no unit).
///
/// Example: `2.24e-7` → `"2.24 × 10⁻⁷"`.
pub(crate) fn fmt_sci(x: f64) -> String {
    if x == 0.0 {
        return "0.00 × 10\u{2070}".to_string();
    }
    let exp = x.abs().log10().floor() as i32;
    let mantissa = x / 10f64.powi(exp);
    format!("{:.2} × 10{}", mantissa, super_exp(exp))
}

/// Large plain numbers: "1 250" or "3.10 × 10⁹".
fn fmt_count(x: f64) -> String {
    if x < 10.0 {
        format!("{x:.2}")
    } else if x < 1.0e6 {
        format!("{x:.0}")
    } else {
        fmt_sci(x)
    }
}

/// Volume given in cubic metres.
fn fmt_volume(m3: f64) -> String {
    let km3 = m3 / 1.0e9;
    if km3 < 0.01 {
        format!("{} m³", fmt_count(m3))
    } else if km3 < 1.0e5 {
        format!("{km3:.2} km³")
    } else {
        format!("{} km³", fmt_sci(km3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_lengths() {
        assert_eq!(parse_len("350"), Some(350.0));
        assert_eq!(parse_len("350 m"), Some(350.0));
        assert_eq!(parse_len("12.5 km"), Some(12_500.0));
        assert_eq!(parse_len(&fmt_len(12_742_000.0)), Some(12_742_000.0));
        assert_eq!(parse_len("big"), None);
    }

    #[test]
    fn test_fmt_len_meters() {
        assert_eq!(fmt_len(850.0), "850 m");
    }

    #[test]
    fn test_fmt_len_km_thin_space() {
        assert_eq!(fmt_len(12_742_000.0), "12\u{202F}742 km");
    }

    #[test]
    fn test_fmt_len_one_decimal() {
        assert_eq!(fmt_len(23_750.0), "23.8 km");
    }

    #[test]
    fn test_fmt_time_negative() {
        assert_eq!(fmt_time(-4.5), "\u{2212}4.5 s");
    }

    #[test]
    fn test_fmt_time_hours() {
        assert_eq!(fmt_time(3725.0), "1 h 02 min");
    }

    #[test]
    fn test_fmt_time_minutes() {
        assert_eq!(fmt_time(125.0), "2 min 05 s");
    }

    #[test]
    fn test_fmt_energy() {
        assert_eq!(fmt_energy(1.5e21), "1.50 × 10\u{00B2}\u{00B9} J");
    }

    #[test]
    fn test_fmt_sci_negative_exponent() {
        assert_eq!(fmt_sci(2.24e-7), "2.24 × 10\u{207B}\u{2077}");
    }
}
