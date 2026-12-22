//! The Timetable's month view: a calendar grid with NP's holidays and exam weeks shaded, a dot
//! under every day that has classes, and the selected day's classes below.
//!
//! The school's app only syncs about two weeks of classes. Past that, a teaching day shows the
//! classes of the student's latest synced week (an "expected" class, drawn lighter and not
//! tappable), because a semester's timetable normally just repeats.

use std::collections::HashSet;

use chrono::{Datelike, Duration, NaiveDate};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use super::timetable::{class_color_slot, listed_ct, monday_of, timetable_bar_colors};

/// Whether the CT list names this class (it is then a test, not an ordinary lesson).
pub(crate) fn is_listed_ct(class: &UiClass, list: &apprewrite_api::model::TimetableTests) -> bool {
    listed_ct(class, list)
}
use crate::academic_calendar::{self as calendar, Tone};
use crate::widgets::{self, Icon};
use apprewrite_api::model::{ClassKind, UiClass};
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

/// One class on a day: a synced one, or one expected from the latest synced week.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub class: UiClass,
    pub expected: bool,
}

/// The classes the school's schedule holds are IPL and OAL rows; tests and exams are separate.
fn is_lesson(class: &UiClass) -> bool {
    matches!(class.kind, ClassKind::Ipl | ClassKind::Oal)
}

/// The Sunday that ends the last week the synced schedule reaches into, if it has any lessons.
pub fn known_until(classes: &[UiClass]) -> Option<NaiveDate> {
    classes
        .iter()
        .filter(|class| !class.repeat_weekly && is_lesson(class))
        .map(|class| class.date)
        .max()
        .map(|last| monday_of(last) + Duration::days(6))
}

/// The week (its Monday) whose classes stand in for `date`: of the two latest synced teaching
/// weeks, the one an even number of weeks away (so an alternate-week timetable stays right), else
/// the latest.
fn pattern_monday(classes: &[UiClass], date: NaiveDate) -> Option<NaiveDate> {
    let mut mondays: Vec<NaiveDate> = classes
        .iter()
        .filter(|class| !class.repeat_weekly && is_lesson(class))
        .map(|class| monday_of(class.date))
        .filter(|monday| calendar::period_on(*monday) == Some(calendar::PeriodKind::Teaching))
        .collect();
    mondays.sort();
    mondays.dedup();
    let latest_two: Vec<NaiveDate> = mondays.iter().rev().take(2).copied().collect();
    let target = monday_of(date);
    latest_two
        .iter()
        .copied()
        .find(|monday| ((target - *monday).num_days() / 7).rem_euclid(2) == 0)
        .or_else(|| latest_two.first().copied())
}

/// The classes on `date` in time order: the synced ones, the student's own weekly classes, and,
/// on teaching days after the synced weeks, the expected ones.
pub fn entries_for(classes: &[UiClass], date: NaiveDate, today: NaiveDate) -> Vec<Entry> {
    let mut out: Vec<Entry> = classes
        .iter()
        .filter(|class| class.date == date)
        .map(|class| Entry {
            class: class.clone(),
            expected: false,
        })
        .collect();
    // The student's own weekly classes come back every teaching week.
    let first_synced = classes
        .iter()
        .filter(|class| !class.repeat_weekly)
        .map(|class| class.date)
        .min()
        .unwrap_or(today)
        .min(today);
    if date >= first_synced && calendar::is_teaching_day(date) {
        for class in classes.iter().filter(|class| {
            class.repeat_weekly && class.date != date && class.date.weekday() == date.weekday()
        }) {
            let mut occurrence = class.clone();
            occurrence.date = date;
            out.push(Entry {
                class: occurrence,
                expected: false,
            });
        }
    }
    // After the weeks the school has synced, a teaching day repeats the latest week.
    if let Some(until) = known_until(classes) {
        // A student's classes change every semester, so nothing carries into the next one.
        let same_semester = calendar::semester_of(date).is_some()
            && calendar::semester_of(date) == calendar::semester_of(until);
        if date > until && same_semester && calendar::is_teaching_day(date) {
            if let Some(monday) = pattern_monday(classes, date) {
                for class in classes.iter().filter(|class| {
                    !class.repeat_weekly
                        && is_lesson(class)
                        && monday_of(class.date) == monday
                        && class.date.weekday() == date.weekday()
                }) {
                    let mut occurrence = class.clone();
                    occurrence.date = date;
                    out.push(Entry {
                        class: occurrence,
                        expected: true,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| a.class.start.cmp(&b.class.start));
    out
}

/// Whether `date` lies in a later semester than the last synced week.
fn new_semester(until: NaiveDate, date: NaiveDate) -> bool {
    calendar::semester_of(date).is_some() && calendar::semester_of(date) != calendar::semester_of(until)
}

/// Which month is on show and which day is picked.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ViewState {
    selected: NaiveDate,
    month: NaiveDate,
}

fn view_id() -> egui::Id {
    egui::Id::NULL.with("timetable_month_view")
}

fn load(ctx: &egui::Context, today: NaiveDate) -> ViewState {
    ctx.data(|data| data.get_temp::<ViewState>(view_id()))
        .unwrap_or(ViewState {
            selected: today,
            month: first_of_month(today),
        })
}

fn store(ctx: &egui::Context, state: ViewState) {
    ctx.data_mut(|data| data.insert_temp(view_id(), state));
}

fn first_of_month(date: NaiveDate) -> NaiveDate {
    date.with_day(1).unwrap_or(date)
}

fn shift_month(first: NaiveDate, by: i32) -> NaiveDate {
    let index = first.year() * 12 + first.month0() as i32 + by;
    NaiveDate::from_ymd_opt(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, 1).unwrap_or(first)
}

fn days_in_month(first: NaiveDate) -> u32 {
    (shift_month(first, 1) - first).num_days() as u32
}

/// "December 2026", for the page's subtitle.
pub fn month_title(ctx: &egui::Context, today: NaiveDate) -> String {
    load(ctx, today).month.format("%B %Y").to_string()
}

pub(super) fn tone_fill(tone: Tone) -> Option<Color32> {
    let dark = theme::is_dark();
    match tone {
        Tone::Plain => None,
        Tone::Holiday => Some(if dark {
            Color32::from_rgba_unmultiplied(70, 140, 230, 78)
        } else {
            Color32::from_rgba_unmultiplied(110, 180, 240, 100)
        }),
    }
}

const SIDE: f32 = 6.0;
const CELL_HEIGHT: f32 = 42.0;
const WEEKDAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

/// Draw the month view. Returns a synced class the student tapped, to open its details.
pub fn month_view(ui: &mut Ui, state: &mut AppState, classes: &[UiClass], today: NaiveDate) -> Option<UiClass> {
    let mut view = load(ui.ctx(), today);
    let ct_only = state.ct_only();
    let ct = super::ct_color(state);
    // Tests and exams: a dot in the CT colour, and rows under the day.
    let tests: Vec<UiClass> = state
        .timetable_tests()
        .map(|list| {
            list.tests
                .iter()
                .filter(|test| matches!(test.kind, ClassKind::CommonTest | ClassKind::Exam))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    // The ordinary classes leave out the tests the CT list names (they show as tests), and
    // vanish altogether while only the CT timetable is on.
    let lessons_on = |date: NaiveDate| -> Vec<Entry> {
        if ct_only {
            return Vec::new();
        }
        let mut entries = entries_for(classes, date, today);
        if let Some(list) = state.timetable_tests() {
            entries.retain(|entry| !listed_ct(&entry.class, list));
        }
        entries
    };
    let test_dates: HashSet<NaiveDate> = tests.iter().map(|test| test.date).collect();
    // Brightspace deadlines (a small square in the accent colour under the day), when switched on
    // in the Deadlines tab's menu; the filter there decides which ones show.
    let (deadline_items, deadline_hidden) = if state.deadlines_in_month() {
        crate::deadlines::tick(ui.ctx(), state.deadlines_url());
        (crate::deadlines::snapshot().items, state.deadlines_hidden().to_vec())
    } else {
        (std::sync::Arc::new(Vec::new()), Vec::new())
    };
    let deadline_days: HashSet<NaiveDate> = deadline_items
        .iter()
        .filter(|item| crate::deadlines::is_visible(item, &deadline_hidden))
        .map(crate::deadlines::Deadline::date)
        .collect();

    let width = ui.available_width().max(1.0);

    // --- month header ----------------------------------------------------------------------
    let (header, _) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::hover());
    let mid = header.center().y;
    ui.painter().text(
        Pos2::new(header.left() + SIDE, mid),
        Align2::LEFT_CENTER,
        view.month.format("%B %Y").to_string(),
        theme::font_bold(18.0),
        theme::text_strong(),
    );
    // Today and the two month arrows: small native glass buttons (36pt tall), not text and bare
    // chevrons.
    const CHIP: f32 = 36.0;
    let next_rect = Rect::from_center_size(Pos2::new(header.right() - CHIP / 2.0, mid), Vec2::splat(CHIP));
    let previous_rect =
        Rect::from_center_size(Pos2::new(header.right() - CHIP * 1.5 - 6.0, mid), Vec2::splat(CHIP));
    let today_rect = Rect::from_center_size(
        Pos2::new(previous_rect.left() - 8.0 - 39.0, mid),
        Vec2::new(78.0, CHIP),
    );
    let mut moved = false;
    for (rect, id, symbol, icon) in [
        (previous_rect, "month_previous", "chevron.left", Icon::Back),
        (next_rect, "month_next", "chevron.right", Icon::ChevronRight),
    ] {
        if widgets::glass_chip_at(ui, id, rect, "", symbol, Some(icon)) {
            view.month = shift_month(view.month, if id == "month_next" { 1 } else { -1 });
            moved = true;
        }
    }
    if widgets::glass_chip_at(ui, "month_today", today_rect, "Today", "", None) {
        view = ViewState {
            selected: today,
            month: first_of_month(today),
        };
        moved = true;
    }
    if moved {
        apprewrite_platform::haptic(apprewrite_platform::Haptic::Selection);
    }

    // --- the grid --------------------------------------------------------------------------
    let offset = view.month.weekday().num_days_from_sunday() as usize;
    let days = days_in_month(view.month) as usize;
    let rows = (offset + days).div_ceil(7);
    let weekday_row = 22.0;
    let card_height = 6.0 + weekday_row + rows as f32 * CELL_HEIGHT + 6.0;
    let (card, _) = ui.allocate_exact_size(Vec2::new(width, card_height), Sense::hover());
    ui.painter().rect_filled(card, CornerRadius::same(theme::RADIUS_CARD), theme::surface());
    ui.painter().rect_stroke(
        card,
        CornerRadius::same(theme::RADIUS_CARD),
        Stroke::new(1.0, theme::divider()),
        egui::StrokeKind::Inside,
    );
    let grid_left = card.left() + SIDE;
    let cell_width = (card.width() - 2.0 * SIDE) / 7.0;
    for (index, name) in WEEKDAYS.iter().enumerate() {
        ui.painter().text(
            Pos2::new(grid_left + cell_width * (index as f32 + 0.5), card.top() + 6.0 + weekday_row / 2.0),
            Align2::CENTER_CENTER,
            *name,
            theme::font_semi(11.0),
            theme::muted(),
        );
    }
    let grid_top = card.top() + 6.0 + weekday_row;
    let mut picked_day = None;
    for day_index in 0..days {
        let date = view.month + Duration::days(day_index as i64);
        let slot = offset + day_index;
        let (row, column) = (slot / 7, slot % 7);
        let cell = Rect::from_min_size(
            Pos2::new(grid_left + cell_width * column as f32, grid_top + CELL_HEIGHT * row as f32),
            Vec2::new(cell_width, CELL_HEIGHT),
        );
        if let Some(fill) = tone_fill(calendar::tone(date)) {
            ui.painter().rect_filled(cell.shrink(1.5), CornerRadius::same(8), fill);
        }
        let response = ui.interact(cell, ui.scope_id().with(("month_day", day_index)), Sense::click());
        if response.clicked() {
            picked_day = Some(date);
        }
        let center = Pos2::new(cell.center().x, cell.top() + 16.0);
        let is_today = date == today;
        let is_selected = date == view.selected;
        let has_test = test_dates.contains(&date);
        // A day with a CT or exam has its number in red (a red disc when it is today).
        if is_today {
            ui.painter()
                .circle_filled(center, 13.0, if has_test { ct } else { theme::primary() });
        } else if is_selected {
            ui.painter().circle_stroke(center, 12.5, Stroke::new(1.8, theme::primary()));
        }
        let weekend = matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun);
        let number_color = if is_today {
            theme::on_primary()
        } else if has_test {
            ct
        } else if weekend || calendar::public_holiday(date).is_some() {
            theme::muted()
        } else {
            theme::text_strong()
        };
        ui.painter().text(
            center,
            Align2::CENTER_CENTER,
            date.day().to_string(),
            if has_test { theme::font_bold(14.5) } else { theme::font_semi(14.5) },
            number_color,
        );
        // A dot under the number: solid for synced classes, a ring when they are only expected.
        let entries = lessons_on(date);
        if !entries.is_empty() {
            let at = Pos2::new(cell.center().x, cell.bottom() - 7.0);
            if entries.iter().all(|entry| entry.expected) {
                ui.painter().circle_stroke(at, 2.4, Stroke::new(1.2, theme::primary()));
            } else {
                ui.painter().circle_filled(at, 2.6, theme::primary());
            }
        }
        if deadline_days.contains(&date) {
            // Beside the class dot when there is one, else under the number.
            let x = if entries.is_empty() { cell.center().x } else { cell.center().x + 8.0 };
            let square = Rect::from_center_size(Pos2::new(x, cell.bottom() - 7.0), Vec2::splat(5.0));
            ui.painter().rect_filled(square, CornerRadius::same(1), theme::accent());
        }
    }
    if let Some(date) = picked_day {
        if date != view.selected {
            apprewrite_platform::haptic(apprewrite_platform::Haptic::Selection);
        }
        view.selected = date;
    }
    store(ui.ctx(), view);

    // --- legend ----------------------------------------------------------------------------
    ui.add_space(8.0);
    legend(
        ui,
        width,
        ct,
        &[
            (Mark::Swatch(tone_fill(Tone::Holiday).unwrap_or(theme::divider())), "Holiday/Break"),
            (Mark::Dot, "Class(es)"),
            (Mark::Ring, "Expected"),
            (Mark::Red, "CT/Exam"),
        ],
    );
    if !deadline_days.is_empty() {
        ui.add_space(2.0);
        legend(ui, width, ct, &[(Mark::Square, "Brightspace deadline")]);
    }
    ui.add_space(12.0);

    // --- the selected day ------------------------------------------------------------------
    let date = view.selected;
    ui.label(
        egui::RichText::new(date.format("%a, %d %b %Y").to_string())
            .font(theme::font_bold(18.0))
            .color(theme::text_strong()),
    );
    let note = calendar::note(date);
    if let Some(text) = &note {
        ui.label(egui::RichText::new(text).font(theme::font_semi(14.0)).color(theme::muted()));
    }
    ui.add_space(8.0);

    let entries = lessons_on(date);
    let mut day_tests: Vec<&UiClass> = tests.iter().filter(|test| test.date == date).collect();
    day_tests.sort_by(|a, b| a.start.cmp(&b.start));
    let mut picked = None;
    let day_deadlines: Vec<&crate::deadlines::Deadline> = deadline_items
        .iter()
        .filter(|item| item.date() == date && crate::deadlines::is_visible(item, &deadline_hidden))
        .collect();
    if entries.is_empty() && day_tests.is_empty() && day_deadlines.is_empty() {
        let message = match (&note, known_until(classes)) {
            _ if ct_only => "CT Timetable is on: no common test this day.".to_owned(),
            (Some(note), _) => format!("{note}. No classes."),
            (None, Some(until)) if date > until && new_semester(until, date) => {
                "A new semester: your classes show up once the school publishes them.".to_owned()
            }
            (None, Some(until)) if date > until => {
                "No classes to show yet. The school syncs about two weeks ahead.".to_owned()
            }
            _ => "No classes.".to_owned(),
        };
        widgets::empty(ui, &message);
    } else {
        for entry in &entries {
            if class_row(ui, width, ct, &entry.class, entry.expected, None) && !entry.expected {
                picked = Some(entry.class.clone());
            }
            ui.add_space(6.0);
        }
        for test in day_tests {
            class_row(ui, width, ct, test, false, test.kind.tag());
            ui.add_space(8.0);
        }
        for item in &day_deadlines {
            super::deadlines::row(ui, width, item, today);
            ui.add_space(6.0);
        }
        if entries.iter().any(|entry| entry.expected) {
            ui.label(
                egui::RichText::new("Expected classes repeat your latest synced week. The school may change them.")
                    .font(theme::font_body(12.5))
                    .color(theme::muted()),
            );
        }
    }
    picked
}

/// What a legend entry shows beside its words.
enum Mark {
    Swatch(Color32),
    Dot,
    Ring,
    Red,
    Square,
}

/// The legend: laid out by hand so it wraps inside `width` and never makes the page wider.
fn legend(ui: &mut Ui, width: f32, ct: Color32, items: &[(Mark, &str)]) {
    let font = theme::font_body(12.0);
    let galleys: Vec<_> = items
        .iter()
        .map(|(_, text)| ui.painter().layout_no_wrap((*text).to_owned(), font.clone(), theme::muted()))
        .collect();
    let (mark_width, gap, spacing, line) = (14.0, 5.0, 14.0, 20.0);
    let mut positions = Vec::with_capacity(items.len());
    let (mut x, mut row) = (0.0_f32, 0_usize);
    for galley in &galleys {
        let item = mark_width + gap + galley.size().x;
        if x > 0.0 && x + item > width {
            x = 0.0;
            row += 1;
        }
        positions.push((x, row));
        x += item + spacing;
    }
    let rows = row + 1;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, rows as f32 * line), Sense::hover());
    let painter = ui.painter();
    for (((mark, _), galley), (x, row)) in items.iter().zip(galleys).zip(positions) {
        let y = rect.top() + row as f32 * line + line / 2.0;
        let mark_center = Pos2::new(rect.left() + x + mark_width / 2.0, y);
        match mark {
            Mark::Swatch(fill) => {
                painter.rect_filled(Rect::from_center_size(mark_center, Vec2::splat(12.0)), CornerRadius::same(3), *fill);
            }
            Mark::Dot => {
                painter.circle_filled(mark_center, 3.2, theme::primary());
            }
            Mark::Ring => {
                painter.circle_stroke(mark_center, 3.0, Stroke::new(1.3, theme::primary()));
            }
            Mark::Red => {
                painter.text(mark_center, Align2::CENTER_CENTER, "12", theme::font_bold(11.5), ct);
            }
            Mark::Square => {
                painter.rect_filled(Rect::from_center_size(mark_center, Vec2::splat(6.0)), CornerRadius::same(1), theme::accent());
            }
        }
        painter.galley(
            Pos2::new(rect.left() + x + mark_width + gap, y - galley.size().y / 2.0),
            galley,
            theme::muted(),
        );
    }
}

/// One class under the grid. Returns whether it was tapped.
fn class_row(ui: &mut Ui, width: f32, ct: Color32, class: &UiClass, expected: bool, tag: Option<&'static str>) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, 62.0),
        if expected { Sense::hover() } else { Sense::click() },
    );
    let pressed = response.is_pointer_button_down_on();
    let test = tag.is_some() && !expected;
    let fill = if pressed { theme::primary_tint() } else { theme::surface_alt() };
    ui.painter().rect_filled(rect, CornerRadius::same(theme::RADIUS_CARD), fill);
    if test {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(theme::RADIUS_CARD),
            ct.gamma_multiply(0.10),
        );
    }
    let outline = if test { ct.gamma_multiply(0.55) } else { theme::divider() };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(theme::RADIUS_CARD),
        Stroke::new(1.0, outline),
        egui::StrokeKind::Inside,
    );
    // A CT or exam (the rows that come with a badge) is red, like its day number in the grid.
    let bar = if test {
        ct
    } else if matches!(class.kind, ClassKind::CommonTest | ClassKind::Exam) {
        widgets::class_color(class.kind)
    } else {
        timetable_bar_colors(class_color_slot(class)).0
    };
    let bar = if expected { bar.gamma_multiply(0.55) } else { bar };
    let strip = Rect::from_min_size(rect.min + Vec2::new(10.0, 11.0), Vec2::new(4.0, rect.height() - 22.0));
    ui.painter().rect_filled(strip, CornerRadius::same(3), bar);
    let text_left = rect.left() + 24.0;
    let time = if class.end.trim().is_empty() {
        class.start.clone()
    } else {
        format!("{} – {}", class.start, class.end)
    };
    let strong = if expected { theme::muted() } else { theme::text_strong() };
    ui.painter().text(
        Pos2::new(text_left, rect.top() + 14.0),
        Align2::LEFT_CENTER,
        time,
        theme::font_semi(12.0),
        theme::muted(),
    );
    ui.painter().text(
        Pos2::new(text_left, rect.top() + 31.0),
        Align2::LEFT_CENTER,
        class.subject.trim(),
        theme::font_bold(14.5),
        strong,
    );
    if !class.location.trim().is_empty() {
        ui.painter().text(
            Pos2::new(text_left, rect.top() + 49.0),
            Align2::LEFT_CENTER,
            class.location.trim(),
            theme::font_body(12.0),
            theme::muted(),
        );
    }
    let badge = if expected { Some("Expected") } else { tag };
    if let Some(text) = badge {
        let (ink, back) = if test {
            (ct, ct.gamma_multiply(0.18))
        } else {
            (theme::muted(), theme::primary_tint())
        };
        let galley = ui.painter().layout_no_wrap(text.to_owned(), theme::font_semi(10.5), ink);
        let size = galley.size() + Vec2::new(14.0, 6.0);
        let pill = Rect::from_min_size(Pos2::new(rect.right() - 14.0 - size.x, rect.top() + 10.0), size);
        ui.painter().rect_filled(pill, CornerRadius::same(theme::RADIUS_PILL), back);
        ui.painter().galley(pill.center() - galley.size() / 2.0, galley, ink);
    }
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use apprewrite_api::model::ClassKind;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn class(date: NaiveDate, start: &str, subject: &str) -> UiClass {
        UiClass {
            key: format!("{subject}-{date}-{start}"),
            date,
            subject: subject.to_owned(),
            location: "Blk 8 #06-04".to_owned(),
            start: start.to_owned(),
            end: "16:00".to_owned(),
            kind: ClassKind::Ipl,
            seat: String::new(),
            module_id: subject.to_owned(),
            repeat_weekly: false,
        }
    }

    /// The Mon 14 Dec and Mon 21 Dec weeks of 2026: a class on Mon and one on Thu of week one.
    fn synced() -> Vec<UiClass> {
        vec![
            class(date(2026, 12, 14), "09:00", "IMP"),
            class(date(2026, 12, 17), "14:00", "AC"),
        ]
    }

    #[test]
    fn synced_days_show_their_own_classes_and_nothing_is_expected() {
        let today = date(2026, 12, 16);
        let entries = entries_for(&synced(), date(2026, 12, 17), today);
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].expected);
        assert!(entries_for(&synced(), date(2026, 12, 15), today).is_empty());
    }

    #[test]
    fn a_teaching_day_after_the_synced_weeks_repeats_the_latest_week() {
        let today = date(2026, 12, 16);
        // Mon 4 Jan 2027 is a teaching day after the break; the latest synced week had IMP on Monday.
        let entries = entries_for(&synced(), date(2027, 1, 4), today);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].expected);
        assert_eq!(entries[0].class.subject, "IMP");
        assert_eq!(entries[0].class.date, date(2027, 1, 4));
        // The Thursday class repeats on Thursday.
        let thursday = entries_for(&synced(), date(2027, 1, 7), today);
        assert_eq!(thursday[0].class.subject, "AC");
    }

    #[test]
    fn no_class_is_expected_in_the_break_on_a_holiday_in_exam_weeks_or_on_a_weekend() {
        let today = date(2026, 12, 16);
        for day in [
            date(2026, 12, 22), // semester break
            date(2027, 2, 16),  // study and exam weeks
            date(2027, 1, 9),   // Saturday
            date(2027, 1, 1),   // New Year's Day (also in the break)
        ] {
            assert!(entries_for(&synced(), day, today).is_empty(), "{day}");
        }
        // A public holiday inside a teaching week.
        let november = vec![class(date(2026, 11, 2), "09:00", "IMP")];
        assert!(entries_for(&november, date(2027, 2, 8), date(2026, 11, 3)).is_empty());
    }

    #[test]
    fn nothing_is_expected_in_the_next_semester() {
        let today = date(2026, 12, 16);
        // The April 2027 semester starts on 19 Apr; the classes of the October semester do not
        // carry over, so nothing is expected there, nor in the weeks after.
        for day in [date(2027, 4, 19), date(2027, 5, 12), date(2027, 7, 5)] {
            assert!(entries_for(&synced(), day, today).is_empty(), "{day}");
        }
        assert!(new_semester(date(2026, 12, 20), date(2027, 4, 19)));
        assert!(!new_semester(date(2026, 12, 20), date(2027, 1, 11)));
        // The last teaching day of the same semester still repeats.
        let thursday = entries_for(&synced(), date(2027, 2, 11), today);
        assert_eq!(thursday.len(), 1);
        assert!(thursday[0].expected);
    }

    #[test]
    fn alternate_week_timetables_keep_their_rhythm() {
        // Week of 14 Dec has IMP on Monday, week of 7 Dec has AC on Monday.
        let classes = vec![
            class(date(2026, 12, 7), "09:00", "AC"),
            class(date(2026, 12, 14), "09:00", "IMP"),
        ];
        let today = date(2026, 12, 14);
        // 4 Jan is three weeks after 14 Dec (odd) and four weeks after 7 Dec (even): AC's week.
        let entries = entries_for(&classes, date(2027, 1, 4), today);
        assert_eq!(entries[0].class.subject, "AC");
        // 11 Jan is four weeks after 14 Dec (even): IMP's week.
        let entries = entries_for(&classes, date(2027, 1, 11), today);
        assert_eq!(entries[0].class.subject, "IMP");
    }

    #[test]
    fn a_break_week_in_the_sync_is_not_used_as_the_pattern() {
        // The week of 21 Dec is the semester break, so it cannot stand in for a teaching week.
        let mut classes = synced();
        classes.push(class(date(2026, 12, 22), "10:00", "BREAKCLASS"));
        let entries = entries_for(&classes, date(2027, 1, 11), date(2026, 12, 16));
        assert!(entries.iter().all(|entry| entry.class.subject != "BREAKCLASS"));
    }

    #[test]
    fn tests_never_become_expected_classes() {
        let mut classes = synced();
        let mut test = class(date(2026, 12, 18), "09:00", "AC CT");
        test.kind = ClassKind::CommonTest;
        classes.push(test);
        let entries = entries_for(&classes, date(2027, 1, 8), date(2026, 12, 16));
        assert!(entries.iter().all(|entry| entry.class.subject != "AC CT"));
    }

    #[test]
    fn the_students_own_weekly_class_comes_back_every_teaching_week() {
        let mut own = class(date(2026, 12, 16), "18:00", "Gym");
        own.repeat_weekly = true;
        let mut classes = synced();
        classes.push(own);
        let entries = entries_for(&classes, date(2027, 1, 6), date(2026, 12, 16));
        assert!(entries.iter().any(|entry| entry.class.subject == "Gym" && !entry.expected));
        // Not in the semester break.
        assert!(entries_for(&classes, date(2026, 12, 23), date(2026, 12, 16)).is_empty());
    }

    #[test]
    fn the_known_window_ends_on_the_sunday_of_the_last_synced_week() {
        assert_eq!(known_until(&synced()), Some(date(2026, 12, 20)));
        assert_eq!(known_until(&[]), None);
    }

    #[test]
    fn the_month_view_draws_without_panicking_in_every_state() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Dark, None);
        let today = date(2026, 12, 16);
        let classes = synced();
        for ct_only in [false, true] {
            let mut state = AppState::new(None);
            state.set_ct_only(ct_only);
            let mut shapes = 0;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(393.0, 852.0))),
                    ..Default::default()
                },
                |ui| {
                    assert!(month_view(ui, &mut state, &classes, today).is_none());
                    // Nothing may be wider than the phone, however the legend wraps.
                    assert!(ui.min_rect().width() <= 393.5, "{}", ui.min_rect().width());
                },
            );
            output.textures_delta.clear();
            shapes += output.shapes.len();
            assert!(shapes > 40, "the grid, the legend and the day were drawn: {shapes}");
        }
        // The month on show and the picked day are remembered between frames.
        assert_eq!(month_title(&ctx, today), "December 2026");
    }

    #[test]
    fn a_ct_row_is_red_and_an_ordinary_row_is_not() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Dark, None);
        let red = theme::danger();
        let class = class(date(2026, 12, 17), "16:00", "AC CIRCUITS");
        let has_red = |tag: Option<&'static str>, expected: bool| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(393.0, 200.0))),
                    ..Default::default()
                },
                |ui| {
                    class_row(ui, 340.0, red, &class, expected, tag);
                },
            );
            output.textures_delta.clear();
            output.shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::Shape::Rect(rect) if rect.fill == red)
            })
        };
        assert!(has_red(Some("CT"), false), "the accent strip of a CT is red");
        assert!(has_red(Some("Exam"), false), "so is an exam's");
        assert!(!has_red(None, false), "an ordinary class keeps its module colour");
        assert!(!has_red(Some("CT"), true), "a projected row is never a test");
    }

    #[test]
    fn month_arithmetic_wraps_years_and_counts_days() {
        assert_eq!(shift_month(date(2026, 12, 1), 1), date(2027, 1, 1));
        assert_eq!(shift_month(date(2027, 1, 1), -1), date(2026, 12, 1));
        assert_eq!(days_in_month(date(2026, 12, 1)), 31);
        assert_eq!(days_in_month(date(2028, 2, 1)), 29);
        assert_eq!(first_of_month(date(2026, 12, 16)), date(2026, 12, 1));
    }
}
