//! iOS Settings-style building blocks: a hero card, plain section titles and grouped rows
//! (glyph, title, subtitle, trailing value) in one rounded container. Pages such as Exam
//! results and Balance are assembled from these so they read like a native settings screen.

use egui::{Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2};

use crate::widgets::{self, Icon};
use apprewrite_theme as theme;

/// A leading glyph: an SF Symbol where the platform has them, otherwise a drawn icon.
#[derive(Debug, Clone, Copy)]
pub struct Glyph<'a> {
    pub symbol: &'a str,
    pub fallback: Icon,
    pub tint: Color32,
}

/// What sits at the right end of a row.
#[derive(Debug, Clone, Copy)]
pub enum Trailing<'a> {
    None,
    /// A bold value, e.g. a GPA.
    Value(&'a str),
    /// A capsule, e.g. a grade.
    Pill(&'a str),
    /// A disclosure arrow: the row opens something.
    Chevron,
    /// A coloured status capsule, e.g. "Present" in green.
    Status(&'a str, Color32),
}

/// Something a row draws itself at its left end (a progress ring, say) in a square of `width`.
pub struct Leading<'a> {
    pub width: f32,
    pub paint: &'a dyn Fn(&Ui, Rect),
}

#[derive(Debug, Clone, Copy)]
pub struct Row<'a> {
    pub glyph: Option<Glyph<'a>>,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub trailing: Trailing<'a>,
}

const ROW_MIN_HEIGHT: f32 = 56.0;
const ROW_PAD_Y: f32 = 13.0;
const GLYPH_SLOT: f32 = 30.0;
const GLYPH_GAP: f32 = 14.0;

/// Plain section title above a group (not shouting capitals).
pub fn section_title(ui: &mut Ui, text: &str) {
    ui.add_space(20.0);
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(theme::font_semi(19.0))
                .color(theme::muted()),
        )
        .wrap(),
    );
    ui.add_space(8.0);
}

/// A rounded container for rows, with the same fill and outline as every other card.
pub fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (fill, stroke, radius) = widgets::card_look();
    let slot_id = egui::Id::NULL.with("kit_group_highlight_slot");
    let rows_id = egui::Id::NULL.with("kit_group_highlight_rows");
    let mut slot = None;
    let response = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(egui::Margin {
            left: 16,
            right: 16,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            // A pressed row's highlight is painted after the group's size is known, into a place
            // reserved here (under the rows' text), so it can follow the group's rounded corners
            // and stay inside its outline.
            slot = Some(ui.painter().add(egui::Shape::Noop));
            ui.data_mut(|data| {
                data.insert_temp(slot_id, true);
                data.remove_temp::<(f32, f32)>(rows_id);
            });
            let inner = add(ui);
            ui.data_mut(|data| data.remove_temp::<bool>(slot_id));
            inner
        });
    let pressed = ui.data_mut(|data| data.remove_temp::<(f32, f32)>(rows_id));
    if let (Some(slot), Some((top, bottom))) = (slot, pressed) {
        let group = response.response.rect;
        let line = stroke.width;
        let corner = radius.saturating_sub(1);
        let first = top <= group.top() + 1.0;
        let last = bottom >= group.bottom() - 1.0;
        let rect = Rect::from_min_max(
            egui::pos2(group.left() + line, top.max(group.top() + line)),
            egui::pos2(group.right() - line, bottom.min(group.bottom() - line)),
        );
        let (above, below) = (if first { corner } else { 0 }, if last { corner } else { 0 });
        ui.painter().set(
            slot,
            egui::Shape::rect_filled(
                rect,
                CornerRadius {
                    nw: above,
                    ne: above,
                    sw: below,
                    se: below,
                },
                theme::pressed_fill(),
            ),
        );
    }
    response.inner
}

/// Paint the highlight of a held row: inside a [`group`] it is left to the group (which knows
/// where its corners and outline are); anywhere else the row paints it itself.
fn press_highlight(ui: &mut Ui, rect: Rect) {
    let slot_id = egui::Id::NULL.with("kit_group_highlight_slot");
    let rows_id = egui::Id::NULL.with("kit_group_highlight_rows");
    let in_group = ui.data(|data| data.get_temp::<bool>(slot_id)).unwrap_or(false);
    if in_group {
        ui.data_mut(|data| data.insert_temp(rows_id, (rect.top(), rect.bottom())));
    } else {
        ui.painter()
            .rect_filled(rect.expand2(Vec2::new(16.0, 0.0)), 0.0, theme::pressed_fill());
    }
}

/// A hairline between two rows of a group, inset past the glyph column.
pub fn separator(ui: &mut Ui, inset: f32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + inset, rect.center().y),
            egui::pos2(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0, theme::divider()),
    );
}

/// The inset that lines a separator up with the row text when rows have glyphs.
pub const GLYPH_INSET: f32 = GLYPH_SLOT + GLYPH_GAP;

fn paint_glyph(ui: &Ui, glyph: &Glyph, center: egui::Pos2, point_size: f32) {
    match widgets::sf_symbol(ui.ctx(), glyph.symbol, point_size, widgets::SYMBOL_MEDIUM) {
        Some(texture) => widgets::paint_symbol(ui.painter(), &texture, center, glyph.tint),
        None => widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(center, Vec2::splat(point_size)),
            glyph.fallback,
            glyph.tint,
            1.8,
        ),
    }
}

/// A big card that introduces a page: a coloured tile with a white symbol, the title, an
/// optional chip at the right and a description underneath.
pub fn hero_card(ui: &mut Ui, glyph: Glyph, title: &str, chip: &str, description: &str) {
    const TILE: f32 = 52.0;
    let (fill, stroke, radius) = widgets::card_look();
    egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(egui::Margin::symmetric(18, 18))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let width = ui.available_width();
            let chip_width = if chip.is_empty() {
                0.0
            } else {
                ui.painter()
                    .layout_no_wrap(chip.to_owned(), theme::font_semi(13.0), theme::muted())
                    .size()
                    .x
                    + 24.0
            };
            let gap = ui.spacing().item_spacing.x;
            let text_width = (width - TILE - gap - if chip_width > 0.0 { chip_width + gap } else { 0.0 })
                .max(40.0);
            ui.horizontal_top(|ui| {
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(TILE), Sense::hover());
                ui.painter()
                    .rect_filled(tile, CornerRadius::same(14), glyph.tint);
                let white = Glyph {
                    tint: Color32::WHITE,
                    ..glyph
                };
                paint_glyph(ui, &white, tile.center(), 26.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(text_width, TILE),
                    Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_max_width(text_width);
                        ui.add(
                            egui::Label::new(
                                RichText::new(title)
                                    .font(theme::font_bold(25.0))
                                    .color(theme::text_strong()),
                            )
                            .truncate(),
                        );
                    },
                );
                if chip_width > 0.0 {
                    ui.allocate_ui_with_layout(
                        Vec2::new(chip_width, TILE),
                        Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            widgets::pill(ui, chip, theme::primary_tint(), theme::primary_text());
                        },
                    );
                }
            });
            if !description.is_empty() {
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(description)
                            .font(theme::font_body(16.0))
                            .color(theme::muted()),
                    )
                    .wrap(),
                );
            }
        });
}

/// One row of a group. Returns the row's response.
pub fn row(ui: &mut Ui, spec: &Row) -> egui::Response {
    row_with(ui, spec, None)
}

/// A row with a custom leading element.
pub fn row_with(ui: &mut Ui, spec: &Row, leading: Option<Leading>) -> egui::Response {
    let width = ui.available_width();
    let glyph_width = if let Some(leading) = &leading {
        leading.width + GLYPH_GAP
    } else if spec.glyph.is_some() {
        GLYPH_SLOT + GLYPH_GAP
    } else {
        0.0
    };
    let trailing_galley = match spec.trailing {
        Trailing::None | Trailing::Chevron => None,
        Trailing::Value(text) => {
            // The value keeps to one line: it shrinks a little before the title is squeezed.
            let title_width = ui
                .painter()
                .layout_no_wrap(spec.title.to_owned(), theme::font_semi(17.0), theme::text_strong())
                .size()
                .x;
            let room = (width - glyph_width - title_width - 16.0).max(60.0);
            let mut size = 18.0;
            let mut galley = ui.painter().layout_no_wrap(
                text.to_owned(),
                theme::font_bold(size),
                theme::text_strong(),
            );
            while galley.size().x > room && size > 12.0 {
                size -= 1.0;
                galley = ui.painter().layout_no_wrap(
                    text.to_owned(),
                    theme::font_bold(size),
                    theme::text_strong(),
                );
            }
            Some(galley)
        }
        Trailing::Pill(text) => Some(ui.painter().layout_no_wrap(
            text.to_owned(),
            theme::font_semi(16.0),
            theme::primary_text(),
        )),
        Trailing::Status(text, color) => Some(ui.painter().layout_no_wrap(
            text.to_owned(),
            theme::font_semi(14.5),
            color,
        )),
    };
    let trailing_width = match (&trailing_galley, spec.trailing) {
        (Some(galley), Trailing::Pill(_) | Trailing::Status(..)) => galley.size().x + 28.0,
        (Some(galley), _) => galley.size().x,
        (None, Trailing::Chevron) => 14.0,
        _ => 0.0,
    };
    let reserved = if trailing_width > 0.0 {
        trailing_width + 12.0
    } else {
        0.0
    };
    let text_width = (width - glyph_width - reserved).max(40.0);
    let title = ui.painter().layout(
        spec.title.to_owned(),
        theme::font_semi(17.0),
        theme::text_strong(),
        text_width,
    );
    let subtitle = (!spec.subtitle.is_empty()).then(|| {
        ui.painter().layout(
            spec.subtitle.to_owned(),
            theme::font_body(15.5),
            theme::muted(),
            text_width,
        )
    });
    let text_height = title.size().y + subtitle.as_ref().map_or(0.0, |galley| 3.0 + galley.size().y);
    let height = (text_height + ROW_PAD_Y * 2.0).max(ROW_MIN_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    if response.is_pointer_button_down_on() {
        press_highlight(ui, rect);
    }

    if let Some(leading) = &leading {
        (leading.paint)(
            ui,
            Rect::from_center_size(
                egui::pos2(rect.left() + leading.width / 2.0, rect.center().y),
                Vec2::splat(leading.width),
            ),
        );
    } else if let Some(glyph) = &spec.glyph {
        paint_glyph(
            ui,
            glyph,
            egui::pos2(rect.left() + GLYPH_SLOT / 2.0, rect.center().y),
            22.0,
        );
    }
    let text_x = rect.left() + glyph_width;
    let top = rect.center().y - text_height / 2.0;
    let title_height = title.size().y;
    ui.painter()
        .galley(egui::pos2(text_x, top), title, theme::text_strong());
    if let Some(galley) = subtitle {
        ui.painter().galley(
            egui::pos2(text_x, top + title_height + 3.0),
            galley,
            theme::muted(),
        );
    }
    if matches!(spec.trailing, Trailing::Chevron) {
        let center = egui::pos2(rect.right() - 7.0, rect.center().y);
        match widgets::sf_symbol(ui.ctx(), "chevron.right", 15.0, widgets::SYMBOL_MEDIUM) {
            Some(texture) => widgets::paint_symbol(ui.painter(), &texture, center, theme::muted()),
            None => {
                let stroke = Stroke::new(2.0, theme::muted());
                ui.painter().line_segment([center + Vec2::new(-3.0, -6.0), center + Vec2::new(3.0, 0.0)], stroke);
                ui.painter().line_segment([center + Vec2::new(3.0, 0.0), center + Vec2::new(-3.0, 6.0)], stroke);
            }
        }
    }
    if let Some(galley) = trailing_galley {
        match spec.trailing {
            Trailing::Pill(_) => {
                let pill = Rect::from_center_size(
                    egui::pos2(rect.right() - trailing_width / 2.0, rect.center().y),
                    Vec2::new(trailing_width, 32.0),
                );
                ui.painter()
                    .rect_filled(pill, CornerRadius::same(16), theme::primary_tint());
                ui.painter().galley(
                    pill.center() - galley.size() / 2.0,
                    galley,
                    theme::primary_text(),
                );
            }
            Trailing::Status(_, color) => {
                let pill = Rect::from_center_size(
                    egui::pos2(rect.right() - trailing_width / 2.0, rect.center().y),
                    Vec2::new(trailing_width, 30.0),
                );
                ui.painter()
                    .rect_filled(pill, CornerRadius::same(15), color.gamma_multiply(0.16));
                ui.painter()
                    .galley(pill.center() - galley.size() / 2.0, galley, color);
            }
            _ => {
                ui.painter().galley(
                    egui::pos2(
                        rect.right() - galley.size().x,
                        rect.center().y - galley.size().y / 2.0,
                    ),
                    galley,
                    theme::text_strong(),
                );
            }
        }
    }
    response
}

/// A group row with a text field at the right (`title` on the left, the value typed on the
/// right in the same line). Returns the field's response.
pub fn field_row(
    ui: &mut Ui,
    title: &str,
    text: &mut String,
    hint: &str,
    char_limit: usize,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ROW_MIN_HEIGHT), Sense::hover());
    let label = ui
        .painter()
        .layout_no_wrap(title.to_owned(), theme::font_semi(17.0), theme::text_strong());
    ui.painter().galley(
        egui::pos2(rect.left(), rect.center().y - label.size().y / 2.0),
        label.clone(),
        theme::text_strong(),
    );
    let left = rect.left() + label.size().x + 14.0;
    let field = Rect::from_min_max(
        egui::pos2(left.min(rect.right() - 90.0), rect.top() + 6.0),
        egui::pos2(rect.right(), rect.bottom() - 6.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(field)
            .layout(Layout::right_to_left(egui::Align::Center)),
    );
    let mut edit = egui::TextEdit::singleline(text)
        .frame(egui::Frame::NONE)
        .align(egui::Align2::RIGHT_CENTER)
        .desired_width(field.width())
        .margin(egui::Margin::ZERO)
        .font(theme::font_body(17.0))
        .text_color(theme::text_strong())
        .hint_text(RichText::new(hint).color(theme::muted()).font(theme::font_body(17.0)));
    if char_limit > 0 {
        edit = edit.char_limit(char_limit);
    }
    child.add(edit)
}

/// A group row that is a single tappable action (e.g. a red "Delete").
pub fn action_row(ui: &mut Ui, title: &str, color: Color32) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, ROW_MIN_HEIGHT), Sense::click());
    if response.is_pointer_button_down_on() {
        press_highlight(ui, rect);
    }
    let galley = ui
        .painter()
        .layout_no_wrap(title.to_owned(), theme::font_semi(17.0), color);
    ui.painter().galley(
        egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(add: impl FnOnce(&mut Ui)) -> Rect {
        let mut add = Some(add);
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Dark, None);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(360.0, 800.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.1),
            ..Default::default()
        };
        let mut used = Rect::NOTHING;
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_width(screen.width());
            if let Some(add) = add.take() {
                add(ui);
            }
            used = ui.min_rect();
        });
        output.textures_delta.clear();
        used
    }

    #[test]
    fn grouped_rows_stay_inside_a_phone_width() {
        let used = run(|ui| {
            hero_card(
                ui,
                Glyph {
                    symbol: "graduationcap.fill",
                    fallback: Icon::Document,
                    tint: Color32::from_rgb(0, 122, 255),
                },
                "Career & Engineering Professional Preparation",
                "AY2026 Semester 1",
                "Electronic & Computer Engineering",
            );
            section_title(ui, "Module results");
            group(ui, |ui| {
                row(
                    ui,
                    &Row {
                        glyph: None,
                        title: "CAREER & ENGINEERING PROFESSIONAL PREPARATION",
                        subtitle: "015044 · 3.00 credits",
                        trailing: Trailing::Pill("B+"),
                    },
                );
                separator(ui, 0.0);
                row(
                    ui,
                    &Row {
                        glyph: Some(Glyph {
                            symbol: "star.fill",
                            fallback: Icon::Info,
                            tint: Color32::from_rgb(255, 149, 0),
                        }),
                        title: "Current GPA",
                        subtitle: "",
                        trailing: Trailing::Value("2.8205"),
                    },
                );
            });
        });
        assert!(used.width() <= 360.5, "content is {} wide", used.width());
        assert!(used.height() > 120.0);
    }

    #[test]
    fn a_long_title_makes_the_row_taller_not_wider() {
        let short = run(|ui| {
            row(
                ui,
                &Row {
                    glyph: None,
                    title: "Maths",
                    subtitle: "",
                    trailing: Trailing::Pill("A"),
                },
            );
        });
        let long = run(|ui| {
            row(
                ui,
                &Row {
                    glyph: None,
                    title: "ELECTRICAL ENGINEERING FUNDAMENTALS AND PRACTICE FOR EVERYONE",
                    subtitle: "",
                    trailing: Trailing::Pill("A"),
                },
            );
        });
        assert!(long.height() > short.height());
        assert!(long.width() <= 360.5);
    }

    #[test]
    fn rows_with_leading_status_chevron_and_fields_fit_a_phone() {
        let mut text = String::new();
        let used = run(|ui| {
            group(ui, |ui| {
                let ring = |ui: &Ui, rect: Rect| {
                    ui.painter().circle_filled(rect.center(), 10.0, Color32::GREEN);
                };
                row_with(
                    ui,
                    &Row {
                        glyph: None,
                        title: "Industrial Automation and Control Systems Engineering",
                        subtitle: "ET0001",
                        trailing: Trailing::Chevron,
                    },
                    Some(Leading { width: 46.0, paint: &ring }),
                );
                separator(ui, 60.0);
                row(
                    ui,
                    &Row {
                        glyph: Some(Glyph {
                            symbol: "checkmark.circle.fill",
                            fallback: Icon::Document,
                            tint: Color32::GREEN,
                        }),
                        title: "Tue 15 Dec",
                        subtitle: "09:00–10:00 · Marked 09:02",
                        trailing: Trailing::Status("Present", Color32::GREEN),
                    },
                );
                separator(ui, 0.0);
                field_row(ui, "Subject", &mut text, "Industrial Automation", 0);
                separator(ui, 0.0);
                action_row(ui, "Delete", Color32::RED);
            });
        });
        assert!(used.width() <= 360.0 + 0.5, "{used:?}");
    }
}
