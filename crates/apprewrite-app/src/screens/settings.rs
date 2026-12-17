//! Settings: persisted appearance, sign-in rendering, session refresh and
//! diagnostic visibility.

use egui::Ui;

use crate::widgets::{self, HeaderAction};
use apprewrite_api::Screen;
use apprewrite_api::model::{ThemeChoice, WebViewRendering};
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

pub fn ui(ui: &mut Ui, state: &mut AppState) -> Option<Screen> {
    if widgets::header(ui, "Settings", "", true, false) == HeaderAction::Back {
        state.back();
        return None;
    }
    super::banner(ui, state);
    widgets::error_banner(ui, state.last_error());

    let current_theme = state.color_theme().to_owned();
    let mut open_colors = false;
    let mut barcode_home = state.show_barcode_home();
    let mut barcode_more = state.show_barcode_more();
    let mut haptics = state.haptics();
    let mut haptic_strength = state.haptic_strength();
    group(ui, "Appearance", |ui| {
        let labels: Vec<&str> = ThemeChoice::ALL
            .iter()
            .map(|choice| choice.label())
            .collect();
        if let Some(index) = widgets::segmented(ui, &labels, state.theme_choice().index()) {
            state.set_theme(ThemeChoice::from_index(index));
        }
        row_divider(ui);
        open_colors = colour_row(ui, &current_theme);
        row_divider(ui);
        widgets::toggle(ui, "Barcode on Home", &mut barcode_home);
        widgets::toggle(ui, "Barcode on More", &mut barcode_more);
        if apprewrite_platform::HAS_NATIVE_NAV {
            widgets::toggle(ui, "Haptics", &mut haptics);
            ui.add(
                egui::Slider::new(&mut haptic_strength, 10..=100)
                    .suffix("%")
                    .text("Haptic strength"),
            );
            widgets::caption(ui, "Taps from the tab bar, controls and sliders.");
        }
    });
    if haptics != state.haptics() {
        state.set_haptics(haptics);
    }
    if haptic_strength != state.haptic_strength() {
        state.set_haptic_strength(haptic_strength);
    }
    if barcode_home != state.show_barcode_home() {
        state.set_show_barcode_home(barcode_home);
    }
    if barcode_more != state.show_barcode_more() {
        state.set_show_barcode_more(barcode_more);
    }


    let mut rendering_choice = None;
    let mut direct_saml = state.direct_saml_refresh();
    let mut show_diagnostics = state.show_diagnostics();
    let mut enhanced_qr = state.qr_enhanced_detection();
    let mut speedup_cam = state.experimental_speedup_cam();
    let mut decode_speedup = state.experimental_camera_decode_speedup();
    group(ui, "Advanced", |ui| {
        field_label(ui, "Sign-in rendering");
        let labels: Vec<&str> = WebViewRendering::ALL
            .iter()
            .map(|mode| mode.label())
            .collect();
        rendering_choice = widgets::segmented(ui, &labels, state.webview_rendering().index());
        ui.add_space(4.0);
        widgets::caption(
            ui,
            "Try Software if the sign-in page stays black or freezes.",
        );
        row_divider(ui);
        widgets::toggle(ui, "Direct SAML refresh", &mut direct_saml);
        widgets::toggle(ui, "Enhanced QR detection", &mut enhanced_qr);
        widgets::caption(
            ui,
            "Finds small or distant class codes with an on-device neural detector. \
             Each frame costs more, so leave it off unless scanning struggles.",
        );
        widgets::toggle(ui, "Experimental speedup-cam", &mut speedup_cam);
        widgets::caption(
            ui,
            "Off by default. On: scans every frame, uses direct QRCodeReader with zero-copy buffer, sets a center AF/AE region, triggers AF on tap, and keeps analysis resolution at 1080p or higher.",
        );
        widgets::toggle(
            ui,
            "Experimental camera-decode speedup",
            &mut decode_speedup,
        );
        widgets::caption(
            ui,
            "Off by default. On: tries a faster full-frame GlobalHistogramBinarizer pass before HybridBinarizer fallback.",
        );
        widgets::toggle(ui, "Diagnostic messages", &mut show_diagnostics);
        if show_diagnostics {
            widgets::caption(ui, &format!("Saved in {}", state.storage_info().directory));
        }
    });
    if let Some(index) = rendering_choice {
        state.set_webview_rendering(WebViewRendering::from_index(index));
    }
    if direct_saml != state.direct_saml_refresh() {
        state.set_direct_saml_refresh(direct_saml);
    }
    if enhanced_qr != state.qr_enhanced_detection() {
        state.set_qr_enhanced_detection(enhanced_qr);
    }
    if speedup_cam != state.experimental_speedup_cam() {
        state.set_experimental_speedup_cam(speedup_cam);
    }
    if decode_speedup != state.experimental_camera_decode_speedup() {
        state.set_experimental_camera_decode_speedup(decode_speedup);
    }
    if show_diagnostics != state.show_diagnostics() {
        state.set_show_diagnostics(show_diagnostics);
    }

    let mut check_updates = false;
    group(ui, "About", |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("NP Stop!")
                        .font(theme::font_semi(14.0))
                        .color(theme::text_strong()),
                );
                let version = ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("Version {}", crate::native_settings::display_version()))
                            .font(theme::font_body(12.0))
                            .color(theme::muted()),
                    )
                    .selectable(false)
                    .sense(egui::Sense::click()),
                );
                let _ = &version;
            });
            if crate::updater::IN_APP_UPDATES {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    check_updates = theme::small_button(ui, "Check for updates");
                });
            }
        });
    });
    if check_updates {
        state.request_update_check();
        ui.ctx().request_repaint();
    }
    super::status(ui, state);
    open_colors.then_some(Screen::Colors)
}

/// The "Themes" page: every colour theme as a tile. Opened from Settings → Appearance.
pub fn colors(ui: &mut Ui, state: &mut AppState) -> Option<Screen> {
    if widgets::header(ui, "Themes", "", true, false) == HeaderAction::Back {
        state.back();
        return None;
    }
    super::banner(ui, state);
    widgets::error_banner(ui, state.last_error());
    let current_theme = state.color_theme().to_owned();
    let mut chosen_theme = None;
    ui.add_space(8.0);
    crate::kit::group(ui, |ui| {
        ui.add_space(14.0);
        chosen_theme = theme_grid(ui, &current_theme);
        ui.add_space(6.0);
    });
    if let Some((id, name)) = chosen_theme {
        state.set_color_theme(id, name);
        apprewrite_platform::haptic(apprewrite_platform::Haptic::Selection);
        // The palette applies at the start of the next frame, so force that frame even when otherwise idle.
        ui.ctx().request_repaint();
    }
    None
}

/// Row that opens the Themes page: the name of the current theme and a chevron.
fn colour_row(ui: &mut Ui, current: &str) -> bool {
    let name = crate::color_themes::THEMES
        .iter()
        .find(|candidate| candidate.id == current)
        .map_or("Classic", |candidate| candidate.name);
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, theme::TOUCH), egui::Sense::click());
    let painter = ui.painter();
    let label = painter.layout_no_wrap(
        "Themes".to_owned(),
        theme::font_semi(13.5),
        theme::text_strong(),
    );
    painter.galley(
        egui::pos2(rect.left(), rect.center().y - label.size().y / 2.0),
        label,
        theme::text_strong(),
    );
    let chevron_center = egui::pos2(rect.right() - 8.0, rect.center().y);
    widgets::paint_chevron(ui.ctx(), ui.painter(), chevron_center, theme::muted());
    let value = ui
        .painter()
        .layout_no_wrap(name.to_owned(), theme::font_body(13.5), theme::muted());
    let value_left = chevron_center.x - 16.0 - value.size().x;
    let value_y = rect.center().y - value.size().y / 2.0;
    ui.painter()
        .galley(egui::pos2(value_left, value_y), value, theme::muted());
    ui.painter()
        .circle_filled(egui::pos2(value_left - 14.0, rect.center().y), 7.0, theme::primary());
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Section label followed by one card holding that section's rows.
fn group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    theme::section(ui, title);
    widgets::card(ui, add);
}

/// Small label above a control inside a group card.
fn field_label(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .font(theme::font_semi(13.5))
            .color(theme::text_strong()),
    );
    ui.add_space(8.0);
}

/// Hairline between unrelated rows of the same group card.
fn row_divider(ui: &mut Ui) {
    ui.add_space(10.0);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::divider());
    ui.add_space(2.0);
}


/// Color themes as a three-column grid of tiles. Returns the tapped theme.
fn theme_grid(ui: &mut Ui, current: &str) -> Option<(&'static str, &'static str)> {
    const COLUMNS: usize = 3;
    const GAP: f32 = 8.0;
    let width = ui.available_width().max(1.0);
    let tile_width = ((width - GAP * (COLUMNS as f32 - 1.0)) / COLUMNS as f32).max(60.0);
    let mut chosen = None;
    for chunk in crate::color_themes::THEMES.chunks(COLUMNS) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for candidate in chunk {
                if theme_tile(ui, candidate, candidate.id == current, tile_width) {
                    chosen = Some((candidate.id, candidate.name));
                }
            }
        });
        ui.add_space(GAP - ui.spacing().item_spacing.y);
    }
    chosen
}

/// One selectable theme: a split light/dark swatch above the name, outlined
/// in the accent when selected. Painted directly so the whole tile is one tap
/// target.
fn theme_tile(
    ui: &mut Ui,
    candidate: &crate::color_themes::ThemePalette,
    selected: bool,
    width: f32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 84.0), egui::Sense::click());
    let painter = ui.painter();
    let radius = egui::CornerRadius::same(theme::RADIUS_CONTROL);
    painter.rect_filled(
        rect,
        radius,
        if selected {
            theme::primary_tint()
        } else if response.hovered() {
            theme::surface_alt()
        } else {
            theme::surface()
        },
    );
    painter.rect_stroke(
        rect,
        radius,
        if selected {
            egui::Stroke::new(2.0, theme::primary())
        } else {
            egui::Stroke::new(1.0, theme::divider())
        },
        egui::StrokeKind::Inside,
    );

    let (light, dark) = match (candidate.light, candidate.dark) {
        (Some(light), Some(dark)) => (light.primary, dark.primary),
        _ => (theme::Palette::LIGHT.primary, theme::Palette::DARK.primary),
    };
    let swatch = egui::Rect::from_min_max(
        rect.min + egui::vec2(10.0, 10.0),
        egui::pos2(rect.right() - 10.0, rect.top() + 36.0),
    );
    let half = swatch.width() / 2.0;
    let left = egui::Rect::from_min_size(swatch.min, egui::vec2(half, swatch.height()));
    let right = egui::Rect::from_min_size(
        egui::pos2(swatch.center().x, swatch.top()),
        egui::vec2(half, swatch.height()),
    );
    painter.rect_filled(
        left,
        egui::CornerRadius {
            nw: 8,
            sw: 8,
            ne: 0,
            se: 0,
        },
        light,
    );
    painter.rect_filled(
        right,
        egui::CornerRadius {
            nw: 0,
            sw: 0,
            ne: 8,
            se: 8,
        },
        dark,
    );

    let name_color = if selected {
        theme::primary_text()
    } else {
        theme::text_strong()
    };
    let name_width = rect.width() - 12.0;
    let mut job = egui::text::LayoutJob::simple(
        candidate.name.to_owned(),
        theme::font_semi(12.0),
        name_color,
        name_width,
    );
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    let name = painter.layout_job(job);
    let name_pos = egui::pos2(
        rect.center().x,
        (swatch.bottom() + rect.bottom()) / 2.0 - name.size().y / 2.0,
    );
    painter.galley(name_pos, name, theme::text_strong());

    if selected {
        let center = egui::pos2(swatch.right() - 2.0, swatch.top() + 2.0);
        painter.circle_filled(center, 9.0, theme::primary());
        painter.add(egui::Shape::line(
            vec![
                center + egui::vec2(-4.0, 0.0),
                center + egui::vec2(-1.0, 3.0),
                center + egui::vec2(4.0, -2.8),
            ],
            egui::Stroke::new(1.8, theme::on_primary()),
        ));
    }

    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
