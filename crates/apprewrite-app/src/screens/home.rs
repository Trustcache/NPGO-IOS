//! Home: greeting, the next real class, barcode and today's timeline.

use chrono::{Local, NaiveDate, Timelike};
use egui::{Align2, Sense, Vec2};

use crate::widgets;
use apprewrite_api::Screen;
use apprewrite_api::model::{AttendanceRowKind, UiClass, clock_minutes};
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

pub fn ui(
    ui: &mut egui::Ui,
    state: &mut AppState,
    barcode: &mut widgets::BarcodeCache,
) -> Option<Screen> {
    let now = Local::now();
    let today = now.date_naive();
    let unread = super::unread_count(state);
    let (_, bell) = widgets::header_bell(
        ui,
        &greeting_text(state.nickname(), state.display_name()),
        &today.format("%A %d %b").to_string(),
        false,
        unread,
    );
    if bell {
        return Some(Screen::Notifications);
    }

    state.auto_load_home();
    state.ensure_card();
    super::banner(ui, state);
    widgets::error_banner(ui, state.last_error());

    let classes = state.home_classes();
    let now_minutes = now.hour() * 60 + now.minute();
    let hero = checked_in_now(&classes, today, now_minutes, state)
        .or_else(|| next_up_class(&classes, today, now_minutes));
    let mut today_classes: Vec<&UiClass> =
        classes.iter().filter(|class| class.date == today).collect();
    today_classes.sort_by_key(|class| class.start.clone());
    if state.home_loading() && classes.is_empty() {
        crate::loaders::loading(ui, "Loading your schedule");
        super::status(ui, state);
        return None;
    }
    let mut open_class: Option<UiClass> = None;
    if let Some(class) = hero {
        let (scan, open) = next_up(ui, class, today, state.home_hero_mark(class));
        if scan {
            super::scan_attendance(state);
        } else if open {
            open_class = Some(class.clone());
        }
        ui.add_space(10.0);
    }

    if barcode.has_image() && state.show_barcode_home() {
        widgets::barcode_card(ui, barcode, true, "");
        ui.add_space(8.0);
    }

    theme::section(ui, "Today");
    if classes.is_empty() {
        widgets::empty(ui, &super::empty_hint(&state.view().source, "classes"));
    } else if today_classes.is_empty() {
        widgets::card(ui, |ui| {
            widgets::title(ui, "No classes today");
        });
    } else {
        for class in &today_classes {
            if timeline_row(ui, class, state.home_mark(class)) {
                open_class = Some((*class).clone());
            }
        }
    }

    // A tap on a class opens the same sheet as in the Timetable.
    if let Some(class) = open_class {
        apprewrite_platform::haptic(apprewrite_platform::Haptic::Light);
        state.open_timetable_detail(class);
    }
    super::timetable::detail_modal(ui, state);

    ui.add_space(8.0);
    super::status(ui, state);
    None
}

/// The class card. Returns (scan button tapped, card tapped).
fn next_up(
    ui: &mut egui::Ui,
    class: &UiClass,
    today: NaiveDate,
    mark: Option<AttendanceRowKind>,
) -> (bool, bool) {
    let (fill, prefix, strong, soft) = match mark {
        None => {
            // The unmarked hero is a deep brand surface, so its copy stays white
            // even when the palette's main colour is a bright pastel.
            let fill = theme::palette().hero_fill();
            (fill, "NEXT UP", egui::Color32::WHITE, theme::primary_soft())
        }
        Some(kind) => {
            let fill = mark_color(kind);
            let strong = theme::text_on(fill);
            let prefix = if kind == AttendanceRowKind::Attended {
                "CHECKED IN"
            } else {
                "MARKED ABSENT"
            };
            (fill, prefix, strong, strong.gamma_multiply(0.78))
        }
    };
    // Where the countdown's numbers are, so the scan button can sit level with them.
    let mut timer_middle: Option<f32> = None;
    let has_timer = mark.is_none() && countdown_text(class, Local::now()).is_some();
    let card = theme::hero_frame()
        .inner_margin(egui::Margin::symmetric(CARD_MARGIN as i8, CARD_MARGIN as i8))
        .fill(fill)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(CARD_MIN_HEIGHT);
            let date = if class.date == today {
                String::new()
            } else {
                format!("{} · ", class.date.format("%a %d %b"))
            };
            ui.label(
                egui::RichText::new(format!("{prefix} · {date}{} – {}", class.start, class.end))
                    .font(theme::font_semi(14.0))
                    .color(soft),
            );
            ui.add_space(3.0);
            // With a countdown the scan button sits beside the countdown, well below the title.
            // Without one (a marked class) it is bottom right, so the title stops short of it.
            let reserve = if mark == Some(AttendanceRowKind::Attended) || has_timer {
                0.0
            } else {
                SCAN_WIDTH + SCAN_GAP
            };
            ui.scope(|ui| {
                ui.set_max_width((ui.available_width() - reserve).max(40.0));
                widgets::truncated_text(ui, &class.subject, theme::font_bold(24.0), strong);
                if !class.location.trim().is_empty() {
                    ui.add_space(3.0);
                    widgets::truncated_text(ui, &class.location, theme::font_semi(19.0), soft);
                }
            });
            // A marked card shows the result for its 30-minute window, then
            // advances without a tap, so keep repainting while it is shown.
            if mark.is_none() {
                if let Some(countdown) = countdown_text(class, Local::now()) {
                    ui.add_space(5.0);
                    ui.label(
                        egui::RichText::new("STARTS IN")
                            .font(theme::font_semi(11.0))
                            .color(soft),
                    );
                    let timer = ui.label(
                        egui::RichText::new(countdown)
                            .font(theme::font_bold(18.0))
                            .color(strong),
                    );
                    timer_middle = Some(timer.rect.center().y);
                    // Keep the seconds live while the screen is idle.
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs(1));
                }
            } else {
                // Re-evaluate the check-in window even when nothing is tapped.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
            }
        });
    let tap = ui.interact(
        card.response.rect,
        ui.scope_id().with(("home_hero_tap", &class.key, &class.start)),
        Sense::click(),
    );
    // Scanning is one tap away from the class it is for, bottom right of the card.
    if mark == Some(AttendanceRowKind::Attended) {
        return (false, tap.clicked());
    }
    let rect = scan_button_rect(card.response.rect, timer_middle);
    let scan = widgets::scan_button(ui, rect);
    (scan, tap.clicked() && !scan)
}

/// Where the scan button (a glass pill reading "Scan") goes: at the right of the card, inside
/// the same margin as the text on the right and at the bottom (equal gaps), and never lower
/// than the countdown's numbers.
fn scan_button_rect(card: egui::Rect, timer_middle: Option<f32>) -> egui::Rect {
    let size = egui::vec2(SCAN_WIDTH, SCAN_HEIGHT);
    let corner_middle = card.bottom() - CARD_MARGIN - size.y / 2.0;
    let middle = timer_middle.map_or(corner_middle, |timer| timer.min(corner_middle));
    // Always inside the card, whatever the text above it takes.
    let top = (middle - size.y / 2.0).clamp(card.top() + 8.0, (card.bottom() - 8.0 - size.y).max(card.top() + 8.0));
    let right = card.right() - CARD_MARGIN;
    egui::Rect::from_min_size(egui::pos2(right - size.x, top), size)
}

/// Size of the scan button: the system's QR symbol with the word "Scan" beside it.
const SCAN_WIDTH: f32 = 104.0;
const SCAN_HEIGHT: f32 = 38.0;
/// Space kept between the title and the scan button.
const SCAN_GAP: f32 = 10.0;
/// Margin inside the class card.
const CARD_MARGIN: f32 = 18.0;
/// The card is never shorter than this.
const CARD_MIN_HEIGHT: f32 = 118.0;

/// Compact countdown to the next class; days and hours only appear when non-zero.
fn countdown_text(class: &UiClass, now: chrono::DateTime<Local>) -> Option<String> {
    let start = clock_minutes(&class.start)?;
    let target = class.date.and_hms_opt(start / 60, start % 60, 0)?;
    format_countdown(
        target
            .signed_duration_since(now.naive_local())
            .num_seconds(),
    )
}

fn format_countdown(total_seconds: i64) -> Option<String> {
    if total_seconds <= 0 {
        return None;
    }
    let days = total_seconds / 86_400;
    let hours = (total_seconds % 86_400) / 3_600;
    let minutes = (total_seconds % 3_600) / 60;
    let seconds = total_seconds % 60;
    Some(if days > 0 {
        format!("{days}d {hours:02}h {minutes:02}m {seconds:02}s")
    } else if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else {
        format!("{minutes}m {seconds:02}s")
    })
}

/// Green for a present check-in, red for absent, muted while unmarked. This
/// matches the attendance screen so one class never has two verdicts.
fn mark_color(kind: AttendanceRowKind) -> egui::Color32 {
    match kind {
        AttendanceRowKind::Attended => theme::success(),
        AttendanceRowKind::Absent => theme::danger(),
        AttendanceRowKind::Unmarked => theme::muted(),
    }
}

/// A class in progress that was already checked into keeps the hero slot (in
/// its result colour) for 30 minutes instead of jumping to the next class.
fn checked_in_now<'a>(
    classes: &'a [UiClass],
    today: NaiveDate,
    now_minutes: u32,
    state: &AppState,
) -> Option<&'a UiClass> {
    classes
        .iter()
        .filter(|class| class.date == today && in_progress(class, now_minutes))
        .find(|class| state.home_hero_mark(class).is_some())
}

fn in_progress(class: &UiClass, now_minutes: u32) -> bool {
    match (clock_minutes(&class.start), clock_minutes(&class.end)) {
        (Some(start), Some(end)) => start <= now_minutes && now_minutes < end,
        _ => false,
    }
}

/// The earliest class that has not started yet, today or on a later day.
fn next_up_class(classes: &[UiClass], today: NaiveDate, now_minutes: u32) -> Option<&UiClass> {
    classes
        .iter()
        .filter(|class| {
            class.date > today
                || (class.date == today
                    && clock_minutes(&class.start).is_some_and(|start| start >= now_minutes))
        })
        .min_by(|a, b| a.date.cmp(&b.date).then_with(|| a.start.cmp(&b.start)))
}

/// "Hello, <nickname>" when a nickname is set (Settings > Appearance), else the school name.
fn greeting_text(nickname: &str, name: Option<&str>) -> String {
    let nickname = nickname.trim();
    if !nickname.is_empty() {
        return format!("Hello, {nickname}");
    }
    match name.map(shortened_name) {
        Some(name) => format!("Hello, {name}"),
        None => "Hello there".to_owned(),
    }
}

/// Only two words of a real name reach the greeting (a three-word name keeps
/// its last two, other lengths their first two) so a long name cannot overflow.
fn shortened_name(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let selected = if words.len() == 3 {
        &words[1..]
    } else {
        &words[..words.len().min(2)]
    };
    selected.join(" ")
}

fn timeline_row(ui: &mut egui::Ui, class: &UiClass, mark: Option<AttendanceRowKind>) -> bool {
    let accent = mark.map(mark_color);
    let row = egui::Frame::new()
        .fill(accent.map_or_else(theme::surface, |accent| {
            theme::surface().lerp_to_gamma(accent, 0.14)
        }))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .stroke(egui::Stroke::new(
            1.0,
            accent.map_or_else(theme::divider, |accent| accent.gamma_multiply(0.55)),
        ))
        .shadow(theme::soft_shadow())
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(40.0);
            let row_width = ui.available_width();
            ui.horizontal_top(|ui| {
                let (time_rect, _) = ui.allocate_exact_size(Vec2::new(62.0, 38.0), Sense::hover());
                ui.painter().text(
                    time_rect.left_top(),
                    Align2::LEFT_TOP,
                    &class.start,
                    theme::font_semi(14.0),
                    theme::text_strong(),
                );
                ui.painter().text(
                    time_rect.left_bottom(),
                    Align2::LEFT_BOTTOM,
                    &class.end,
                    theme::font_body(12.0),
                    theme::muted(),
                );

                let text_width = (row_width - 62.0 - 14.0).max(1.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(text_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_max_width(text_width);
                        widgets::truncated_text(
                            ui,
                            &class.subject,
                            theme::font_semi(14.0),
                            theme::text_strong(),
                        );
                        if !class.location.trim().is_empty() {
                            widgets::truncated_text(
                                ui,
                                &class.location,
                                theme::font_body(12.0),
                                theme::muted(),
                            );
                        }
                    },
                );
            });
        });
    ui.add_space(6.0);
    ui.interact(
        row.response.rect,
        ui.scope_id().with(("home_row_tap", &class.key, &class.start)),
        Sense::click(),
    )
    .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use apprewrite_api::model::ClassKind;

    fn class(date: NaiveDate, start: &str) -> UiClass {
        UiClass {
            key: start.to_owned(),
            date,
            subject: "CYBER OPS".to_owned(),
            location: "BLK 1".to_owned(),
            start: start.to_owned(),
            end: "10:00".to_owned(),
            kind: ClassKind::Ipl,
            seat: String::new(),
            module_id: String::new(),
            repeat_weekly: false,
        }
    }

    #[test]
    fn greeting_shortens_names_by_word_count() {
        assert_eq!(shortened_name("Kenny"), "Kenny");
        assert_eq!(shortened_name("Kenny Wong"), "Kenny Wong");
        assert_eq!(shortened_name("TAN WEI MING"), "WEI MING");
        assert_eq!(shortened_name("KENNY WONG YU TENG"), "KENNY WONG");
        assert_eq!(shortened_name("  Kenny  Wong  "), "Kenny Wong");
        assert_eq!(shortened_name("  TAN   WEI  MING  "), "WEI MING");
        assert_eq!(shortened_name(""), "");
    }

    #[test]
    fn the_scan_button_sits_at_the_right_level_with_the_countdown() {
        let card = egui::Rect::from_min_size(egui::pos2(16.0, 100.0), egui::vec2(361.0, 150.0));
        let rect = scan_button_rect(card, Some(212.0));
        assert_eq!(rect.size(), egui::vec2(SCAN_WIDTH, SCAN_HEIGHT));
        assert_eq!(rect.right(), card.right() - CARD_MARGIN, "inside the text margin");
        let low = scan_button_rect(card, Some(240.0));
        assert_eq!(low.bottom(), card.bottom() - CARD_MARGIN, "same gap below as on the right");
        let high = scan_button_rect(card, Some(150.0));
        assert_eq!(high.center().y, 150.0, "never lower than the countdown's numbers");
        // No countdown: the bottom right corner, inside the text margin.
        let corner = scan_button_rect(card, None);
        assert_eq!(corner.bottom(), card.bottom() - CARD_MARGIN);
        // A countdown near the top or bottom edge never pushes the button out of the card.
        assert!(scan_button_rect(card, Some(card.top())).top() >= card.top());
        assert!(scan_button_rect(card, Some(card.bottom() + 40.0)).bottom() <= card.bottom());
    }

    #[test]
    fn greeting_uses_the_real_name_or_a_clean_fallback() {
        assert_eq!(greeting_text("", None), "Hello there");
        assert_eq!(greeting_text("Jay", Some("TAN WEI MING")), "Hello, Jay");
        assert_eq!(greeting_text("  ", None), "Hello there");
        assert_eq!(
            greeting_text("", Some("KENNY WONG YU TENG")),
            "Hello, KENNY WONG"
        );
        assert_eq!(greeting_text("", Some("TAN WEI MING")), "Hello, WEI MING");
    }

    #[test]
    fn next_up_skips_started_classes_and_uses_real_dates() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        let classes = vec![
            class(today, "08:00"),
            class(today, "09:00"),
            class(today + chrono::Duration::days(1), "08:00"),
        ];
        assert_eq!(
            next_up_class(&classes, today, 8 * 60 + 30).map(|class| class.start.as_str()),
            Some("09:00")
        );
        assert_eq!(
            next_up_class(&classes, today, 9 * 60 + 30).map(|class| class.date),
            Some(today + chrono::Duration::days(1))
        );
    }

    #[test]
    fn countdown_drops_leading_zero_units() {
        assert_eq!(format_countdown(0), None);
        assert_eq!(format_countdown(-5), None);
        assert_eq!(format_countdown(61).as_deref(), Some("1m 01s"));
        assert_eq!(format_countdown(3_661).as_deref(), Some("1h 01m 01s"));
        assert_eq!(format_countdown(90_061).as_deref(), Some("1d 01h 01m 01s"));
    }
}
