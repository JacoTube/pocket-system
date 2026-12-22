//! View settings window and help overlay.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::state::ViewSettings;

/// Draws the View settings window and Help overlay.
pub fn settings_windows_system(
    mut contexts: EguiContexts,
    mut settings: ResMut<ViewSettings>,
    keyboard: Res<ButtonInput<KeyCode>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;

    // Handle keyboard shortcuts (only when not typing in a text field)
    if !ctx.egui_wants_keyboard_input() {
        if keyboard.just_pressed(KeyCode::KeyH) || keyboard.just_pressed(KeyCode::F1) {
            settings.show_help = !settings.show_help;
        }
        if keyboard.just_pressed(KeyCode::KeyL) {
            settings.show_labels = !settings.show_labels;
        }
        if keyboard.just_pressed(KeyCode::KeyO) {
            settings.show_orbits = !settings.show_orbits;
        }
    }

    // View settings window
    egui::Window::new("View")
        .anchor(egui::Align2::LEFT_BOTTOM, [12.0, -12.0])
        .default_open(false)
        .default_width(240.0)
        .resizable(true)
        .collapsible(true)
        .show(ctx, |ui| {
            ui.checkbox(&mut settings.show_orbits, "Show orbits");
            ui.checkbox(&mut settings.show_labels, "Show labels");
            ui.checkbox(&mut settings.show_minor_moons, "Show minor moons");
            ui.checkbox(&mut settings.show_asteroids, "Show asteroids");
            ui.checkbox(&mut settings.show_kuiper_belt, "Show Kuiper belt");
            ui.checkbox(&mut settings.show_stars, "Show stars");
            ui.checkbox(&mut settings.show_milky_way, "Show Milky Way");
            ui.checkbox(&mut settings.show_rings, "Show rings");
            ui.checkbox(&mut settings.show_atmospheres, "Show atmospheres");
            ui.checkbox(&mut settings.venus_clouds, "Venus clouds");
            ui.checkbox(&mut settings.auto_exposure, "Auto exposure");

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);

            // Exposure compensation slider
            ui.horizontal(|ui| {
                ui.label("Exposure EV:");
                ui.add(egui::Slider::new(&mut settings.exposure_ev, -4.0..=4.0).suffix(" EV"));
            });

            // Star brightness slider
            ui.horizontal(|ui| {
                ui.label("Star brightness:");
                ui.add(egui::Slider::new(&mut settings.star_brightness, 0.0..=4.0));
            });

            ui.add_space(8.0);
            ui.checkbox(&mut settings.show_stats, "Show statistics");
        });

    // Help window
    if settings.show_help {
        let mut open = true;
        egui::Window::new("Help")
            .open(&mut open)
            .default_pos([400.0, 200.0])
            .default_width(350.0)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.heading("Controls");
                ui.add_space(8.0);

                egui::Grid::new("help_grid").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    ui.label("Left drag:");
                    ui.label("Orbit camera");
                    ui.end_row();

                    ui.label("Right drag:");
                    ui.label("Rotate view");
                    ui.end_row();

                    ui.label("Wheel:");
                    ui.label("Zoom in/out");
                    ui.end_row();

                    ui.label("Click:");
                    ui.label("Select body (empty space: deselect)");
                    ui.end_row();

                    ui.label("Double-click:");
                    ui.label("Fly to body");
                    ui.end_row();

                    ui.label("Esc:");
                    ui.label("Deselect");
                    ui.end_row();

                    ui.label("F:");
                    ui.label("Focus selected body");
                    ui.end_row();

                    ui.label("Home:");
                    ui.label("Return to overview");
                    ui.end_row();

                    ui.label("Space:");
                    ui.label("Pause/unpause time");
                    ui.end_row();

                    ui.label("[ / ]:");
                    ui.label("Slower / faster time");
                    ui.end_row();

                    ui.label("Backspace:");
                    ui.label("Reverse time direction");
                    ui.end_row();

                    ui.label("N:");
                    ui.label("Jump to current time");
                    ui.end_row();

                    ui.label("L:");
                    ui.label("Toggle labels");
                    ui.end_row();

                    ui.label("O:");
                    ui.label("Toggle orbits");
                    ui.end_row();

                    ui.label("Tab:");
                    ui.label("Hide/show the interface");
                    ui.end_row();

                    ui.label("H or F1:");
                    ui.label("Show/hide this help");
                    ui.end_row();

                    ui.label("1–9:");
                    ui.label("Fly to Mercury … Neptune, Pluto");
                    ui.end_row();

                    ui.label("0:");
                    ui.label("Focus Sun");
                    ui.end_row();

                    ui.label("I:");
                    ui.label("Impact simulator");
                    ui.end_row();
                });

                ui.add_space(12.0);
                if ui.button("Close").clicked() {
                    settings.show_help = false;
                }
            });

        if !open {
            settings.show_help = false;
        }
    }

    Ok(())
}
