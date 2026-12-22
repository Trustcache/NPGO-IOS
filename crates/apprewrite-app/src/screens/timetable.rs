//! Timetable: one Monday–Friday week board with a 3-dot menu for the
//! student's custom classes and for exporting/importing a timetable.
//! Real data only; the board is always the week view.

use chrono::{Datelike, Duration, Local, NaiveDate, Timelike};
use egui::{
    Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::sheet::{self, Spec};
use crate::widgets::{self, HeaderAction};
use crate::kit;
use apprewrite_api::Screen;
use apprewrite_api::model::{UiClass, clock_minutes, location_parts};
use apprewrite_api::view::ClassDetailsState;
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

const DAY_LABELS: [&str; 5] = ["MON", "TUE", "WED", "THU", "FRI"];
const COLUMN_GAP: f32 = 2.0;
const WEEK_HOUR_HEIGHT: f32 = 56.0;
const WEEK_TIME_WIDTH: f32 = 36.0;
/// Words that do not contribute a letter to a subject acronym.
const CONNECTORS: [&str; 12] = [
    "&", "and", "of", "the", "for", "in", "to", "with", "a", "an", "on", "at",
];

/// The part of the page that stays put while the week or the CT & Exam list scrolls under it:
/// the title with its menu button and the Timetable / CT & Exam switch. Real glass controls
/// that never move never have to be swapped for look-alikes.
pub fn pinned(ui: &mut Ui, state: &mut AppState) {
    state.auto_load_timetable();
    state.auto_load_oal();
    // The CT list is needed in both views: it picks the tests out of the board (switch off) or is
    // the whole board (switch on).
    state.ensure_ct_list();

    let classes = state.home_classes();
    let today = Local::now().date_naive();
    let monday = shown_monday(state, &classes, today);
    let show_oal = state.show_oal();
    let ct_only = state.ct_only();
    let month = state.timetable_month();
    // The CT & Exam list has nothing to do with adding classes or views: its menu is only the
    // switch for the exams the school has not confirmed yet.
    let tests_open = state.timetable_tests_open();
    let deadlines_open = state.timetable_deadlines_open();
    let show_tentative = state.show_tentative_exams();
    // The Deadlines tab has its own menu: the filter, and a refresh.
    let deadline_entries = super::deadlines::menu_entries(state);
    let entries = if deadlines_open {
        Vec::new()
    } else if tests_open {
        tests_menu_entries(show_tentative)
    } else {
        menu_entries(show_oal, ct_only, month)
    };
    let items: Vec<widgets::MenuItem> = if deadlines_open {
        deadline_entries.iter().map(|(_, item)| *item).collect()
    } else {
        entries.iter().map(|(_, item)| *item).collect()
    };
    let subtitle = if deadlines_open {
        "Brightspace".to_owned()
    } else if month && !state.timetable_tests_open() {
        super::timetable_month::month_title(ui.ctx(), today)
    } else {
        week_range(monday)
    };
    let (action, pick) = widgets::header_menu(ui, "Timetable", &subtitle, false, &items);
    if action == HeaderAction::Back {
        state.back();
        return;
    }
    if deadlines_open {
        if let Some(entry) = pick.and_then(|index| deadline_entries.get(index)).map(|(entry, _)| *entry) {
            super::deadlines::apply(state, entry);
        }
    } else if let Some(entry) = pick.and_then(|index| entries.get(index)).map(|(entry, _)| *entry) {
        if entry == MenuEntry::Tentative {
            state.set_show_tentative_exams(!show_tentative);
        } else {
            menu_actions(state, entry, show_oal, ct_only, month);
        }
    }
    super::banner(ui, state);
    widgets::error_banner(ui, state.error_beside_offline_notice());
    if let Some(notice) = state.timetable_notice().map(str::to_owned) {
        widgets::notice(ui, &notice);
    }
    ui.add_space(12.0);

    // A top-level switch keeps CT & Exam one tap away instead of below the
    // whole week board.
    let tab = if deadlines_open { 2 } else { usize::from(state.timetable_tests_open()) };
    if let Some(index) = widgets::segmented(ui, &["Timetable", "CT & Exam", "Deadlines"], tab) {
        match index {
            2 => state.show_timetable_deadlines(),
            1 => state.show_timetable_tests(),
            _ => state.show_timetable_tab(),
        }
    }
    ui.add_space(12.0);

    // The days stay put above the week as it scrolls under them (the month view has its own).
    if !state.timetable_tests_open() && !state.timetable_deadlines_open() && !state.timetable_month() {
        let width = ui.available_width().max(1.0);
        let chip_width = ((width - WEEK_TIME_WIDTH - COLUMN_GAP * 4.0) / 5.0).max(1.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = COLUMN_GAP;
            // Narrowed by the row's leading gap so the chips line up with the board's five columns.
            ui.allocate_exact_size(
                Vec2::new((WEEK_TIME_WIDTH - COLUMN_GAP).max(0.0), 48.0),
                Sense::hover(),
            );
            for offset in 0..5 {
                let date = monday + Duration::days(offset);
                day_chip(ui, date, today, chip_width);
            }
        });
        ui.add_space(8.0);
    }
}

/// The scrolling part of the Timetable page (below the pinned header).
pub fn ui(ui: &mut Ui, state: &mut AppState) -> Option<Screen> {
    let classes = state.home_classes();
    let today = Local::now().date_naive();
    state.ensure_ct_list();
    let monday = shown_monday(state, &classes, today);
    super::offline_banner(ui, state);

    if state.timetable_deadlines_open() {
        super::deadlines::panel(ui, state);
    } else if state.timetable_tests_open() {
        tests_panel(ui, state);
    } else if state.timetable_month() {
        if let Some(class) = super::timetable_month::month_view(ui, state, &classes, today) {
            state.open_timetable_detail(class);
        }
    } else {
        let mut picked = None;
        // A holiday or a break in the week, one line each, above the board.
        let notes = crate::academic_calendar::week_notes(monday);
        if !notes.is_empty() {
            ui.label(
                egui::RichText::new(notes.join("   ·   "))
                    .font(theme::font_semi(13.0))
                    .color(theme::muted()),
            );
            ui.add_space(8.0);
        }
        if state.ct_only() {
            // The CT view: only the tests in the student's own CT list. The school's timetable
            // still lists ordinary classes in a CT week, and none of them are held, so none show.
            let show_tentative = state.show_tentative_exams();
            let rows = match state.timetable_tests() {
                Some(list) => {
                    let mut rows = ct_rows_in_week(list, monday);
                    rows.retain(|row| show_tentative || !is_tentative(row));
                    rows
                }
                None => Vec::new(),
            };
            let visible: Vec<&UiClass> = rows.iter().collect();
            let note = match state.timetable_tests() {
                Some(list) => ct_only_note(list, visible.len()),
                None if state.timetable_tests_loading() => {
                    "Looking up your CT list…".to_owned()
                }
                None => "Your CT list could not be loaded. Turn off “Show CT Timetable” in the menu to see your classes.".to_owned(),
            };
            if visible.is_empty() {
                widgets::empty(ui, &note);
            } else {
                week_board(ui, &visible, monday, &mut picked);
                ui.add_space(10.0);
                ui.label(egui::RichText::new(note).size(12.0).color(theme::muted()));
            }
        } else {
            // The normal timetable: the common tests the student's CT list names are left out
            // of it (they are on the board of the CT view instead). Until the list is known
            // nothing is left out, so a class is never hidden by a guess.
            let mut visible = week_classes(&classes, monday);
            if let Some(list) = state.timetable_tests() {
                visible.retain(|class| !listed_ct(class, list));
            }
            if classes.is_empty() {
                let hint = empty_message(state);
                widgets::empty(ui, &hint);
            } else if visible.is_empty() {
                widgets::empty(ui, "No classes Monday–Friday this week.");
            } else {
                week_board(ui, &visible, monday, &mut picked);
            }
        }
        if let Some(class) = picked {
            state.open_timetable_detail(class);
        }
    }

    add_modal(ui, state);
    export_modal(ui, state);
    import_modal(ui, state);
    detail_modal(ui, state);
    saved_list_modal(ui, state);
    saved_view_modal(ui, state);
    super::status(ui, state);
    None
}

/// Short subject code for the week tiles. An acronym of the significant
/// words, or the first four letters of a single-word subject.
pub fn short_code(subject: &str) -> String {
    let words: Vec<&str> = subject
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() {
        return "?".to_owned();
    }
    let significant: Vec<&str> = words
        .iter()
        .copied()
        .filter(|word| !is_connector(word))
        .collect();
    // A connector-only subject still gets a readable code from its first word.
    let word = significant.first().copied().unwrap_or(words[0]);
    if significant.len() <= 1 {
        return word.chars().flat_map(char::to_uppercase).take(4).collect();
    }
    significant
        .iter()
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .take(5)
        .collect()
}

fn is_connector(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    CONNECTORS.contains(&lower.as_str())
}

pub(super) fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

/// The displayed week's Monday. Weekdays show the current week. From Saturday
/// 00:00 the next academic week takes over, even if the old week's rows are
/// still cached. If the chosen week has no Monday–Friday classes, the week of
/// the earliest class from that Monday onward is shown instead.
fn week_anchor(classes: &[UiClass], today: NaiveDate) -> NaiveDate {
    let monday = monday_of(today);
    let weekend = today.weekday().num_days_from_monday() >= 5;
    let anchor = if weekend {
        monday + Duration::days(7)
    } else {
        monday
    };
    let week_end = anchor + Duration::days(5);
    if classes
        .iter()
        .any(|class| class.date >= anchor && class.date < week_end)
    {
        return anchor;
    }
    classes
        .iter()
        .map(|class| class.date)
        .filter(|date| *date >= anchor)
        .min()
        .map_or(anchor, monday_of)
}

fn week_classes(classes: &[UiClass], monday: NaiveDate) -> Vec<&UiClass> {
    let week_end = monday + Duration::days(5);
    classes
        .iter()
        .filter(|class| class.date >= monday && class.date < week_end)
        .collect()
}

/// Is this board row one of the student's common tests? Only the CT & Exam list decides: the
/// row must be the same occurrence (same day and start) of the same test, by key or by title.
/// A class with the same title at another time, or one the server merely tags as a CT, is not.
pub(super) fn listed_ct(class: &UiClass, list: &apprewrite_api::model::TimetableTests) -> bool {
    use apprewrite_api::model::ClassKind;
    list.tests.iter().any(|test| {
        test.kind == ClassKind::CommonTest
            && test.date == class.date
            && test.start.trim() == class.start.trim()
            && (test.key == class.key
                || test.subject.trim().eq_ignore_ascii_case(class.subject.trim()))
    })
}

/// The week on show. With the CT-only view on, and no common test in that week, it is the week
/// of the next one, so the tests are never hidden behind an empty week.
fn shown_monday(state: &AppState, classes: &[UiClass], today: NaiveDate) -> NaiveDate {
    let monday = week_anchor(classes, today);
    if !state.ct_only() {
        return monday;
    }
    match state.timetable_tests() {
        Some(list) => ct_week(list, monday),
        None => monday,
    }
}

/// `monday` when a common test falls in that week, else the Monday of the next week with one.
fn ct_week(list: &apprewrite_api::model::TimetableTests, monday: NaiveDate) -> NaiveDate {
    use apprewrite_api::model::ClassKind;
    if !ct_rows_in_week(list, monday).is_empty() {
        return monday;
    }
    list.tests
        .iter()
        .filter(|test| test.kind == ClassKind::CommonTest && test.date >= monday)
        .map(|test| test.date)
        .min()
        .map_or(monday, monday_of)
}

/// The common tests of the week (Monday to Friday) from the student's CT list, in time order.
/// Only the list decides what is a test: the server's own tag on a timetable row is not used.
fn ct_rows_in_week(list: &apprewrite_api::model::TimetableTests, monday: NaiveDate) -> Vec<UiClass> {
    use apprewrite_api::model::ClassKind;
    let week_end = monday + Duration::days(5);
    let mut rows: Vec<UiClass> = list
        .tests
        .iter()
        .filter(|test| {
            test.kind == ClassKind::CommonTest && test.date >= monday && test.date < week_end
        })
        .cloned()
        .collect();
    rows.sort_by(|a, b| (a.date, a.start.as_str()).cmp(&(b.date, b.start.as_str())));
    rows
}

/// The line under the CT view.
fn ct_only_note(list: &apprewrite_api::model::TimetableTests, shown: usize) -> String {
    use apprewrite_api::model::ClassKind;
    if shown > 0 {
        "Showing only your common tests. Turn off “Show CT Timetable” in the menu to see your classes."
            .to_owned()
    } else if list.tests.iter().any(|test| test.kind == ClassKind::CommonTest) {
        "None of your common tests is this week or later.".to_owned()
    } else {
        "Your CT list has no common tests yet.".to_owned()
    }
}

fn week_range(monday: NaiveDate) -> String {
    let friday = monday + Duration::days(4);
    if monday.month() == friday.month() {
        format!("{} – {}", monday.format("%-d"), friday.format("%-d %B %Y"))
    } else if monday.year() == friday.year() {
        format!("{} – {}", monday.format("%-d %B"), friday.format("%-d %B %Y"))
    } else {
        format!(
            "{} – {}",
            monday.format("%-d %B %Y"),
            friday.format("%-d %B %Y")
        )
    }
}

fn empty_message(state: &AppState) -> String {
    format!(
        "{} Use the menu (top right) to add a class.",
        super::empty_hint(&state.view().source, "classes")
    )
}

/// The ⋯ menu: the timetable actions, then the view switch on its own, then the two switches that
/// narrow the board (OAL classes and the CT timetable) together.
fn menu_entries(show_oal: bool, ct_only: bool, month: bool) -> Vec<(MenuEntry, widgets::MenuItem<'static>)> {
    // OAL classes are part of the ordinary timetable, so the entry is left out of the menu while
    // only the CT timetable is shown.
    let mut entries = vec![
        (MenuEntry::Add, widgets::MenuItem::action("Add class")),
        (MenuEntry::Export, widgets::MenuItem::action("Export timetable")),
        (MenuEntry::Share, widgets::MenuItem::action("Share as image")),
        (MenuEntry::Import, widgets::MenuItem::action("Import timetable")),
        (MenuEntry::Saved, widgets::MenuItem::action("Saved timetables")),
        // The view switch is a group of its own.
        (
            MenuEntry::Month,
            widgets::MenuItem {
                divider_before: true,
                ..widgets::MenuItem::action(if month { "Weekly View" } else { "Monthly View" })
            },
        ),
    ];
    // "Show OAL classes" and "Show CT Timetable" sit together in one group: the divider goes
    // before whichever of the two comes first.
    if !ct_only {
        entries.push((MenuEntry::Oal, widgets::MenuItem::toggle("Show OAL classes", show_oal)));
    }
    entries.push((
        MenuEntry::CtTimetable,
        widgets::MenuItem {
            divider_before: ct_only,
            ..widgets::MenuItem::toggle("Show CT Timetable", ct_only)
        },
    ));
    entries
}


/// The ⋯ menu of the CT & Exam tab: one switch, for tests and exams that are only pencilled in.
fn tests_menu_entries(show_tentative: bool) -> Vec<(MenuEntry, widgets::MenuItem<'static>)> {
    vec![(
        MenuEntry::Tentative,
        widgets::MenuItem {
            divider_before: false,
            ..widgets::MenuItem::toggle("Show Tentative Exams", show_tentative)
        },
    )]
}

/// A test or exam the school has only pencilled in: its seat is still 0.
pub(crate) fn is_tentative(row: &UiClass) -> bool {
    row.seat.trim() == "0"
}

/// The entries of the header menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuEntry {
    Tentative,
    Add,
    Export,
    Share,
    Import,
    Saved,
    Month,
    Oal,
    CtTimetable,
}

/// Apply the entry chosen in the header menu.
fn menu_actions(state: &mut AppState, entry: MenuEntry, show_oal: bool, ct_only: bool, month: bool) {
    match entry {
        MenuEntry::Add => state.open_add_modal(),
        MenuEntry::Export => state.open_export_modal(),
        MenuEntry::Share => share_week(state),
        MenuEntry::Import => state.open_import_modal(),
        MenuEntry::Saved => state.open_saved_list(),
        MenuEntry::Month => state.set_timetable_month(!month),
        MenuEntry::Oal => state.set_show_oal(!show_oal),
        MenuEntry::CtTimetable => state.set_ct_only(!ct_only),
        MenuEntry::Tentative => {}
    }
}

/// The week on show as JSON for the share sheet: Swift draws it as a picture. The days and
/// classes are exactly what the board shows (the CT view shows only the common tests).
pub(crate) fn share_json(state: &AppState, today: NaiveDate) -> String {
    let classes = state.home_classes();
    let monday = shown_monday(state, &classes, today);
    let rows: Vec<UiClass> = if state.ct_only() {
        match state.timetable_tests() {
            Some(list) => {
                let show_tentative = state.show_tentative_exams();
                let mut rows = ct_rows_in_week(list, monday);
                rows.retain(|row| show_tentative || !is_tentative(row));
                rows
            }
            None => Vec::new(),
        }
    } else {
        let mut visible: Vec<UiClass> = week_classes(&classes, monday).into_iter().cloned().collect();
        if let Some(list) = state.timetable_tests() {
            visible.retain(|class| !listed_ct(class, list));
        }
        visible
    };
    let days: Vec<serde_json::Value> = (0..5)
        .map(|offset| {
            let date = monday + Duration::days(offset);
            let mut day: Vec<&UiClass> = rows.iter().filter(|class| class.date == date).collect();
            day.sort_by_key(|class| clock_minutes(&class.start).unwrap_or(u32::MAX));
            let entries: Vec<serde_json::Value> = merge_week_classes(&day)
                .iter()
                .map(|class| {
                    serde_json::json!({
                        "s": class.start.trim(),
                        "e": class.end.trim(),
                        "n": class.subject.trim(),
                        "l": class.location.trim(),
                    })
                })
                .collect();
            serde_json::json!({
                "label": date.format("%a %-d").to_string(),
                "today": date == today,
                "classes": entries,
            })
        })
        .collect();
    serde_json::json!({
        "name": state.nickname(),
        "week": week_range(monday),
        "days": days,
    })
    .to_string()
}

/// Hand the week to the system share sheet as a picture.
fn share_week(state: &mut AppState) {
    let json = share_json(state, Local::now().date_naive());
    apprewrite_platform::share_timetable(&json);
}

fn day_chip(ui: &mut Ui, date: NaiveDate, today: NaiveDate, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::hover());
    let is_today = date == today;
    // Public holidays and breaks are blue, examination weeks yellow, as in the month view.
    let tint = super::timetable_month::tone_fill(crate::academic_calendar::tone(date));
    let fill = if is_today {
        theme::primary()
    } else {
        tint.unwrap_or(Color32::TRANSPARENT)
    };
    let foreground = if is_today {
        theme::text_on(theme::primary())
    } else {
        theme::text_strong()
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(theme::RADIUS_CONTROL), fill);
    let weekday = DAY_LABELS[date.weekday().num_days_from_monday() as usize];
    let painter = ui.painter().with_clip_rect(rect.shrink(1.0));
    let label = painter.layout_no_wrap(weekday.to_owned(), theme::font_semi(9.5), foreground);
    let number = painter.layout_no_wrap(date.day().to_string(), theme::font_bold(18.0), foreground);
    let total = label.size().y + 2.0 + number.size().y;
    let top = rect.center().y - total / 2.0;
    painter.galley(
        egui::pos2(rect.center().x - label.size().x / 2.0, top),
        label,
        foreground,
    );
    painter.galley(
        egui::pos2(
            rect.center().x - number.size().x / 2.0,
            top + total - number.size().y,
        ),
        number,
        foreground,
    );
}

/// CT & Exam tab content. Loading and failures stay inside a card; the Timetable tab is
/// unaffected. Once the list is there it is two drawers: the upcoming tests, always open, and
/// the past ones, shut until asked for.
fn tests_panel(ui: &mut Ui, state: &mut AppState) {
    if !state.timetable_tests_open() {
        return;
    }
    let mut retry = false;
    let ct = super::ct_color(state);
    let loading = state.timetable_tests_loading();
    let error = state.timetable_tests_error().map(str::to_owned);
    let has_rows = state
        .timetable_tests()
        .is_some_and(|tests| !tests.tests.is_empty());
    if loading || error.is_some() || !has_rows {
        widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if loading {
                ui.horizontal(|ui| {
                    crate::loaders::spinner(ui, 14.0, theme::primary());
                    ui.add_space(6.0);
                    widgets::caption(ui, "Loading CT & Exam schedules…");
                });
                return;
            }
            if let Some(error) = error {
                ui.add(
                    egui::Label::new(
                        RichText::new(error)
                            .font(theme::font_body(12.5))
                            .color(theme::danger()),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                if theme::small_button(ui, "Retry") {
                    retry = true;
                }
                return;
            }
            match state.timetable_tests() {
                None => widgets::caption(ui, "No CT or exam schedule loaded yet."),
                Some(tests) => {
                    widgets::body(ui, "No CT or exam classes yet.");
                    // Release notes stay inline and never split the unified list.
                    for note in tests.unreleased() {
                        ui.add_space(2.0);
                        widgets::caption(ui, note);
                    }
                }
            }
        });
    } else if let Some(tests) = state.timetable_tests() {
        let show_tentative = state.show_tentative_exams();
        let rows: Vec<UiClass> = tests
            .tests
            .iter()
            .filter(|row| show_tentative || !is_tentative(row))
            .cloned()
            .collect();
        tests_drawers(ui, &rows, ct);
        let hidden = tests.tests.len() - rows.len();
        if hidden > 0 {
            ui.add_space(6.0);
            widgets::caption(
                ui,
                &format!(
                    "{hidden} tentative {} hidden. Turn on “Show Tentative Exams” in the menu to see {}.",
                    if hidden == 1 { "exam is" } else { "exams are" },
                    if hidden == 1 { "it" } else { "them" },
                ),
            );
        }
        for note in tests.unreleased() {
            ui.add_space(6.0);
            widgets::caption(ui, note);
        }
    }
    if retry {
        state.retry_timetable_tests();
    }
}

/// Has this test finished? One still in progress has not.
fn test_finished(row: &UiClass, today: NaiveDate, now_minutes: u32) -> bool {
    row.date < today
        || (row.date == today
            && clock_minutes(&row.end)
                .or_else(|| clock_minutes(&row.start))
                .is_some_and(|end| end <= now_minutes))
}

/// The tests split into the ones still to come (soonest first) and the ones already done (most
/// recent first).
fn split_tests(
    rows: &[UiClass],
    today: NaiveDate,
    now_minutes: u32,
) -> (Vec<&UiClass>, Vec<&UiClass>) {
    let (mut past, mut upcoming): (Vec<&UiClass>, Vec<&UiClass>) = rows
        .iter()
        .partition(|row| test_finished(row, today, now_minutes));
    upcoming.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.start.cmp(&b.start)));
    past.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.start.cmp(&a.start)));
    (upcoming, past)
}

fn tests_drawers(ui: &mut Ui, rows: &[UiClass], ct: Color32) {
    let now = Local::now();
    let (upcoming, past) = split_tests(rows, now.date_naive(), now.hour() * 60 + now.minute());
    if !upcoming.is_empty() {
        // The highlight moves on when the test ends.
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(30));
    }

    // Upcoming: always open.
    drawer_header(ui, "Upcoming CTs and Exams", upcoming.len(), None);
    ui.add_space(6.0);
    widgets::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if upcoming.is_empty() {
            widgets::body(ui, "Nothing coming up.");
        }
        for (index, class) in upcoming.iter().enumerate() {
            if index > 0 {
                ui.add_space(14.0);
            }
            // The test coming up next is set in the student's CT colour, in line with the others.
            test_row(ui, class, (index == 0).then_some(ct));
        }
    });

    // Past: at the bottom, shut until opened.
    if past.is_empty() {
        return;
    }
    ui.add_space(18.0);
    let open_id = ui.make_persistent_id("past_tests_drawer_open");
    let mut open = ui.data(|data| data.get_temp::<bool>(open_id)).unwrap_or(false);
    if drawer_header(ui, "Past CTs and Exams", past.len(), Some(open)) {
        open = !open;
        ui.data_mut(|data| data.insert_temp(open_id, open));
        apprewrite_platform::haptic(apprewrite_platform::Haptic::Selection);
    }
    if open {
        ui.add_space(6.0);
        widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            for (index, class) in past.iter().enumerate() {
                if index > 0 {
                    ui.add_space(14.0);
                }
                test_row(ui, class, None);
            }
        });
    }
}

/// The title line of a drawer: its name, how many tests it holds and, for a drawer that can be
/// shut, a chevron showing whether it is open. Returns true when a shuttable one is tapped.
fn drawer_header(ui: &mut Ui, title: &str, count: usize, open: Option<bool>) -> bool {
    let sense = if open.is_some() { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), theme::TOUCH - 8.0), sense);
    let painter = ui.painter();
    let title = painter.layout_no_wrap(title.to_owned(), theme::font_bold(16.5), theme::text_strong());
    // The count is a small badge of its own, so it reads as "this many in here".
    let pill_fill = theme::primary_tint_deep();
    let count_text = painter.layout_no_wrap(
        count.to_string(),
        theme::font_bold(16.0),
        theme::text_on(pill_fill),
    );
    let title_pos = egui::pos2(rect.left() + 2.0, rect.center().y - title.size().y / 2.0);
    let pill_size = Vec2::new((count_text.size().x + 18.0).max(30.0), 28.0);
    let pill = Rect::from_min_size(
        egui::pos2(title_pos.x + title.size().x + 10.0, rect.center().y - pill_size.y / 2.0),
        pill_size,
    );
    painter.galley(title_pos, title, theme::text_strong());
    painter.rect_filled(pill, CornerRadius::same(theme::RADIUS_PILL), pill_fill);
    painter.galley(
        pill.center() - count_text.size() / 2.0,
        count_text,
        theme::text_on(pill_fill),
    );
    if let Some(open) = open {
        let symbol = if open { "chevron.down" } else { "chevron.right" };
        if let Some(texture) = widgets::sf_symbol(ui.ctx(), symbol, 15.0, widgets::SYMBOL_SEMIBOLD) {
            widgets::paint_symbol(
                ui.painter(),
                &texture,
                egui::pos2(rect.right() - 14.0, rect.center().y),
                theme::muted(),
            );
        }
    }
    open.is_some() && response.clicked()
}

/// The index of the test that comes next: the first one (by date and start) that has not
/// finished yet. One still in progress counts.
#[cfg(test)]
fn next_upcoming(rows: &[UiClass], today: NaiveDate, now_minutes: u32) -> Option<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| {
            row.date > today
                || (row.date == today
                    && clock_minutes(&row.end)
                        .or_else(|| clock_minutes(&row.start))
                        .is_none_or(|end| end > now_minutes))
        })
        .min_by(|(_, a), (_, b)| a.date.cmp(&b.date).then_with(|| a.start.cmp(&b.start)))
        .map(|(index, _)| index)
}

/// One test. `highlight` is the CT colour when this is the one coming next.
fn test_row(ui: &mut Ui, class: &UiClass, highlight: Option<Color32>) {
    // Title and tags share a line; a wrapped line must not grow to the touch-target height, or
    // the gaps between the title, the tags and the date open up.
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(&class.subject)
                        .font(theme::font_bold(16.5))
                        .color(highlight.unwrap_or_else(theme::text_strong)),
                )
                .wrap(),
            );
            // "NEXT" sits in front of the kind's own tag, so it reads "NEXT CT" / "NEXT Exam".
            if let Some(color) = highlight {
                widgets::pill(ui, "NEXT", color.gamma_multiply(0.16), color);
            }
            // CT and Exam keep their tag; IPL and OAL have none (ClassKind::tag returns None).
            if let Some(tag) = class.kind.tag() {
                let accent = highlight.unwrap_or_else(|| widgets::class_color(class.kind));
                widgets::pill(ui, tag, accent.gamma_multiply(0.16), accent);
            }
        });
    });
    // The place sits under the title.
    if !class.location.trim().is_empty() {
        ui.add_space(2.0);
        test_detail(ui, class.location.trim(), theme::muted(), theme::font_body(14.0));
    }
    let time = if class.end.trim().is_empty() {
        class.start.clone()
    } else {
        format!("{} – {}", class.start, class.end)
    };
    ui.add_space(3.0);
    // The date and time are what matter on this page, so they are large and bright.
    test_detail(
        ui,
        &format!("{} · {time}", class.date.format("%a %d %b %Y")),
        highlight.unwrap_or_else(theme::text_strong),
        theme::font_semi(16.0),
    );
    if !class.seat.trim().is_empty() {
        ui.add_space(1.0);
        test_detail(
            ui,
            &format!("Seat {}", class.seat.trim()),
            theme::text(),
            theme::font_body(15.5),
        );
    }
}

/// One line of CT / exam detail (date and time, venue and seat), wrapping when long.
fn test_detail(ui: &mut Ui, text: &str, color: Color32, font: egui::FontId) {
    ui.add(egui::Label::new(RichText::new(text).font(font).color(color)).wrap());
}

fn timeline_bounds(classes: &[&UiClass]) -> (u32, u32) {
    let mut start = 9 * 60;
    let mut end = 17 * 60;
    for class in classes {
        if let Some(minutes) = clock_minutes(&class.start) {
            start = start.min(minutes / 60 * 60);
        }
        if let Some(minutes) = clock_minutes(&class.end) {
            end = end.max(minutes.div_ceil(60) * 60);
        }
    }
    (start, end.max(start + 60))
}

fn class_rect(grid: Rect, class: &UiClass, start: u32, hour_height: f32) -> Rect {
    let class_start = clock_minutes(&class.start).unwrap_or(start);
    let class_end = clock_minutes(&class.end)
        .unwrap_or(class_start + 60)
        .max(class_start + 15);
    let top = grid.top() + (class_start.saturating_sub(start)) as f32 / 60.0 * hour_height + 2.0;
    let bottom = grid.top() + (class_end.saturating_sub(start)) as f32 / 60.0 * hour_height - 2.0;
    Rect::from_min_max(
        egui::pos2(grid.left() + 1.0, top),
        egui::pos2(grid.right() - 1.0, bottom.max(top + 28.0)),
    )
}

fn paint_hour_grid(ui: &Ui, rect: Rect, time_width: f32, start: u32, end: u32, hour_height: f32) {
    let painter = ui.painter();
    for hour in (start..=end).step_by(60) {
        let y = rect.top() + (hour - start) as f32 / 60.0 * hour_height;
        painter.line_segment(
            [
                egui::pos2(rect.left() + time_width, y),
                egui::pos2(rect.right(), y),
            ],
            Stroke::new(1.0, theme::divider()),
        );
        let value = hour / 60;
        let suffix = if value < 12 { "am" } else { "pm" };
        let twelve = if value % 12 == 0 { 12 } else { value % 12 };
        painter.text(
            egui::pos2(rect.left(), y - 6.0),
            egui::Align2::LEFT_CENTER,
            format!("{twelve}{suffix}"),
            theme::font_semi(12.0),
            theme::text(),
        );
    }
}

fn week_board(
    ui: &mut Ui,
    classes: &[&UiClass],
    monday: NaiveDate,
    selected: &mut Option<UiClass>,
) {
    let (start, end) = timeline_bounds(classes);
    let height = (end - start) as f32 / 60.0 * WEEK_HOUR_HEIGHT;
    let width = ui.available_width().max(1.0);
    let column_width = ((width - WEEK_TIME_WIDTH - COLUMN_GAP * 4.0) / 5.0).max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    paint_hour_grid(ui, rect, WEEK_TIME_WIDTH, start, end, WEEK_HOUR_HEIGHT);
    for offset in 0..5 {
        let date = monday + Duration::days(offset);
        let left = rect.left() + WEEK_TIME_WIDTH + offset as f32 * (column_width + COLUMN_GAP);
        let grid = Rect::from_min_size(
            egui::pos2(left, rect.top()),
            Vec2::new(column_width, height),
        );
        // Public holidays and breaks tint their whole column blue, examination weeks yellow.
        if let Some(tint) = super::timetable_month::tone_fill(crate::academic_calendar::tone(date)) {
            ui.painter()
                .rect_filled(grid, CornerRadius::same(theme::RADIUS_CONTROL), tint);
        }
        let mut day_classes: Vec<&UiClass> = classes
            .iter()
            .copied()
            .filter(|class| class.date == date)
            .collect();
        day_classes.sort_by_key(|class| clock_minutes(&class.start).unwrap_or(u32::MAX));
        for class in merge_week_classes(&day_classes) {
            let class_rect = class_rect(grid, &class, start, WEEK_HOUR_HEIGHT);
            if paint_week_class(ui, &class, class_rect) {
                *selected = Some(class);
            }
        }
    }
}

/// Merge same-day rows that touch or overlap into one continuous tile.
///
/// The server can return a long class as consecutive one-hour rows. Painting
/// each row separately leaves a rounded edge and a small gap at every hour, so
/// a 09:00–12:00 class looks like three cards. Only rows with the same subject,
/// location and kind are merged; different rooms or a CT/exam stay separate.
fn merge_week_classes(classes: &[&UiClass]) -> Vec<UiClass> {
    let mut merged: Vec<UiClass> = Vec::with_capacity(classes.len());
    for class in classes {
        let Some(previous) = merged.last_mut() else {
            merged.push((*class).clone());
            continue;
        };
        let previous_end = clock_minutes(&previous.end).unwrap_or(u32::MAX);
        let next_start = clock_minutes(&class.start).unwrap_or(u32::MIN);
        let same_block = !previous.subject.trim().is_empty()
            && previous
                .subject
                .trim()
                .eq_ignore_ascii_case(class.subject.trim())
            && previous
                .location
                .trim()
                .eq_ignore_ascii_case(class.location.trim())
            && previous.kind == class.kind;
        if same_block && next_start <= previous_end {
            if clock_minutes(&class.end).unwrap_or(0) > previous_end {
                previous.end.clone_from(&class.end);
            }
            continue;
        }
        merged.push((*class).clone());
    }
    merged
}

pub(super) fn class_color_slot(class: &UiClass) -> usize {
    // Colour is stable per module; a hand-added class has no module id, so its subject is the fallback key.
    let key = if class.module_id.trim().is_empty() {
        class.subject.trim()
    } else {
        class.module_id.trim()
    };
    let hash = key.bytes().fold(0_u32, |hash, byte| {
        hash.wrapping_mul(33).wrapping_add(u32::from(byte))
    });
    (hash % 6) as usize
}

/// Opaque bar fill and readable label for a module color slot in the active theme.
pub fn timetable_bar_colors(slot: usize) -> (Color32, Color32) {
    let accent = match slot {
        0 => theme::primary(),
        1 => theme::info(),
        2 => theme::primary_deep(),
        3 => theme::success(),
        4 => theme::warning(),
        _ => theme::danger(),
    };
    // Keep fills opaque so the hour grid never shows through a lesson.
    let factor = if theme::is_dark() { 0.55 } else { 0.8 };
    let scaled = accent.gamma_multiply(factor);
    let fill = Color32::from_rgb(scaled.r(), scaled.g(), scaled.b());
    (fill, theme::text_on(fill))
}

fn class_interaction(ui: &Ui, rect: Rect, class: &UiClass) -> egui::Response {
    ui.interact(
        rect,
        ui.scope_id().with(("timetable-class", &class.key)),
        Sense::click(),
    )
}

/// Display casing for the week tile's two location lines. `location_parts`
/// owns the parsing; this only matches the design's `Blk 37` / `#04-02` style.
fn week_location_parts(location: &str) -> Option<(String, String)> {
    location_parts(location).map(|(block, unit)| {
        let block = match block.strip_prefix("BLK ") {
            Some(digits) => format!("Blk {digits}"),
            None => block,
        };
        let unit = match unit.strip_prefix("# ") {
            Some(rest) => format!("#{rest}"),
            None => unit,
        };
        (block, unit)
    })
}

fn paint_week_class(ui: &Ui, class: &UiClass, rect: Rect) -> bool {
    let response = class_interaction(ui, rect, class);
    let (fill, foreground) = timetable_bar_colors(class_color_slot(class));
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.5, theme::accent()),
            StrokeKind::Inside,
        );
    }
    let inner = rect.shrink2(Vec2::new(5.0, 5.0));
    let painter = ui.painter_at(inner);
    let secondary = foreground;
    let code_width = inner.width();
    let code = widgets::single_line(
        &painter,
        short_code(&class.subject),
        theme::font_bold(11.5),
        foreground,
        code_width,
    );
    painter.galley(inner.left_top(), code.clone(), foreground);
    let mut top = inner.top() + code.size().y;
    if let Some((block, unit)) = week_location_parts(&class.location) {
        for text in [block, unit] {
            if top + 11.0 > inner.bottom() {
                break;
            }
            let galley = widgets::single_line(
                &painter,
                text,
                theme::font_body(9.5),
                secondary,
                inner.width(),
            );
            painter.galley(egui::pos2(inner.left(), top), galley.clone(), secondary);
            top += galley.size().y;
        }
    } else if !class.location.trim().is_empty() && top + 11.0 <= inner.bottom() {
        let location = widgets::single_line(
            &painter,
            class.location.trim(),
            theme::font_body(9.5),
            secondary,
            inner.width(),
        );
        painter.galley(egui::pos2(inner.left(), top), location, secondary);
    }
    response
        .on_hover_text(format!(
            "{} · {}–{} · {}",
            class.subject, class.start, class.end, class.location
        ))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Height of the import/export editors. Fixed so a pasted timetable scrolls
/// inside the box instead of pushing the buttons off the screen.
const MODAL_IMPORT_HEIGHT: f32 = 200.0;
const MODAL_EXPORT_HEIGHT: f32 = 240.0;

/// An editor in a fixed-height scroll box. Drags that start on it belong to the editor, never
/// to the sheet around it.
fn fixed_scroll_editor(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
    let width = ui.available_width().max(1.0);
    let rect = ui
        .allocate_ui_with_layout(
            Vec2::new(width, height),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(width);
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, add);
            },
        )
        .response
        .rect;
    crate::sheet::no_drag(ui, rect);
}

fn sheet_error(ui: &mut Ui, text: &str) {
    if text.is_empty() {
        return;
    }
    ui.add_space(10.0);
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(theme::font_body(15.0))
                .color(theme::danger()),
        )
        .wrap(),
    );
}

fn sheet_note(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(theme::font_body(15.0))
                .color(theme::muted()),
        )
        .wrap(),
    );
}

const WEEKDAYS: [&str; 5] = ["Mon", "Tue", "Wed", "Thu", "Fri"];

fn add_modal(ui: &mut Ui, state: &mut AppState) {
    // On iPhone this is a real iOS sheet (see `native_sheets`), not drawn here.
    if apprewrite_platform::HAS_NATIVE_NAV {
        return;
    }
    let ctx = ui.ctx().clone();
    if !state.add_open() {
        sheet::reset(&ctx, "add-class");
        return;
    }
    if state.add_form().weekday.is_none() {
        state.add_form_mut().weekday = Some(0);
    }
    let mut submit = false;
    let out = sheet::show(
        &ctx,
        Spec {
            id: "add-class",
            title: "Add class",
            left: Some("Cancel"),
            right: Some("Add"),
            medium: 0.62,
            right_closes: false,
        },
        |ui| {
            let before = state.add_form().clone();
            kit::section_title(ui, "Class");
            kit::group(ui, |ui| {
                kit::field_row(
                    ui,
                    "Subject",
                    &mut state.add_form_mut().subject,
                    "Industrial Automation",
                    0,
                );
            });
            kit::section_title(ui, "Weekday");
            let day = usize::from(state.add_form().weekday.unwrap_or(0)).min(4);
            if let Some(pick) = widgets::segmented(ui, &WEEKDAYS, day) {
                state.add_form_mut().weekday = Some(pick as u8);
            }
            ui.add_space(2.0);
            sheet_note(ui, "The class repeats every week.");
            kit::section_title(ui, "Time");
            kit::group(ui, |ui| {
                kit::field_row(ui, "Starts", &mut state.add_form_mut().start, "09:00", 5);
                kit::separator(ui, 0.0);
                kit::field_row(ui, "Ends", &mut state.add_form_mut().end, "10:00", 5);
            });
            kit::section_title(ui, "Location");
            kit::group(ui, |ui| {
                kit::field_row(ui, "Block", &mut state.add_form_mut().blk, "Blk 37", 3);
                kit::separator(ui, 0.0);
                kit::field_row(ui, "Unit", &mut state.add_form_mut().unit, "04-02", 5);
            });
            sheet_error(ui, state.add_error());
            // Any edit invalidates the previous inline error; the next submit validates again.
            if state.add_form() != &before {
                state.clear_add_error();
            }
        },
    );
    if out.right {
        // Surrender the active text edit so the keyboard hides.
        ctx.memory_mut(|memory| memory.stop_text_input());
        submit = true;
    }
    if submit {
        let _ = state.add_custom_class();
    }
    if out.closed {
        state.dismiss_overlay();
    }
}

fn export_modal(ui: &mut Ui, state: &mut AppState) {
    // On iPhone this is a real iOS sheet (see `native_sheets`), not drawn here.
    if apprewrite_platform::HAS_NATIVE_NAV {
        return;
    }
    let ctx = ui.ctx().clone();
    if !state.export_open() {
        sheet::reset(&ctx, "export-timetable");
        return;
    }
    let json = state.export_timetable_json();
    let copied_id = egui::Id::unique("timetable_export_copied_until");
    let now = ui.input(|input| input.time);
    let copied_until = ctx.data(|data| data.get_temp::<f64>(copied_id).unwrap_or(0.0));
    let copied_now = now < copied_until;
    let out = sheet::show(
        &ctx,
        Spec {
            id: "export-timetable",
            title: "Export timetable",
            left: Some("Close"),
            right: Some(if copied_now { "Copied" } else { "Copy" }),
            medium: 0.72,
            right_closes: false,
        },
        |ui| {
            sheet_note(
                ui,
                "Share this JSON. It contains this week's timetable entries only.",
            );
            ui.add_space(10.0);
            kit::group(ui, |ui| {
                ui.add_space(12.0);
                let mut text: &str = json.as_str();
                fixed_scroll_editor(ui, MODAL_EXPORT_HEIGHT, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .desired_width(f32::INFINITY)
                            .desired_rows(10)
                            .frame(egui::Frame::NONE)
                            .code_editor(),
                    );
                });
                ui.add_space(12.0);
            });
        },
    );
    if out.right {
        ctx.memory_mut(|memory| memory.stop_text_input());
        // eframe's copy command is not bridged to the Android clipboard; the platform call is.
        // Keep the ctx path as the desktop fallback.
        if apprewrite_platform::copy_to_clipboard(&json).is_err() {
            ctx.copy_text(json.clone());
        }
        ctx.data_mut(|data| data.insert_temp(copied_id, now + 2.5));
        ctx.request_repaint_after(std::time::Duration::from_millis(2600));
        state.note_timetable_copied();
    }
    if out.closed {
        state.dismiss_overlay();
    }
}

fn import_modal(ui: &mut Ui, state: &mut AppState) {
    // On iPhone this is a real iOS sheet (see `native_sheets`), not drawn here.
    if apprewrite_platform::HAS_NATIVE_NAV {
        return;
    }
    let ctx = ui.ctx().clone();
    if !state.import_open() {
        sheet::reset(&ctx, "import-timetable");
        return;
    }
    let out = sheet::show(
        &ctx,
        Spec {
            id: "import-timetable",
            title: "Import timetable",
            left: Some("Cancel"),
            right: Some("Import"),
            medium: 0.72,
            right_closes: false,
        },
        |ui| {
            sheet_note(
                ui,
                "Paste an exported NPGo timetable or a JSON array of classes. It is saved \
                 under the owner's name in Saved timetables.",
            );
            ui.add_space(10.0);
            kit::group(ui, |ui| {
                ui.add_space(12.0);
                fixed_scroll_editor(ui, MODAL_IMPORT_HEIGHT, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(state.import_text_mut())
                            .desired_width(f32::INFINITY)
                            .desired_rows(8)
                            .frame(egui::Frame::NONE)
                            .hint_text("{ \"format\": \"npgo.timetable\", … }")
                            .code_editor(),
                    );
                });
                ui.add_space(12.0);
            });
            sheet_error(ui, state.import_error());
        },
    );
    if out.right {
        ctx.memory_mut(|memory| memory.stop_text_input());
        let _ = state.import_timetable_from_text();
    }
    if out.closed {
        state.dismiss_overlay();
    }
}

pub(super) fn detail_modal(ui: &mut Ui, state: &mut AppState) {
    // On iPhone this is a real iOS sheet (see `native_sheets`), not drawn here.
    if apprewrite_platform::HAS_NATIVE_NAV {
        return;
    }
    let ctx = ui.ctx().clone();
    let Some(class) = state.selected_class().cloned() else {
        sheet::reset(&ctx, "class-details");
        return;
    };
    // A custom class has no server-side teacher list, so it has no cache entry and the section stays absent.
    let teacher_state = state.class_details(&class.key).cloned();
    let can_delete = state.can_delete_custom(&class.key);
    let mut delete = false;
    let mut copied_email = None;
    let mut open_map = false;
    let out = sheet::show(
        &ctx,
        Spec {
            id: "class-details",
            title: "Class",
            left: None,
            right: Some("Done"),
            medium: 0.62,
            right_closes: true,
        },
        |ui| {
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    RichText::new(&class.subject)
                        .font(theme::font_bold(26.0))
                        .color(theme::text_strong()),
                )
                .wrap(),
            );
            // IPL and OAL kinds have no tag, so no pill is rendered for them.
            if let Some(tag) = class.kind.tag() {
                ui.add_space(8.0);
                widgets::pill(
                    ui,
                    tag,
                    widgets::class_color(class.kind).gamma_multiply(0.16),
                    widgets::class_color(class.kind),
                );
            }
            kit::section_title(ui, "When");
            kit::group(ui, |ui| {
                let day = apprewrite_api::model::weekday_name(class.date);
                if class.repeat_weekly {
                    kit::row(
                        ui,
                        &kit::Row {
                            glyph: None,
                            title: "Repeats",
                            subtitle: "",
                            trailing: kit::Trailing::Value(&format!("Every {day}")),
                        },
                    );
                } else {
                    kit::row(
                        ui,
                        &kit::Row {
                            glyph: None,
                            title: "Date",
                            subtitle: &class.date.format("%A, %d %B %Y").to_string(),
                            trailing: kit::Trailing::None,
                        },
                    );
                }
                kit::separator(ui, 0.0);
                kit::row(
                    ui,
                    &kit::Row {
                        glyph: None,
                        title: "Time",
                        subtitle: "",
                        trailing: kit::Trailing::Value(&format!("{} – {}", class.start, class.end)),
                    },
                );
            });
            kit::section_title(ui, "Where");
            kit::group(ui, |ui| {
                let location = kit::row(
                    ui,
                    &kit::Row {
                        glyph: None,
                        title: "Location",
                        subtitle: "",
                        trailing: kit::Trailing::Value(if class.location.trim().is_empty() {
                            "—"
                        } else {
                            &class.location
                        }),
                    },
                );
                // Tapping the place opens the Campus Map with the walk there.
                if location.clicked()
                    && !class.location.trim().is_empty()
                    && apprewrite_platform::HAS_NATIVE_NAV
                {
                    open_map = true;
                }
                if !class.seat.is_empty() {
                    kit::separator(ui, 0.0);
                    kit::row(
                        ui,
                        &kit::Row {
                            glyph: None,
                            title: "Seat",
                            subtitle: "",
                            trailing: kit::Trailing::Value(&class.seat),
                        },
                    );
                }
                if !class.module_id.is_empty() {
                    kit::separator(ui, 0.0);
                    kit::row(
                        ui,
                        &kit::Row {
                            glyph: None,
                            title: "Module",
                            subtitle: "",
                            trailing: kit::Trailing::Value(&class.module_id),
                        },
                    );
                }
            });
            if teacher_state.is_some() {
                kit::section_title(ui, "Teachers");
                kit::group(ui, |ui| {
                    ui.add_space(8.0);
                    teacher_section(ui, teacher_state.as_ref(), &mut copied_email);
                    ui.add_space(8.0);
                });
            }
            if can_delete {
                ui.add_space(20.0);
                kit::group(ui, |ui| {
                    if kit::action_row(ui, "Delete class", theme::danger()).clicked() {
                        delete = true;
                    }
                });
            }
        },
    );
    if copied_email.is_some() {
        state.note_teacher_email_copied();
    }
    if open_map {
        crate::native_settings::set_map_destination(&class.location);
        state.dismiss_overlay();
        state.navigate(Screen::Map);
    } else if delete {
        state.delete_custom_class(&class.key);
    } else if out.closed {
        state.dismiss_overlay();
    }
}

/// Teacher rows directly under the course title. Pending and failed lookups
/// stay quiet and inline; the date/time/location/delete sections below are
/// always rendered.
fn teacher_section(
    ui: &mut Ui,
    state: Option<&ClassDetailsState>,
    copied_email: &mut Option<String>,
) {
    let Some(state) = state else {
        return;
    };
    ui.add_space(6.0);
    match state {
        ClassDetailsState::Pending => {
            ui.horizontal(|ui| {
                crate::loaders::spinner(ui, 14.0, theme::primary());
                ui.add_space(6.0);
                widgets::caption(ui, "Loading teacher details…");
            });
        }
        ClassDetailsState::Unavailable => {
            widgets::caption(ui, "Teacher details unavailable");
        }
        ClassDetailsState::Loaded(teachers) if teachers.is_empty() => {
            widgets::caption(ui, "No teacher listed for this class");
        }
        ClassDetailsState::Loaded(teachers) => {
            for (index, teacher) in teachers.iter().enumerate() {
                if index > 0 {
                    ui.add_space(4.0);
                }
                // Keep the name/email block and its copy action on one row so several
                // teachers stay visible without scrolling.
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        if !teacher.name.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&teacher.name)
                                        .font(theme::font_semi(13.0))
                                        .color(theme::text_strong()),
                                )
                                .wrap(),
                            );
                        }
                        if !teacher.email.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&teacher.email)
                                        .font(theme::font_body(12.0))
                                        .color(theme::muted()),
                                )
                                .wrap(),
                            );
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !teacher.email.is_empty() && theme::small_button(ui, "Copy") {
                            if apprewrite_platform::copy_to_clipboard(&teacher.email).is_err() {
                                ui.ctx().copy_text(teacher.email.clone());
                            }
                            *copied_email = Some(teacher.email.clone());
                        }
                    });
                });
            }
        }
    }
    ui.add_space(6.0);
}

fn saved_list_modal(ui: &mut Ui, state: &mut AppState) {
    // On iPhone this is a real iOS sheet (see `native_sheets`), not drawn here.
    if apprewrite_platform::HAS_NATIVE_NAV {
        return;
    }
    let ctx = ui.ctx().clone();
    if !state.saved_list_open() {
        sheet::reset(&ctx, "saved-timetables");
        return;
    }
    let entries = state.saved_timetables().to_vec();
    let mut view = None;
    let mut delete = None;
    let out = sheet::show(
        &ctx,
        Spec {
            id: "saved-timetables",
            title: "Saved timetables",
            left: None,
            right: Some("Done"),
            medium: 0.62,
            right_closes: true,
        },
        |ui| {
            if entries.is_empty() {
                ui.add_space(8.0);
                sheet_note(
                    ui,
                    "No saved timetables yet. Import an exported timetable to save it here.",
                );
                return;
            }
            for entry in &entries {
                ui.add_space(14.0);
                kit::group(ui, |ui| {
                    let info = format!(
                        "{} class(es) · saved {}",
                        entry.classes.len(),
                        saved_date(&entry.saved_at)
                    );
                    let open = kit::row(
                        ui,
                        &kit::Row {
                            glyph: None,
                            title: &entry.owner,
                            subtitle: &info,
                            trailing: kit::Trailing::Chevron,
                        },
                    );
                    if open.clicked() {
                        view = Some(entry.id.clone());
                    }
                    kit::separator(ui, 0.0);
                    if kit::action_row(ui, "Delete", theme::danger()).clicked() {
                        delete = Some(entry.id.clone());
                    }
                });
            }
        },
    );
    if let Some(id) = view {
        state.open_saved_view(&id);
    } else if let Some(id) = delete {
        let _ = state.delete_saved_timetable(&id);
    } else if out.closed {
        state.dismiss_overlay();
    }
}

fn saved_view_modal(ui: &mut Ui, state: &mut AppState) {
    // On iPhone this is a real iOS sheet (see `native_sheets`), not drawn here.
    if apprewrite_platform::HAS_NATIVE_NAV {
        return;
    }
    let ctx = ui.ctx().clone();
    let Some(id) = state.saved_view().map(str::to_owned) else {
        sheet::reset(&ctx, "saved-person");
        return;
    };
    let Some(entry) = state.saved_timetable(&id).cloned() else {
        state.dismiss_overlay();
        return;
    };
    let today = Local::now().date_naive();
    let mut classes: Vec<UiClass> = entry
        .classes
        .iter()
        .filter_map(|class| apprewrite_api::model::class_on_date(class, today))
        .collect();
    classes.sort_by_key(|class| clock_minutes(&class.start).unwrap_or(u32::MAX));
    let out = sheet::show(
        &ctx,
        Spec {
            id: "saved-person",
            title: &entry.owner,
            left: None,
            right: Some("Done"),
            medium: 0.62,
            right_closes: true,
        },
        |ui| {
            sheet_note(ui, "Classes today");
            if classes.is_empty() {
                ui.add_space(8.0);
                sheet_note(ui, "No classes today.");
                return;
            }
            for class in &classes {
                ui.add_space(14.0);
                kit::group(ui, |ui| {
                    let place = if class.location.trim().is_empty() {
                        "—"
                    } else {
                        class.location.as_str()
                    };
                    let detail = format!("{} – {} · {}", class.start, class.end, place);
                    kit::row(
                        ui,
                        &kit::Row {
                            glyph: None,
                            title: &class.subject,
                            subtitle: &detail,
                            trailing: kit::Trailing::None,
                        },
                    );
                });
            }
        },
    );
    if out.closed {
        state.dismiss_overlay();
    }
}

fn saved_date(saved_at: &str) -> &str {
    if saved_at.is_empty() {
        return "date unknown";
    }
    saved_at.get(..10).unwrap_or(saved_at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use apprewrite_api::model::ClassKind;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    /// The titles of the menu, one list per divider-separated group.
    fn menu_groups(show_oal: bool, ct_only: bool, month: bool) -> Vec<Vec<&'static str>> {
        let mut groups: Vec<Vec<&'static str>> = Vec::new();
        for (index, (_, item)) in menu_entries(show_oal, ct_only, month).iter().enumerate() {
            if index == 0 || item.divider_before {
                groups.push(Vec::new());
            }
            groups.last_mut().unwrap().push(item.title);
        }
        groups
    }

    #[test]
    fn the_shared_picture_holds_the_days_and_classes_of_the_board() {
        let mut state = AppState::new(None);
        // A Monday in the week on show: the class is inside Monday–Friday, a Saturday one is not.
        let today = date(2026, 12, 23);
        state.seed_custom_classes(vec![UiClass {
            key: "c1".to_owned(),
            date: date(2026, 12, 22),
            subject: "Cyber Ops".to_owned(),
            location: "BLK 1".to_owned(),
            start: "09:00".to_owned(),
            end: "11:00".to_owned(),
            kind: ClassKind::Custom,
            seat: String::new(),
            module_id: String::new(),
            repeat_weekly: false,
        }]);
        let json: serde_json::Value = serde_json::from_str(&share_json(&state, today)).unwrap();
        assert_eq!(json["days"].as_array().unwrap().len(), 5);
        assert_eq!(json["days"][0]["label"], "Mon 21");
        assert_eq!(json["week"], "21 – 25 December 2026");
        let first = &json["days"][1]["classes"][0];
        assert_eq!(first["n"], "Cyber Ops");
        assert_eq!(first["s"], "09:00");
        assert_eq!(first["l"], "BLK 1");
        assert_eq!(json["days"][2]["today"], true);
    }

    #[test]
    fn the_view_switch_is_its_own_group_and_oal_and_ct_share_one() {
        assert_eq!(
            menu_groups(false, false, false),
            vec![
                vec!["Add class", "Export timetable", "Share as image", "Import timetable", "Saved timetables"],
                vec!["Monthly View"],
                vec!["Show OAL classes", "Show CT Timetable"],
            ]
        );
        // In the month view the same entry offers the way back.
        assert_eq!(menu_groups(true, false, true)[1], vec!["Weekly View"]);
        // With only the CT timetable shown the OAL entry is gone and the CT switch still has a
        // group after the view switch.
        assert_eq!(
            menu_groups(false, true, false)[1..],
            [vec!["Monthly View"], vec!["Show CT Timetable"]]
        );
    }

    fn class(date: NaiveDate, subject: &str) -> UiClass {
        UiClass {
            key: subject.to_owned(),
            date,
            subject: subject.to_owned(),
            location: "BLK 1".to_owned(),
            start: "09:00".to_owned(),
            end: "10:00".to_owned(),
            kind: ClassKind::Ipl,
            seat: String::new(),
            module_id: String::new(),
            repeat_weekly: false,
        }
    }

    #[test]
    fn touching_same_class_rows_merge_into_one_week_block() {
        let day = date(2026, 11, 27);
        let mut first = class(day, "Industrial Automation");
        first.start = "09:00".to_owned();
        first.end = "10:00".to_owned();
        let mut second = class(day, "Industrial Automation");
        second.start = "10:00".to_owned();
        second.end = "12:00".to_owned();
        let mut other_room = class(day, "Industrial Automation");
        other_room.location = "BLK 2".to_owned();
        other_room.start = "13:00".to_owned();
        other_room.end = "14:00".to_owned();

        let merged = merge_week_classes(&[&first, &second, &other_room]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].start, "09:00");
        assert_eq!(merged[0].end, "12:00");
        assert_eq!(merged[1].location, "BLK 2");
    }

    #[test]
    fn subject_acronyms_skip_connectors_and_punctuation() {
        assert_eq!(short_code("Industrial Automation"), "IA");
        assert_eq!(short_code("Cyber Gov, Risk & Comp"), "CGRC");
        assert_eq!(short_code("Introduction to Programming"), "IP");
        assert_eq!(short_code("DESIGN OF SYSTEMS"), "DS");
        assert_eq!(short_code("Data, Analysis & Visualisation"), "DAV");
    }

    #[test]
    fn single_word_subjects_use_four_letters_and_empty_is_question_mark() {
        assert_eq!(short_code("Mathematics"), "MATH");
        assert_eq!(short_code("IA"), "IA");
        assert_eq!(short_code("  "), "?");
        assert_eq!(short_code("— , ."), "?");
        assert_eq!(short_code("The"), "THE");
    }

    #[test]
    fn acronyms_are_capped_at_five_characters() {
        assert_eq!(short_code("One Two Three Four Five Six"), "OTTFF");
    }

    #[test]
    fn week_location_parts_use_the_design_casing() {
        assert_eq!(
            week_location_parts("BLK 37 #04-02"),
            Some(("Blk 37".to_owned(), "#04-02".to_owned()))
        );
        assert_eq!(
            week_location_parts("Blk 31, Room 2 #05-12"),
            Some(("Blk 31".to_owned(), "#05-12".to_owned()))
        );
        assert_eq!(week_location_parts("TBC"), None);
    }

    #[test]
    fn class_tile_fills_keep_copy_readable_in_both_themes() {
        fn luminance(color: egui::Color32) -> f32 {
            fn channel(value: u8) -> f32 {
                let value = f32::from(value) / 255.0;
                if value <= 0.040_45 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            }
            0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
        }
        fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        }

        let ctx = egui::Context::default();
        for preference in [
            apprewrite_theme::ThemePreference::Light,
            apprewrite_theme::ThemePreference::Dark,
        ] {
            apprewrite_theme::apply(&ctx, preference, None);
            let factor = if apprewrite_theme::is_dark() {
                0.55
            } else {
                0.8
            };
            for (slot, accent) in [
                apprewrite_theme::primary(),
                apprewrite_theme::info(),
                apprewrite_theme::primary_deep(),
                apprewrite_theme::success(),
                apprewrite_theme::warning(),
                apprewrite_theme::danger(),
            ]
            .into_iter()
            .enumerate()
            {
                let scaled = accent.gamma_multiply(factor);
                let fill = egui::Color32::from_rgb(scaled.r(), scaled.g(), scaled.b());
                let (actual, copy) = timetable_bar_colors(slot);
                assert_eq!(actual, fill);
                assert!(
                    contrast(copy, fill) >= 4.5,
                    "{preference:?} tile fill {fill:?} copy {copy:?} = {}",
                    contrast(copy, fill)
                );
            }
        }
    }

    #[test]
    fn module_colour_is_stable_and_uses_theme_tokens() {
        let monday = date(2026, 11, 23);
        let mut first = class(monday, "Cyber Ops & Threat Intel");
        let mut second = first.clone();
        second.location = "BLK 99".to_owned();
        second.seat = "A1".to_owned();
        assert_eq!(class_color_slot(&first), class_color_slot(&second));
        assert!(class_color_slot(&first) < 6);
        first.module_id = "WD101".to_owned();
        second.module_id = first.module_id.clone();
        second.subject = "Web Development Lab".to_owned();
        assert_eq!(class_color_slot(&first), 1);
        assert_eq!(class_color_slot(&first), class_color_slot(&second));
    }

    #[test]
    fn week_anchor_uses_the_current_week_when_it_has_weekday_classes() {
        // Wednesday 25 Nov 2026; Monday is the 23rd.
        let today = date(2026, 11, 25);
        let classes = vec![class(today, "Industrial Automation")];
        assert_eq!(week_anchor(&classes, today), date(2026, 11, 23));
    }

    #[test]
    fn week_anchor_rolls_to_next_week_on_saturday() {
        // Saturday 28 Nov 2026; the next academic Monday is the 30th.
        let saturday = date(2026, 11, 28);
        let classes = vec![
            class(date(2026, 11, 23), "Last week"),
            class(date(2026, 11, 30), "Next week"),
        ];
        assert_eq!(week_anchor(&classes, saturday), date(2026, 11, 30));

        // Cached older rows must not pull the board back to the finished week.
        let finished = vec![class(date(2026, 11, 23), "Last week")];
        assert_eq!(week_anchor(&finished, saturday), date(2026, 11, 30));
    }

    #[test]
    fn week_anchor_jumps_to_the_earliest_upcoming_week() {
        let today = date(2026, 11, 25);
        let next_week = vec![class(date(2026, 12, 1), "Cyber Ops")];
        assert_eq!(week_anchor(&next_week, today), date(2026, 11, 30));
        // Only past classes keep the current week, which then shows the
        // truthful empty state.
        let past = vec![class(date(2026, 11, 10), "Cyber Ops")];
        assert_eq!(week_anchor(&past, today), date(2026, 11, 23));
    }

    #[test]
    fn the_ct_tab_menu_is_only_the_tentative_exams_switch() {
        let off = tests_menu_entries(false);
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].1.title, "Show Tentative Exams");
        assert_eq!(off[0].1.checked, Some(false));
        assert_eq!(tests_menu_entries(true)[0].1.checked, Some(true));
    }

    #[test]
    fn a_test_with_seat_zero_is_tentative() {
        let mut row = ct_row(date(2027, 2, 18), "EM2", "10:00", ClassKind::Exam);
        row.seat = "0".to_owned();
        assert!(is_tentative(&row));
        row.seat = " 0 ".to_owned();
        assert!(is_tentative(&row));
        row.seat = "A12".to_owned();
        assert!(!is_tentative(&row));
        row.seat = String::new();
        assert!(!is_tentative(&row), "no seat at all is not the school's tentative marker");
    }

    #[test]
    fn the_week_title_spells_the_month_out() {
        assert_eq!(week_range(date(2026, 12, 21)), "21 – 25 December 2026");
        assert_eq!(week_range(date(2027, 1, 4)), "4 – 8 January 2027");
        assert_eq!(week_range(date(2026, 12, 28)), "28 December 2026 – 1 January 2027");
        assert_eq!(week_range(date(2027, 3, 29)), "29 March – 2 April 2027");
    }

    fn ct_row(day: NaiveDate, subject: &str, start: &str, kind: ClassKind) -> UiClass {
        let mut row = class(day, subject);
        row.start = start.to_owned();
        row.end = "17:30".to_owned();
        row.kind = kind;
        row
    }

    #[test]
    fn tests_split_into_upcoming_soonest_first_and_past_latest_first() {
        let today = date(2026, 12, 17);
        let rows = vec![
            ct_row(date(2026, 12, 10), "Old CT", "16:00", ClassKind::CommonTest),
            ct_row(date(2026, 12, 21), "Later", "09:00", ClassKind::Exam),
            ct_row(today, "Done today", "09:00", ClassKind::CommonTest),
            ct_row(date(2026, 12, 3), "Older CT", "16:00", ClassKind::CommonTest),
            ct_row(today, "Tonight", "16:00", ClassKind::CommonTest),
            ct_row(date(2026, 12, 18), "Tomorrow", "09:00", ClassKind::CommonTest),
        ];
        // 17:00 on the 17th: "Done today" ended at 17:30 too, so nothing today is over yet.
        let (upcoming, past) = split_tests(&rows, today, 17 * 60);
        let names = |list: &[&UiClass]| list.iter().map(|row| row.subject.clone()).collect::<Vec<_>>();
        assert_eq!(names(&upcoming), ["Done today", "Tonight", "Tomorrow", "Later"]);
        assert_eq!(names(&past), ["Old CT", "Older CT"]);
        // After 17:30 both of today's are finished; the most recent past test comes first.
        let (upcoming, past) = split_tests(&rows, today, 17 * 60 + 31);
        assert_eq!(names(&upcoming), ["Tomorrow", "Later"]);
        assert_eq!(names(&past), ["Tonight", "Done today", "Old CT", "Older CT"]);
        // Every test is in exactly one drawer.
        assert_eq!(upcoming.len() + past.len(), rows.len());
    }

    #[test]
    fn the_ct_view_holds_only_the_listed_common_tests_of_the_week() {
        use apprewrite_api::model::TimetableTests;
        let monday = date(2026, 12, 14);
        let list = TimetableTests {
            tests: vec![
                ct_row(monday + Duration::days(3), "AC", "16:00", ClassKind::CommonTest),
                ct_row(monday, "AE", "16:00", ClassKind::CommonTest),
                // An exam is not a common test.
                ct_row(monday + Duration::days(1), "DF", "09:00", ClassKind::Exam),
                // Another week.
                ct_row(monday + Duration::days(7), "EM2", "11:00", ClassKind::CommonTest),
                // The weekend is not on the board.
                ct_row(monday + Duration::days(5), "FEES", "09:00", ClassKind::CommonTest),
            ],
            ..Default::default()
        };
        let rows = ct_rows_in_week(&list, monday);
        let names: Vec<&str> = rows.iter().map(|row| row.subject.as_str()).collect();
        assert_eq!(names, ["AE", "AC"], "in day order, tests only");
    }

    #[test]
    fn only_rows_in_the_ct_list_are_left_out_of_the_normal_timetable() {
        use apprewrite_api::model::TimetableTests;
        let day = date(2026, 12, 14);
        let at = |subject: &str, start: &str, kind: ClassKind| {
            let mut row = class(day, subject);
            row.start = start.to_owned();
            row.end = "17:30".to_owned();
            row.kind = kind;
            row
        };
        let list = TimetableTests {
            tests: vec![at("Analogue Electronics", "16:00", ClassKind::CommonTest)],
            ..Default::default()
        };
        assert!(listed_ct(&at("Analogue Electronics", "16:00", ClassKind::CommonTest), &list));
        assert!(listed_ct(&at("Analogue Electronics", "16:00", ClassKind::Ipl), &list));
        // Same title at another time, or tagged a CT by the server but not listed: a class.
        assert!(!listed_ct(&at("Analogue Electronics", "09:00", ClassKind::Ipl), &list));
        assert!(!listed_ct(&at("Fundamentals", "09:00", ClassKind::CommonTest), &list));
        let mut other_day = at("Analogue Electronics", "16:00", ClassKind::CommonTest);
        other_day.date = day + Duration::days(3);
        assert!(!listed_ct(&other_day, &list));
    }

    #[test]
    fn the_next_test_is_the_first_one_not_yet_over() {
        let monday = date(2026, 12, 14);
        let rows = vec![
            ct_row(monday, "AE", "16:00", ClassKind::CommonTest),
            ct_row(monday + Duration::days(3), "AC", "16:00", ClassKind::CommonTest),
            ct_row(monday + Duration::days(4), "DF", "16:00", ClassKind::CommonTest),
        ];
        let thursday = monday + Duration::days(3);
        // Before Thursday's test: it is next. Still in progress: still next. Over: Friday's.
        assert_eq!(next_upcoming(&rows, thursday, 9 * 60), Some(1));
        assert_eq!(next_upcoming(&rows, thursday, 17 * 60), Some(1));
        assert_eq!(next_upcoming(&rows, thursday, 17 * 60 + 31), Some(2));
        // After the last one there is none.
        assert_eq!(next_upcoming(&rows, monday + Duration::days(5), 0), None);
        // Unsorted rows still find the earliest upcoming one.
        let shuffled = vec![rows[2].clone(), rows[1].clone(), rows[0].clone()];
        assert_eq!(next_upcoming(&shuffled, monday, 0), Some(2));
    }

    #[test]
    fn the_ct_view_moves_to_the_week_of_the_next_test() {
        use apprewrite_api::model::TimetableTests;
        let monday = date(2026, 12, 14);
        let list = TimetableTests {
            tests: vec![
                ct_row(monday + Duration::days(9), "EM2", "11:00", ClassKind::CommonTest),
                ct_row(monday + Duration::days(16), "AE", "16:00", ClassKind::CommonTest),
            ],
            ..Default::default()
        };
        // Nothing this week: the week of the first test after it.
        assert_eq!(ct_week(&list, monday), monday + Duration::days(7));
        // A test this week keeps this week.
        let this_week = TimetableTests {
            tests: vec![ct_row(monday + Duration::days(2), "AE", "16:00", ClassKind::CommonTest)],
            ..Default::default()
        };
        assert_eq!(ct_week(&this_week, monday), monday);
        // No tests at all, or only past ones: the week stays where it is.
        assert_eq!(ct_week(&TimetableTests::default(), monday), monday);
        let past = TimetableTests {
            tests: vec![ct_row(monday - Duration::days(7), "AE", "16:00", ClassKind::CommonTest)],
            ..Default::default()
        };
        assert_eq!(ct_week(&past, monday), monday);
    }

    #[test]
    fn the_ct_note_says_what_the_view_shows() {
        use apprewrite_api::model::TimetableTests;
        let empty = TimetableTests::default();
        assert!(ct_only_note(&empty, 0).contains("no common tests"));
        let past = TimetableTests {
            tests: vec![ct_row(date(2026, 12, 14), "AE", "16:00", ClassKind::CommonTest)],
            ..Default::default()
        };
        assert!(ct_only_note(&past, 0).contains("this week or later"));
        assert!(ct_only_note(&past, 2).starts_with("Showing only your common tests"));
    }

    #[test]
    fn week_classes_are_limited_to_monday_through_friday() {
        let monday = date(2026, 11, 23);
        let classes = vec![
            class(monday, "Monday"),
            class(monday + Duration::days(4), "Friday"),
            class(monday + Duration::days(5), "Saturday"),
            class(monday + Duration::days(6), "Sunday"),
        ];
        let visible = week_classes(&classes, monday);
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].subject, "Monday");
        assert_eq!(visible[1].subject, "Friday");
    }

    /// A long pasted document must scroll inside the fixed editor instead of
    /// growing the modal and pushing its buttons off the screen.
    #[test]
    fn fixed_json_editor_keeps_its_height_with_a_long_document() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(430.0, 900.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.1),
            ..Default::default()
        };
        let mut text = "{\"a\":1}\n".repeat(400);
        let mut used_height = 0.0;
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_width(400.0);
            let before = ui.min_rect().height();
            fixed_scroll_editor(ui, 200.0, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .desired_width(f32::INFINITY)
                        .code_editor(),
                );
            });
            used_height = ui.min_rect().height() - before;
        });
        output.textures_delta.clear();
        assert!(
            used_height <= 201.0,
            "editor grew to {used_height} instead of staying fixed"
        );
    }

    /// A phone-width board must fit its five columns without horizontal
    /// growth from tiles, weekday headers or the week caption.
    #[test]
    fn five_day_board_fits_a_phone_width() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("apprewrite-timetable-layout-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = apprewrite_service::state::AppState::new(Some(dir.clone()));
        let monday = monday_of(Local::now().date_naive());
        state.seed_custom_classes(
            (0..5)
                .map(|offset| {
                    let mut row = class(monday + Duration::days(offset), "Cyber Gov, Risk & Comp");
                    row.location = "BLK 1, Room 2, Level 3".to_owned();
                    row
                })
                .collect(),
        );

        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(430.0, 900.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.1),
            ..Default::default()
        };
        let mut board_width = 0.0;
        let mut output = ctx.run_ui(input, |root| {
            root.set_width(screen.width());
            self::ui(root, &mut state);
            board_width = root.min_rect().width();
        });
        output.textures_delta.clear();
        assert!(
            board_width <= screen.width() + 0.5,
            "board grew to {board_width} on a {} wide screen",
            screen.width()
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    /// The open CT & Exam panel must keep its unified rows inside the phone
    /// width, including an inline release notice.
    #[test]
    fn ct_exam_panel_fits_a_phone_width() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("apprewrite-timetable-tests-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = apprewrite_service::state::AppState::new(Some(dir.clone()));
        state.enter_live("Live Student");
        state.set_timetable_auto_loaded_fixture(true);
        state.seed_timetable_tests(apprewrite_api::model::TimetableTests {
            tests: vec![
                {
                    let mut row = class(
                        monday_of(Local::now().date_naive()),
                        "Cyber Gov, Risk & Comp",
                    );
                    row.kind = ClassKind::CommonTest;
                    row.location = "BLK 37, Room 2, Level 3".to_owned();
                    row.seat = "C12".to_owned();
                    row
                },
                {
                    let mut row = class(
                        monday_of(Local::now().date_naive()) + Duration::days(2),
                        "Exam",
                    );
                    row.kind = ClassKind::Exam;
                    row
                },
            ],
            ct_released: true,
            exam_released: false,
            ct_list_had_rows: true,
            exam_list_had_rows: false,
        });

        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(430.0, 900.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.1),
            ..Default::default()
        };
        let mut width = 0.0;
        let mut output = ctx.run_ui(input, |root| {
            root.set_width(screen.width());
            self::ui(root, &mut state);
            width = root.min_rect().width();
        });
        output.textures_delta.clear();
        assert!(
            width <= screen.width() + 0.5,
            "CT & Exam panel grew to {width} on a {} wide screen",
            screen.width()
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_timetable_sheet_draws_and_survives_a_few_frames() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Dark, None);
        let mut state = AppState::new(None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(390.0, 844.0));
        let frame = |state: &mut AppState| {
            for step in 0..4 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(f64::from(step) * 0.016),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    add_modal(ui, state);
                    export_modal(ui, state);
                    import_modal(ui, state);
                    saved_list_modal(ui, state);
                });
                output.textures_delta.clear();
            }
        };
        state.open_add_modal();
        frame(&mut state);
        assert!(state.add_open(), "the sheet stays open while it animates in");
        state.dismiss_overlay();
        state.open_export_modal();
        frame(&mut state);
        assert!(state.export_open());
        state.dismiss_overlay();
        state.open_import_modal();
        frame(&mut state);
        assert!(state.import_open());
        state.dismiss_overlay();
        state.open_saved_list();
        frame(&mut state);
        assert!(state.saved_list_open());
    }
}
