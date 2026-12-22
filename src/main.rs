//! Pocket System — an interactive, scientifically accurate 3D model of the Solar System.

mod astro;
mod camera;
mod catalog;
mod data;
mod impact;
mod render;
mod sim;
mod state;
mod ui;

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{PresentMode, WindowResolution};

use crate::catalog::Catalog;
use crate::sim::{BodyStates, SimClock};
use crate::state::{CameraCommand, Selection, ViewSettings};

/// Directory holding the `assets` folder: `BEVY_ASSET_ROOT`, the crate root when run through cargo,
/// the working directory, or the executable's directory and its ancestors (e.g. `target/release`).
pub fn asset_root() -> PathBuf {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let mut candidates: Vec<PathBuf> = Vec::new();
        for var in ["BEVY_ASSET_ROOT", "CARGO_MANIFEST_DIR"] {
            if let Ok(p) = std::env::var(var) {
                candidates.push(PathBuf::from(p));
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd);
        }
        if let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) {
            candidates.extend(exe_dir.ancestors().take(4).map(PathBuf::from));
        }
        candidates.into_iter().find(|c| c.join("assets").join("data").is_dir()).unwrap_or_else(|| PathBuf::from("."))
    })
    .clone()
}

/// Absolute path of a file inside `assets/`.
pub fn asset_path(rel: &str) -> PathBuf {
    asset_root().join("assets").join(rel)
}

/// Command-line options (mostly for automated screenshots).
#[derive(Resource, Debug, Clone, Default)]
struct Cli {
    screenshot: Option<String>,
    frames: u32,
    focus: Option<String>,
    ring_km: Option<f64>,
    feature: Option<(f64, f64)>,
    system: bool,
    overview: bool,
    no_vsync: bool,
    date: Option<(i32, u32, u32, u32, u32)>,
    width: u32,
    height: u32,
    ev: f32,
    no_ui: bool,
    no_orbits: bool,
    /// Camera direction from the focus: longitude, latitude (°, ecliptic) and distance factor.
    view: Option<[f64; 3]>,
    /// Impact on the focused body: lat, lon, diameter (m), density (kg/m³), speed (km/s), angle (°).
    impact: Option<[f64; 6]>,
    /// Impact times (s) to freeze at; with several, one numbered screenshot is saved for each.
    impact_times: Vec<f64>,
}

fn parse_cli() -> Cli {
    let mut cli = Cli { frames: 240, width: 1600, height: 900, ..default() };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    let next = |i: &mut usize| -> String {
        *i += 1;
        args.get(*i).cloned().unwrap_or_default()
    };
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => cli.screenshot = Some(next(&mut i)),
            "--frames" => cli.frames = next(&mut i).parse().unwrap_or(240),
            "--focus" => cli.focus = Some(next(&mut i).to_lowercase()),
            "--ring" => cli.ring_km = next(&mut i).parse().ok(),
            "--feature" => {
                let v = next(&mut i);
                let mut it = v.split(',').filter_map(|s| s.trim().parse::<f64>().ok());
                if let (Some(a), Some(b)) = (it.next(), it.next()) {
                    cli.feature = Some((a, b));
                }
            }
            "--system" => cli.system = true,
            "--overview" => cli.overview = true,
            "--ev" => cli.ev = next(&mut i).parse().unwrap_or(0.0),
            "--view" => {
                let v: Vec<f64> = next(&mut i).split(',').filter_map(|s| s.trim().parse().ok()).collect();
                cli.view = match v[..] {
                    [az, el] => Some([az, el, 1.0]),
                    [az, el, k] => Some([az, el, k]),
                    _ => None,
                };
            }
            "--impact" => {
                let v: Vec<f64> = next(&mut i).split(',').filter_map(|s| s.trim().parse().ok()).collect();
                cli.impact = v.try_into().ok();
            }
            "--impact-time" => {
                cli.impact_times = next(&mut i).split(',').filter_map(|s| s.trim().parse().ok()).collect();
            }
            "--no-ui" => cli.no_ui = true,
            "--no-orbits" => cli.no_orbits = true,
            "--no-vsync" => cli.no_vsync = true,
            "--date" => {
                // YYYY-MM-DD, optionally followed by THH:MM (UTC).
                let v = next(&mut i);
                let (day, time) = v.split_once('T').unwrap_or((v.as_str(), "00:00"));
                let p: Vec<&str> = day.split('-').collect();
                let t: Vec<&str> = time.split(':').collect();
                if p.len() == 3
                    && t.len() >= 2
                    && let (Ok(y), Ok(m), Ok(d), Ok(h), Ok(min)) =
                        (p[0].parse(), p[1].parse(), p[2].parse(), t[0].parse(), t[1].parse())
                {
                    cli.date = Some((y, m, d, h, min));
                }
            }
            "--size" => {
                let v = next(&mut i);
                if let Some((w, h)) = v.split_once('x') {
                    cli.width = w.parse().unwrap_or(1600);
                    cli.height = h.parse().unwrap_or(900);
                }
            }
            "-h" | "--help" => {
                println!(
                    "Pocket System, an interactive 3D model of the Solar System\n\n\
                     Usage: pocket-system [OPTIONS]    (from the sources: cargo run --release -- [OPTIONS])\n\n\
                     Where and when:\n  \
                     --focus BODY              start at a body (mars, titan, halley...)\n  \
                     --system                  with --focus: frame the body and its moons\n  \
                     --feature LAT,LON         with --focus: above a point (degrees, east positive)\n  \
                     --ring KM                 with --focus: the rings at this radius\n  \
                     --overview                the whole inner Solar System\n  \
                     --date YYYY-MM-DD[THH:MM] date and time (UTC)\n  \
                     --view LON,LAT[,FACTOR]   direction the camera looks from (ecliptic degrees), distance factor\n\n\
                     Impacts:\n  \
                     --impact LAT,LON,DIAMETER,DENSITY,SPEED,ANGLE\n                            \
                     on the --focus body: degrees, m, kg/m3, km/s, degrees\n  \
                     --impact-time S[,S...]    freeze at these times after the impact (s), one screenshot each\n\n\
                     Display:\n  \
                     --size WxH                window size (default 1600x900)\n  \
                     --ev EV                   exposure correction\n  \
                     --no-ui, --no-orbits      hide the interface, the orbits\n  \
                     --no-vsync                do not limit the frame rate\n  \
                     --screenshot FILE.png     save an image and exit\n  \
                     --frames N                frames to wait before the screenshot (default 240)"
                );
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("pocket-system {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => {
                eprintln!("unknown argument {other} (see pocket-system --help)");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    cli
}

fn main() {
    let cli = parse_cli();

    let json = std::fs::read_to_string(asset_path("data/satellites.json")).unwrap_or_else(|e| {
        eprintln!("cannot find the assets folder ({e}): run from the repository, or keep assets/ beside the program");
        std::process::exit(1);
    });
    let catalog = Catalog::build(&json).expect("invalid satellite catalogue");
    if let Some(name) = cli.focus.as_deref()
        && catalog.get(name).is_none()
    {
        eprintln!("unknown body \"{name}\": use its English name, such as mars, titan, ceres or halley");
        std::process::exit(2);
    }

    let mut clock = SimClock::default();
    if let Some((y, m, d, hour, minute)) = cli.date {
        let jd = astro::time::jd_from_calendar(&astro::time::CalendarDate {
            year: y,
            month: m,
            day: d,
            hour,
            minute,
            second: 0.0,
        });
        clock.jd = astro::time::tdb_from_utc(jd);
    }
    if cli.screenshot.is_some() {
        clock.paused = true;
    }
    let mut states = BodyStates::default();
    sim::compute_states(&catalog, clock.jd, &mut states);

    let settings = ViewSettings { exposure_ev: cli.ev, show_orbits: !cli.no_orbits, ..default() };

    App::new()
        .insert_resource(ClearColor(Color::BLACK))
        .insert_resource(catalog)
        .insert_resource(clock)
        .insert_resource(states)
        .insert_resource(settings)
        .insert_resource(Selection::default())
        .insert_resource(cli.clone())
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Pocket System — the Solar System".into(),
                        resolution: WindowResolution::new(cli.width, cli.height),
                        present_mode: if cli.no_vsync { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync },
                        ..default()
                    }),
                    ..default()
                })
                .set(AssetPlugin {
                    file_path: asset_root().join("assets").to_string_lossy().into_owned(),
                    ..default()
                }),
        )
        .add_message::<CameraCommand>()
        .add_plugins((sim::SimPlugin, camera::CameraPlugin, render::PocketSystemRenderPlugin))
        .add_plugins(ui::UiPlugin)
        .add_plugins(impact::ImpactPlugin)
        .add_systems(Update, scripted_view)
        .run();
}

/// Applies the command-line view once, then takes a screenshot and exits if requested.
fn scripted_view(
    mut frame: Local<u32>,
    cli: Res<Cli>,
    catalog: Res<Catalog>,
    mut out: MessageWriter<CameraCommand>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
    mut settings: ResMut<ViewSettings>,
    mut impact: ResMut<impact::ImpactSettings>,
    mut scene: ResMut<impact::ImpactScene>,
    mut launch: MessageWriter<impact::LaunchImpact>,
    mut rig: ResMut<camera::CameraRig>,
) {
    *frame += 1;
    // Once the flight has ended, turn to the requested direction.
    if *frame == cli.frames.saturating_sub(60)
        && let Some([az, el, k]) = cli.view
    {
        rig.set_direction(az, el, k);
    }
    if *frame == 3 {
        if cli.overview {
            out.write(CameraCommand::Overview);
        } else if let Some(id) = cli.focus.as_deref().and_then(|k| catalog.get(k)) {
            let cmd = if let Some(r) = cli.ring_km {
                CameraCommand::FlyToRing { body: id, radius_km: r }
            } else if let Some((lat, lon)) = cli.feature {
                CameraCommand::FlyToFeature { body: id, lat_deg: lat, lon_deg: lon }
            } else if cli.system {
                CameraCommand::FrameSystem(id)
            } else {
                CameraCommand::FlyTo(id)
            };
            out.write(cmd);
        }
        if let (Some(v), Some(id)) = (cli.impact, cli.focus.as_deref().and_then(|k| catalog.get(k))) {
            let [lat, lon, diameter, density, speed, angle] = v;
            impact.target = Some(id);
            impact.open = true;
            (impact.lat_deg, impact.lon_deg) = (lat, lon);
            (impact.diameter_m, impact.density) = (diameter, density);
            (impact.velocity_km_s, impact.angle_deg) = (speed, angle);
            scene.freeze_at = cli.impact_times.first().copied();
            launch.write(impact::LaunchImpact);
        }
        if cli.no_ui {
            settings.show_labels = false;
            settings.show_ui = false;
        }
    }
    let Some(path) = &cli.screenshot else { return };
    // One shot, or one per requested impact time (40 frames apart).
    const GAP: u32 = 40;
    let shots = cli.impact_times.len().max(1) as u32;
    if *frame < cli.frames {
        return;
    }
    let (shot, phase) = ((*frame - cli.frames) / GAP, (*frame - cli.frames) % GAP);
    if shot < shots && phase == 0 {
        let file = if shots == 1 {
            path.clone()
        } else {
            let (stem, ext) = path.rsplit_once('.').unwrap_or((path, "png"));
            format!("{stem}-{shot}.{ext}")
        };
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(file));
    }
    if phase == 10
        && let Some(&t) = cli.impact_times.get(shot as usize + 1)
    {
        scene.freeze_at = Some(t);
    }
    if shot + 1 == shots && phase == 25 {
        exit.write(AppExit::Success);
    }
}
