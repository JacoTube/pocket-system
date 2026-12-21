//! Time control bar anchored at the top centre of the screen.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::astro::time::{CalendarDate, jd_from_calendar, tdb_from_utc};
use crate::catalog::Catalog;
use crate::sim::{self, SimClock};

use super::format;

/// Speed presets in simulated seconds per real second.
const SPEED_PRESETS: &[f64] = &[1.0, 60.0, 3_600.0, 86_400.0, 604_800.0, 2_592_000.0, 31_557_600.0];

/// Draws the time bar with date display and playback controls.
pub fn time_bar_system(
    mut contexts: EguiContexts,
    clock: Option<ResMut<SimClock>>,
    catalog: Option<Res<Catalog>>,
) -> Result {
    let Some(mut clock) = clock else { return Ok(()) };
    let _ = &catalog; // suppress unused warning

    let ctx = contexts.ctx_mut()?;

    egui::Area::new(egui::Id::new("time_bar")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -10.0]).show(ctx, |ui| {
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(egui::Color32::from_rgba_unmultiplied(12, 16, 28, 225))
            .corner_radius(10.0)
            .inner_margin(8.0);
        frame.show(ui, |ui| {
            // Date/time display
            let date_str = format::date_time(clock.jd);
            ui.label(egui::RichText::new(date_str).size(18.0).strong());

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            // Playback controls row
            ui.horizontal(|ui| {
                // Reverse button
                if ui.button("⏮").on_hover_text("Reverse time").clicked() {
                    clock.rate = -clock.rate.abs();
                }

                // Pause/Play toggle
                let pause_label = if clock.paused { "▶" } else { "⏸" };
                if ui.button(pause_label).on_hover_text(if clock.paused { "Play" } else { "Pause" }).clicked() {
                    clock.paused = !clock.paused;
                }

                // Forward button
                if ui.button("⏭").on_hover_text("Forward time").clicked() {
                    clock.rate = clock.rate.abs();
                }

                ui.separator();

                // Speed display and controls
                let rate_str = format::rate(clock.rate);
                ui.label(&rate_str);

                // Find current preset index
                let sign = if clock.rate < 0.0 { -1.0 } else { 1.0 };
                let abs_rate = clock.rate.abs();
                let current_idx =
                    SPEED_PRESETS.iter().position(|&p| (abs_rate - p).abs() < 0.01 * p.max(1.0)).unwrap_or(0);

                // Previous/Next preset buttons
                if ui.button("−").on_hover_text("Slower").clicked() {
                    let new_idx = current_idx.saturating_sub(1);
                    clock.rate = sign * SPEED_PRESETS[new_idx];
                }
                if ui.button("+").on_hover_text("Faster").clicked() {
                    let new_idx = (current_idx + 1).min(SPEED_PRESETS.len() - 1);
                    clock.rate = sign * SPEED_PRESETS[new_idx];
                }

                // Speed combo box
                let mut selected_idx = current_idx;
                egui::ComboBox::from_id_salt("speed_preset").selected_text(format!("{:.0} s/s", abs_rate)).show_ui(
                    ui,
                    |ui| {
                        for (i, &preset) in SPEED_PRESETS.iter().enumerate() {
                            let label = format::rate(preset);
                            if ui.selectable_label(i == selected_idx, &label).clicked() {
                                selected_idx = i;
                            }
                        }
                    },
                );
                if selected_idx != current_idx {
                    clock.rate = sign * SPEED_PRESETS[selected_idx];
                }

                ui.separator();

                // Now button
                if ui.button("Now").on_hover_text("Jump to current time").clicked() {
                    clock.jd = SimClock::now_jd();
                    clock.rate = 1.0;
                    clock.paused = false;
                }
            });

            // Compact date editor
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);

            let cal = crate::astro::time::calendar_from_jd(crate::astro::time::utc_from_tdb(clock.jd));
            let mut year = cal.year;
            let mut month = cal.month;
            let mut day = cal.day;
            let mut hour = cal.hour;
            let mut minute = cal.minute;

            ui.horizontal(|ui| {
                ui.label("Date:");
                ui.add(egui::DragValue::new(&mut year).range(-9999..=9999).speed(1.0));
                ui.label("-");
                ui.add(egui::DragValue::new(&mut month).range(1..=12).speed(1.0));
                ui.label("-");
                ui.add(egui::DragValue::new(&mut day).range(1..=31).speed(1.0));
                ui.add_space(8.0);
                ui.label("Time:");
                ui.add(egui::DragValue::new(&mut hour).range(0..=23).speed(1.0));
                ui.label(":");
                ui.add(egui::DragValue::new(&mut minute).range(0..=59).speed(1.0));

                if ui.button("Go").clicked() {
                    let cd = CalendarDate { year, month, day, hour, minute, second: 0.0 };
                    let new_jd = tdb_from_utc(jd_from_calendar(&cd));
                    clock.jd = new_jd.clamp(sim::JD_MIN, sim::JD_MAX);
                }
            });
        });
    });

    Ok(())
}
