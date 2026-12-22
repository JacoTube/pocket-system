//! User interface plugin: egui-based HUD, explorer, info panel, settings and on-screen labels.

pub mod explorer;
pub mod format;
pub mod info;
pub mod labels;
pub mod settings;
pub mod time_bar;

use bevy::prelude::*;
use bevy_egui::{EguiPlugin, EguiPostUpdateSet, EguiPrimaryContextPass};

/// System sets for ordering UI systems within `EguiPrimaryContextPass`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum UiSet {
    /// On-screen labels and markers (drawn first so windows overlay them).
    Labels,
    /// Floating windows and anchored areas.
    Windows,
}

/// Plugin that registers all UI systems.
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<EguiPlugin>() {
            app.add_plugins(EguiPlugin::default());
        }
        // The UI pass runs in PostUpdate. Labels project bodies with the camera's
        // GlobalTransform and projection, so the pass must come after both are updated for
        // this frame; left unordered, labels used last frame's camera on some frames and
        // this frame's on others, and shook while the camera moved.
        app.configure_sets(
            PostUpdate,
            EguiPostUpdateSet::EndPass
                .after(bevy::transform::TransformSystems::Propagate)
                .after(bevy::camera::CameraUpdateSystems),
        );
        app.configure_sets(
            EguiPrimaryContextPass,
            (
                UiSet::Labels.before(UiSet::Windows),
                UiSet::Windows.run_if(|s: Res<crate::state::ViewSettings>| s.show_ui),
            ),
        )
        .add_systems(
            EguiPrimaryContextPass,
            (
                apply_theme.before(UiSet::Labels),
                labels::label_and_pick_system.in_set(UiSet::Labels).run_if(not(crate::impact::is_immersive)),
                time_bar::time_bar_system.in_set(UiSet::Windows).run_if(not(crate::impact::is_immersive)),
                (explorer::explorer_system, info::info_window_system, settings::settings_windows_system)
                    .in_set(UiSet::Windows)
                    .run_if(not(crate::impact::is_immersive)),
            ),
        );
    }
}

/// Dark, translucent "mission control" theme, applied once.
fn apply_theme(mut contexts: bevy_egui::EguiContexts, mut done: Local<bool>) -> Result {
    if *done {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let accent = bevy_egui::egui::Color32::from_rgb(0x5A, 0xB4, 0xFF);
    let mut visuals = bevy_egui::egui::Visuals::dark();
    visuals.window_fill = bevy_egui::egui::Color32::from_rgba_unmultiplied(12, 16, 28, 228);
    visuals.panel_fill = visuals.window_fill;
    visuals.window_corner_radius = bevy_egui::egui::CornerRadius::same(10);
    visuals.window_stroke =
        bevy_egui::egui::Stroke::new(1.0, bevy_egui::egui::Color32::from_rgba_unmultiplied(90, 180, 255, 40));
    visuals.selection.bg_fill = accent.linear_multiply(0.45);
    visuals.selection.stroke = bevy_egui::egui::Stroke::new(1.0, accent);
    visuals.hyperlink_color = accent;
    visuals.widgets.hovered.bg_stroke = bevy_egui::egui::Stroke::new(1.0, accent.linear_multiply(0.6));
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        use bevy_egui::egui::{FontId, TextStyle};
        style.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
        style.text_styles.insert(TextStyle::Heading, FontId::proportional(20.0));
        style.spacing.item_spacing = bevy_egui::egui::vec2(8.0, 5.0);
    });
    *done = true;
    Ok(())
}
