//! More / profile: links, diagnostics and sign out.

use egui::{
    Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::widgets::{self, Icon};
use apprewrite_api::Screen;
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

pub fn ui(
    ui: &mut Ui,
    state: &mut AppState,
    barcode: &mut widgets::BarcodeCache,
) -> Option<Screen> {
    state.ensure_card();
    more_header(ui);
    super::banner(ui, state);
    widgets::error_banner(ui, state.last_error());

    profile_card(ui, state);
    if barcode.has_image() && state.show_barcode_more() {
        ui.add_space(10.0);
        widgets::barcode_card(ui, barcode, false, "Student barcode");
    }

    section_label(ui, "SCHOOL");
    let mut next = None;
    let features = [
        FeatureRow {
            symbol: "graduationcap.fill",
            fallback: Icon::Document,
            tint: Color32::from_rgb(0, 122, 255),
            title: "Exam results",
            badge: 0,
            target: Screen::Exams,
        },
        FeatureRow {
            symbol: "creditcard.fill",
            fallback: Icon::Wallet,
            tint: Color32::from_rgb(52, 199, 89),
            title: "Outstanding balance",
            badge: 0,
            target: Screen::Balance,
        },
        FeatureRow {
            symbol: "map.fill",
            fallback: Icon::Info,
            tint: Color32::from_rgb(255, 59, 48),
            title: "Campus map",
            badge: 0,
            target: Screen::Map,
        },
        FeatureRow {
            symbol: "gearshape.fill",
            fallback: Icon::Gear,
            tint: Color32::from_rgb(142, 142, 147),
            title: "Settings",
            badge: 0,
            target: Screen::Settings,
        },
        FeatureRow {
            symbol: "stethoscope",
            fallback: Icon::Info,
            tint: Color32::from_rgb(88, 86, 214),
            title: "Diagnostics & RE facts",
            badge: 0,
            target: Screen::Diagnostics,
        },
    ];
    if let Some(index) = grouped_list(ui, &features) {
        next = Some(features[index].target.clone());
    }

    section_label(ui, "EXPERIMENTAL");
    let experimental = [FeatureRow {
        symbol: "cross.case.fill",
        fallback: Icon::Document,
        tint: Color32::from_rgb(255, 149, 0),
        title: "Medical certificates",
        badge: 0,
        target: Screen::McList,
    }];
    if let Some(index) = grouped_list(ui, &experimental) {
        next = Some(experimental[index].target.clone());
    }

    ui.add_space(14.0);
    section_label(ui, "SESSION");
    widgets::card(ui, |ui| {
        if theme::cta(ui, "Sign out", false) {
            state.logout();
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Signing out clears local state and, for a live session, also requests \
                 server session teardown. Local sign-out always succeeds, even if the \
                 network request fails.",
            )
            .size(11.5)
            .color(theme::muted()),
        );
    });
    super::status(ui, state);
    next
}

/// The saved profile picture as a texture, decoded once per saved file.
fn profile_texture(
    ctx: &egui::Context,
    bytes: &std::sync::Arc<Vec<u8>>,
) -> Option<egui::TextureHandle> {
    let key = egui::Id::unique("profile_picture_texture");
    let identity = std::sync::Arc::as_ptr(bytes) as usize;
    if let Some((seen, texture)) =
        ctx.data(|data| data.get_temp::<(usize, Option<egui::TextureHandle>)>(key))
        && seen == identity
    {
        return texture;
    }
    let texture = crate::widgets::decode_color_image(bytes).map(|image| {
        ctx.load_texture(
            format!("profile_picture_{identity:x}"),
            image,
            egui::TextureOptions::LINEAR,
        )
    });
    ctx.data_mut(|data| data.insert_temp(key, (identity, texture.clone())));
    texture
}

fn more_header(ui: &mut Ui) {
    ui.add(
        egui::Label::new(
            RichText::new("More")
                .font(theme::font_bold(30.0))
                .color(theme::text_strong()),
        )
        .wrap(),
    );
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(
            RichText::new("Profile and features")
                .font(theme::font_body(13.0))
                .color(theme::muted()),
        )
        .wrap(),
    );
    ui.add_space(16.0);
}

fn section_label(ui: &mut Ui, label: &str) {
    ui.add_space(10.0);
    ui.add(
        egui::Label::new(
            RichText::new(label)
                .font(theme::font_bold(12.0))
                .color(theme::muted()),
        )
        .wrap(),
    );
    ui.add_space(8.0);
}

fn profile_card(ui: &mut Ui, state: &mut AppState) {
    let mut picker_error = None;
    widgets::card(ui, |ui| {
        let name = state.display_name();
        ui.horizontal_top(|ui| {
            let (avatar, avatar_response) =
                ui.allocate_exact_size(Vec2::splat(64.0), Sense::click());
            if avatar_response.clicked() {
                if let Err(err) = apprewrite_platform::pick_profile_picture() {
                    picker_error = Some(err);
                }
            }
            let picture = state
                .profile_picture()
                .and_then(|bytes| profile_texture(ui.ctx(), bytes));
            ui.painter()
                .circle_filled(avatar.center(), 32.0, theme::primary());
            if let Some(texture) = &picture {
                egui::Image::new((texture.id(), Vec2::splat(64.0)))
                    .corner_radius(CornerRadius::same(32))
                    .paint_at(ui, avatar);
                ui.painter().circle_stroke(
                    avatar.center(),
                    31.5,
                    Stroke::new(1.0, theme::glass_rim()),
                );
            } else if let Some(initials) = name.and_then(initials) {
                let galley = ui.painter().layout_no_wrap(
                    initials,
                    theme::font_bold(22.0),
                    theme::on_primary(),
                );
                ui.painter().galley(
                    avatar.center() - galley.size() / 2.0,
                    galley,
                    theme::on_primary(),
                );
            } else {
                widgets::paint_icon(
                    ui.painter(),
                    avatar.shrink(18.0),
                    Icon::Person,
                    theme::on_primary(),
                    2.0,
                );
            }

            let text_width = (ui.available_width() - 14.0).max(1.0);
            ui.allocate_ui_with_layout(
                Vec2::new(text_width, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_max_width(text_width);
                    match name {
                        Some(name) => {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(name)
                                        .font(theme::font_bold(18.0))
                                        .color(theme::text_strong()),
                                )
                                .wrap(),
                            );
                        }
                        None => {
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Profile not loaded")
                                        .font(theme::font_bold(18.0))
                                        .color(theme::text_strong()),
                                )
                                .wrap(),
                            );
                            widgets::caption(
                                ui,
                                if state.is_live() {
                                    "Student profile is not loaded."
                                } else {
                                    "Sign in to load your student profile."
                                },
                            );
                        }
                    }
                    let student = &state.view().student;
                    if !student.number.trim().is_empty() {
                        profile_detail(ui, &format!("Student no. {}", student.number.trim()));
                    }
                    if !student.course.trim().is_empty() {
                        profile_detail(ui, student.course.trim());
                    }
                    if !student.school.trim().is_empty() {
                        profile_detail(ui, student.school.trim());
                    }
                },
            );
        });
    });
    if let Some(err) = picker_error {
        state.note_settings_action(err);
    }
}

fn profile_detail(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(theme::font_body(12.5))
                .color(theme::muted()),
        )
        .wrap(),
    );
}

/// One row of an iOS-style grouped list.
struct FeatureRow {
    /// SF Symbol drawn white on the coloured tile.
    symbol: &'static str,
    /// Vector icon used where SF Symbols are not available.
    fallback: Icon,
    tint: Color32,
    title: &'static str,
    badge: usize,
    target: Screen,
}

const ROW_HEIGHT: f32 = 52.0;
const TILE: f32 = 30.0;

/// Rows in one rounded container with hairline separators, like an inset grouped list in
/// iOS Settings: a coloured tile with a white SF Symbol, the title, an optional red count and
/// a disclosure chevron. Returns the index of the tapped row.
fn grouped_list(ui: &mut Ui, rows: &[FeatureRow]) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    let width = ui.available_width();
    let (group, _) = ui.allocate_exact_size(
        Vec2::new(width, ROW_HEIGHT * rows.len() as f32),
        Sense::hover(),
    );
    // The same fill and outline as the profile and barcode cards above.
    let (fill, outline, radius) = widgets::card_look();
    ui.painter()
        .rect_filled(group, CornerRadius::same(radius), fill);

    let text_x = 16.0 + TILE + 14.0;
    let mut picked = None;
    for (index, row) in rows.iter().enumerate() {
        let rect = Rect::from_min_size(
            group.min + Vec2::new(0.0, ROW_HEIGHT * index as f32),
            Vec2::new(width, ROW_HEIGHT),
        );
        let response = ui.interact(
            rect,
            ui.scope_id().with(("feature_row", row.title)),
            Sense::click(),
        );
        if response.is_pointer_button_down_on() {
            let top = if index == 0 { radius } else { 0 };
            let bottom = if index + 1 == rows.len() { radius } else { 0 };
            ui.painter().rect_filled(
                rect,
                CornerRadius {
                    nw: top,
                    ne: top,
                    sw: bottom,
                    se: bottom,
                },
                theme::surface_alt(),
            );
        }

        let tile = Rect::from_center_size(
            egui::pos2(rect.left() + 16.0 + TILE / 2.0, rect.center().y),
            Vec2::splat(TILE),
        );
        ui.painter()
            .rect_filled(tile, CornerRadius::same(8), row.tint);
        match widgets::sf_symbol(ui.ctx(), row.symbol, 16.0, widgets::SYMBOL_MEDIUM) {
            Some(texture) => widgets::paint_symbol(ui.painter(), &texture, tile.center(), Color32::WHITE),
            None => widgets::paint_icon(
                ui.painter(),
                tile.shrink(6.0),
                row.fallback,
                Color32::WHITE,
                1.8,
            ),
        }

        let title = ui.painter().layout_no_wrap(
            row.title.to_owned(),
            theme::font_body(16.5),
            theme::text_strong(),
        );
        ui.painter().galley(
            egui::pos2(rect.left() + text_x, rect.center().y - title.size().y / 2.0),
            title,
            theme::text_strong(),
        );

        let chevron = egui::pos2(rect.right() - 20.0, rect.center().y);
        widgets::paint_chevron(ui.ctx(), ui.painter(), chevron, theme::muted());
        if row.badge > 0 {
            let label = if row.badge > 9 {
                "9+".to_owned()
            } else {
                row.badge.to_string()
            };
            let galley = ui
                .painter()
                .layout_no_wrap(label, theme::font_semi(12.0), Color32::WHITE);
            let radius = (galley.size().x / 2.0 + 6.0).max(10.0);
            let center = egui::pos2(chevron.x - 22.0, rect.center().y);
            ui.painter().circle_filled(center, radius, theme::danger());
            ui.painter()
                .galley(center - galley.size() / 2.0, galley, Color32::WHITE);
        }

        if index + 1 < rows.len() {
            ui.painter().line_segment(
                [
                    egui::pos2(rect.left() + text_x, rect.bottom()),
                    egui::pos2(rect.right(), rect.bottom()),
                ],
                Stroke::new(1.0, theme::divider()),
            );
        }
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            picked = Some(index);
        }
    }
    // The outline goes on last: a pressed row's highlight reaches the container's edge and must
    // never cover the border (it used to vanish while a row was held).
    ui.painter()
        .rect_stroke(group, CornerRadius::same(radius), outline, StrokeKind::Inside);
    picked
}

fn initials(name: &str) -> Option<String> {
    let value: String = name
        .split_whitespace()
        .take(2)
        .filter_map(|part| part.chars().next())
        .collect();
    (!value.is_empty()).then(|| value.to_uppercase())
}
