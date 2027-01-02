//! Home: greeting, the next real class, barcode and today's timeline.

use chrono::{Datelike, Local, NaiveDate, Timelike};
use egui::{Align2, Sense, Vec2};

use crate::widgets;
use apprewrite_api::Screen;
use apprewrite_api::model::{AttendanceRowKind, ClassKind, UiClass, clock_minutes};
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

pub fn ui(
    ui: &mut egui::Ui,
    state: &mut AppState,
    barcode: &mut widgets::BarcodeCache,
) -> Option<Screen> {
    let now = Local::now();
    let today = now.date_naive();
    // The date in the header (and "today" below it) is read afresh every frame; this makes sure
    // there is a frame just after midnight even if the app is left open and untouched.
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(
        seconds_to_next_day(now).clamp(1, 3600),
    ));
    let unread = super::unread_count(state);
    let (bell, maps, name) = widgets::header_bell_with_maps(
        ui,
        &greeting_text(state.nickname(), state.display_name()),
        &long_date(today),
        unread,
    );
    if name {
        // The name opens the student barcode over this page.
        apprewrite_platform::haptic(apprewrite_platform::Haptic::Light);
        barcode.popout = true;
    }
    if bell {
        return Some(Screen::Notifications);
    }
    if maps {
        return Some(Screen::Map);
    }

    state.auto_load_home();
    state.ensure_card();
    super::banner(ui, state);
    widgets::error_banner(ui, state.error_beside_offline_notice());

    // The CT list decides which week has no lessons, so it is asked for before the day is drawn.
    state.ensure_ct_list();
    let classes = super::held_classes(state);
    let now_minutes = now.hour() * 60 + now.minute();
    // A test has its own red card and needs no scanning, so it never takes the class card.
    let is_test: Vec<bool> = classes
        .iter()
        .map(|class| {
            // Only the student's own CT list says what is a CT: the school's board tags some
            // ordinary lessons of a CT week as tests too. Without the list the tag is all there is.
            class.kind == ClassKind::Exam
                || match state.timetable_tests() {
                    Some(list) => super::timetable_month::is_listed_ct(class, list),
                    None => class.kind == ClassKind::CommonTest,
                }
        })
        .collect();
    let lessons: Vec<UiClass> = classes
        .iter()
        .zip(&is_test)
        .filter(|(_, test)| !**test)
        .map(|(class, _)| class.clone())
        .collect();
    let hero = checked_in_now(&lessons, today, now_minutes, state)
        .or_else(|| next_up_class(&lessons, today, now_minutes));
    let mut today_classes: Vec<(&UiClass, bool)> = classes
        .iter()
        .zip(&is_test)
        .filter(|(class, _)| class.date == today)
        .map(|(class, test)| (class, *test))
        .collect();
    today_classes.sort_by_key(|(class, _)| class.start.clone());
    if state.home_loading() && classes.is_empty() {
        crate::loaders::loading(ui, "Loading your schedule");
        super::status(ui, state);
        return None;
    }
    let mut open_class: Option<UiClass> = None;
    // Sideways on an iPad: what is coming on the left, today on the right.
    let mut go_deadlines = false;
    if ui.available_width() >= super::TWO_COLUMNS_FROM {
        super::two_columns(ui, |ui, column| {
            if column == 0 {
                go_deadlines = coming_up(ui, state, barcode, hero, &classes, today, now_minutes, &mut open_class);
            } else {
                todays_classes(ui, state, &classes, &today_classes, &mut open_class);
            }
        });
    } else {
        go_deadlines = coming_up(ui, state, barcode, hero, &classes, today, now_minutes, &mut open_class);
        if !go_deadlines {
            todays_classes(ui, state, &classes, &today_classes, &mut open_class);
        }
    }
    if go_deadlines {
        state.show_timetable_deadlines();
        return Some(Screen::Timetable);
    }

    // A tap on a class opens the same sheet as in the Timetable.
    if let Some(class) = open_class {
        apprewrite_platform::haptic(apprewrite_platform::Haptic::Light);
        state.open_timetable_detail(class);
    }
    super::timetable::detail_modal(ui, state);
    widgets::barcode_popout(ui.ctx(), barcode);

    ui.add_space(8.0);
    super::status(ui, state);
    None
}

/// The top of Home: the notices, the class card, the next test and what is due. True when the
/// deadlines were tapped.
#[allow(clippy::too_many_arguments)]
fn coming_up(
    ui: &mut egui::Ui,
    state: &mut AppState,
    barcode: &mut widgets::BarcodeCache,
    hero: Option<&UiClass>,
    classes: &[UiClass],
    today: NaiveDate,
    now_minutes: u32,
    open_class: &mut Option<UiClass>,
) -> bool {
    let now = Local::now();
    super::offline_banner(ui, state);
    // When it is nearly time to set off for the next class, the countdown to it comes first.
    if let Some(card) = crate::leave_by::card(&crate::leave_by::plans(), &classes, now.timestamp()) {
        leave_by_card(ui, &card);
        ui.add_space(10.0);
    }
    if let Some(class) = hero {
        let (scan, open) = next_up(ui, class, today, state.home_hero_mark(class));
        if scan {
            super::scan_attendance(state);
        } else if open {
            *open_class = Some(class.clone());
        }
        ui.add_space(10.0);
    }
    // In the week of a common test or exam, the next one has a card of its own unless it is
    // already the class above.
    state.ensure_ct_list();
    let show_tentative = state.show_tentative_exams();
    let lead_days = i64::from(state.ct_home_lead_days());
    let next_test = state
        .timetable_tests()
        .and_then(|list| {
            let rows: Vec<UiClass> = list
                .tests
                .iter()
                .filter(|test| show_tentative || !super::timetable::is_tentative(test))
                .cloned()
                .collect();
            next_test_within(&rows, today, now_minutes, lead_days).cloned()
        });
    if let Some(test) = next_test {
        // Alone it is as big as a class card (place on its own line); beside a class it stays
        // compact, the place beside the title.
        if next_test_card(ui, &test, today, super::ct_color(state), hero.is_none()) {
            *open_class = Some(test);
        }
        ui.add_space(10.0);
    }

    // Brightspace deadlines in the coming week (only when a calendar link is set).
    if state.deadlines_on_home() && super::deadlines::home_card(ui, state, today) {
        return true;
    }
    if barcode.has_image() && state.show_barcode_home() {
        widgets::barcode_card(ui, barcode, true, "");
        ui.add_space(8.0);
    }

    false
}

/// The list of today's classes.
fn todays_classes(
    ui: &mut egui::Ui,
    state: &mut AppState,
    classes: &[UiClass],
    today_classes: &[(&UiClass, bool)],
    open_class: &mut Option<UiClass>,
) {
    theme::section(ui, "Today");
    if classes.is_empty() {
        widgets::empty(ui, &super::empty_hint(&state.view().source, "classes"));
    } else if today_classes.is_empty() {
        widgets::card(ui, |ui| {
            widgets::title(ui, "No classes today");
        });
    } else {
        let ct = super::ct_color(state);
        for (class, test) in today_classes {
            let tag = test.then(|| {
                (if class.kind == ClassKind::Exam { "Exam" } else { "CT" }, ct)
            });
            if timeline_row(ui, class, state.home_mark(class), tag) {
                *open_class = Some((*class).clone());
            }
        }
    }

}

/// Seconds until just after the next midnight (one past it, so the frame it wakes lands on the
/// new day).
fn seconds_to_next_day(now: chrono::DateTime<Local>) -> u64 {
    let midnight = (now.date_naive() + chrono::Duration::days(1)).and_time(chrono::NaiveTime::MIN);
    let wait = midnight
        .and_local_timezone(Local)
        .earliest()
        .map_or(3600, |midnight| (midnight - now).num_seconds());
    u64::try_from(wait.max(0)).unwrap_or(0) + 1
}

/// "Wednesday, 16th December".
fn long_date(date: NaiveDate) -> String {
    let day = date.day();
    let suffix = match (day % 10, day % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{}, {day}{suffix} {}", date.format("%A"), date.format("%B"))
}

/// The next common test or exam that is no more than `lead_days` days away (the "Show CT on Home"
/// setting) and has not finished yet: one still in progress counts.
fn next_test_within(
    tests: &[UiClass],
    today: NaiveDate,
    now_minutes: u32,
    lead_days: i64,
) -> Option<&UiClass> {
    let last = today + chrono::Duration::days(lead_days);
    tests
        .iter()
        .filter(|test| matches!(test.kind, ClassKind::CommonTest | ClassKind::Exam))
        .filter(|test| test.date >= today && test.date <= last)
        .filter(|test| {
            test.date > today
                || clock_minutes(&test.end)
                    .or_else(|| clock_minutes(&test.start))
                    .is_none_or(|end| end > now_minutes)
        })
        .min_by(|a, b| a.date.cmp(&b.date).then_with(|| a.start.cmp(&b.start)))
}

/// "LEAVE IN 12m 04s" for the next class, then "LEAVE NOW" once it is time, counting down to the
/// class. It follows the colours of the class card, and keeps its seconds live.
fn leave_by_card(ui: &mut egui::Ui, card: &crate::leave_by::Card) {
    use crate::leave_by::Phase;
    let accent = theme::palette().hero_fill();
    let now = matches!(card.phase, Phase::GoNow(_));
    let fill = if now { accent } else { theme::surface().lerp_to_gamma(accent, 0.14) };
    let strong = if now { egui::Color32::WHITE } else { theme::text_strong() };
    let soft = if now { theme::primary_soft() } else { theme::muted() };
    let seconds = match card.phase {
        Phase::Before(seconds) | Phase::GoNow(seconds) => seconds,
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.55)))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let leave_at = chrono::DateTime::from_timestamp(card.plan.leave_at, 0)
                .map(|time| time.with_timezone(&Local).format("%H:%M").to_string())
                .unwrap_or_default();
            ui.label(
                egui::RichText::new(if now { "LEAVE NOW".to_owned() } else { format!("LEAVE BY {leave_at}") })
                    .font(theme::font_semi(12.5))
                    .color(soft),
            );
            ui.add_space(2.0);
            let counted = format_countdown(seconds).unwrap_or_else(|| "0m 00s".to_owned());
            ui.label(
                egui::RichText::new(if now { format!("{counted} until class") } else { format!("in {counted}") })
                    .font(theme::font_bold(26.0))
                    .color(strong),
            );
            ui.add_space(3.0);
            widgets::truncated_text(
                ui,
                &format!(
                    "{} · {} {}",
                    card.plan.subject.trim(),
                    crate::leave_by::travel_text(card.plan.travel_seconds),
                    crate::leave_by::how(&card.plan.mode)
                ),
                theme::font_semi(15.0),
                strong,
            );
            if !card.plan.location.trim().is_empty() {
                widgets::truncated_text(ui, card.plan.location.trim(), theme::font_body(14.0), soft);
            }
            // Keep the seconds live while the screen is idle.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        });
}

/// A card for the next test, red like its day in the month view. True when it was tapped.
fn next_test_card(
    ui: &mut egui::Ui,
    test: &UiClass,
    today: NaiveDate,
    red: egui::Color32,
    big: bool,
) -> bool {
    let when = match (test.date - today).num_days() {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        days => format!("In {days} days"),
    };
    let kind = if test.kind == ClassKind::Exam { "NEXT EXAM" } else { "NEXT CT" };
    let response = egui::Frame::new()
        .fill(theme::surface().lerp_to_gamma(red, 0.12))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .stroke(egui::Stroke::new(1.0, red.gamma_multiply(0.55)))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let width = ui.available_width();
            let top = ui.cursor().min;
            ui.label(
                egui::RichText::new(format!(
                    "{kind} · {} · {} – {}",
                    test.date.format("%a %d %b"),
                    test.start,
                    test.end
                ))
                .font(theme::font_semi(if big { 14.0 } else { 12.5 }))
                .color(red),
            );
            ui.add_space(if big { 3.0 } else { 2.0 });
            if big {
                // As large as the class card: the title, then the place under it.
                widgets::truncated_text(ui, test.subject.trim(), theme::font_bold(24.0), theme::text_strong());
                if !test.location.trim().is_empty() {
                    ui.add_space(3.0);
                    widgets::truncated_text(ui, test.location.trim(), theme::font_semi(19.0), theme::muted());
                }
            } else {
                // The title with its place beside it: "AC CIRCUITS (BLK 68 # 01-01)".
                let mut title = egui::text::LayoutJob::default();
                title.append(
                    test.subject.trim(),
                    0.0,
                    egui::TextFormat::simple(theme::font_bold(17.0), theme::text_strong()),
                );
                if !test.location.trim().is_empty() {
                    title.append(
                        &format!(" ({})", test.location.trim()),
                        0.0,
                        egui::TextFormat::simple(theme::font_body(13.5), theme::muted()),
                    );
                }
                ui.add(egui::Label::new(title).truncate());
            }
            // The time left to the start, to the second, set like the class card's own timer.
            if let Some(countdown) = countdown_text(test, Local::now()) {
                ui.add_space(5.0);
                ui.label(
                    egui::RichText::new("STARTS IN")
                        .font(theme::font_semi(11.0))
                        .color(red.gamma_multiply(0.85)),
                );
                ui.label(
                    egui::RichText::new(countdown)
                        .font(theme::font_bold(18.0))
                        .color(theme::text_strong()),
                );
                // Keep the seconds live while the screen is idle.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
            }
            // The day, at the right of the first line.
            let galley = ui
                .painter()
                .layout_no_wrap(when, theme::font_semi(11.5), red);
            let pill = egui::Rect::from_min_size(
                egui::pos2(top.x + width - galley.size().x - 14.0, top.y),
                galley.size() + Vec2::new(14.0, 6.0),
            );
            ui.painter().rect_filled(pill, egui::CornerRadius::same(theme::RADIUS_PILL), red.gamma_multiply(0.18));
            ui.painter().galley(pill.center() - galley.size() / 2.0, galley, red);
        })
        .response;
    response.interact(Sense::click()).clicked()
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
                // Re-evaluate the check-in window even when nothing is tapped. Nothing on the
                // card counts seconds, so it need not be often.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(10));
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

/// One class of the day. `test` is the tag and colour of a CT or exam, shown in front of its place.
fn timeline_row(
    ui: &mut egui::Ui,
    class: &UiClass,
    mark: Option<AttendanceRowKind>,
    test: Option<(&str, egui::Color32)>,
) -> bool {
    let accent = mark.map(mark_color).or(test.map(|(_, color)| color));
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
                        if let Some((tag, color)) = test {
                            // "CT · BLK 68 # 01-01": the kind first, in its colour.
                            let mut line = egui::text::LayoutJob::default();
                            line.append(tag, 0.0, egui::TextFormat::simple(theme::font_bold(12.0), color));
                            if !class.location.trim().is_empty() {
                                line.append(
                                    &format!(" · {}", class.location.trim()),
                                    0.0,
                                    egui::TextFormat::simple(theme::font_body(12.0), theme::muted()),
                                );
                            }
                            ui.add(egui::Label::new(line).truncate());
                        } else if !class.location.trim().is_empty() {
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

    fn test_on(date: NaiveDate, start: &str, end: &str, kind: ClassKind) -> UiClass {
        UiClass { end: end.to_owned(), kind, ..class(date, start) }
    }

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    #[test]
    fn the_header_date_changes_at_midnight() {
        use chrono::TimeZone;
        let at = |day: u32, hour: u32, minute: u32, second: u32| {
            Local.with_ymd_and_hms(2026, 12, day, hour, minute, second).earliest().unwrap()
        };
        // Half a minute before midnight the app wakes 31 seconds later: on the next day.
        let before = at(16, 23, 59, 30);
        assert_eq!(seconds_to_next_day(before), 31);
        let after = before + chrono::Duration::seconds(31);
        assert_eq!(after.date_naive(), day(17));
        assert_eq!(long_date(after.date_naive()), "Thursday, 17th December");
        assert_eq!(long_date(before.date_naive()), "Wednesday, 16th December");
        // In the middle of the day the next look is a long way off (the caller caps it).
        assert_eq!(seconds_to_next_day(at(16, 12, 0, 0)), 12 * 3600 + 1);
    }

    #[test]
    fn the_date_is_spelled_out_with_its_ordinal() {
        assert_eq!(long_date(day(16)), "Wednesday, 16th December");
        assert_eq!(long_date(day(1)), "Tuesday, 1st December");
        assert_eq!(long_date(day(2)), "Wednesday, 2nd December");
        assert_eq!(long_date(day(3)), "Thursday, 3rd December");
        assert_eq!(long_date(day(11)), "Friday, 11th December");
        assert_eq!(long_date(day(12)), "Saturday, 12th December");
        assert_eq!(long_date(day(13)), "Sunday, 13th December");
        assert_eq!(long_date(day(21)), "Monday, 21st December");
        assert_eq!(long_date(day(22)), "Tuesday, 22nd December");
        assert_eq!(long_date(day(23)), "Wednesday, 23rd December");
        assert_eq!(long_date(day(31)), "Thursday, 31st December");
    }

    #[test]
    fn a_ct_week_shows_no_ordinary_lessons() {
        use apprewrite_api::model::TimetableTests;
        // Week of Mon 14 Dec has a CT on Thursday; the school still lists lessons all week.
        let lesson = |date: NaiveDate, start: &str| UiClass { kind: ClassKind::Ipl, ..class(date, start) };
        let ct = UiClass {
            subject: "AC CIRCUITS".to_owned(),
            ..test_on(day(17), "16:00", "17:30", ClassKind::CommonTest)
        };
        let list = TimetableTests { tests: vec![ct.clone()], ..Default::default() };
        let mut custom = class(day(15), "10:00");
        custom.kind = ClassKind::Custom;
        let classes = vec![
            lesson(day(14), "09:00"),
            lesson(day(17), "14:00"),
            // The server's own row of the test: the CT list names it, so it stays.
            UiClass { kind: ClassKind::Ipl, ..ct.clone() },
            custom,
            // The week after is an ordinary week.
            lesson(day(21), "09:00"),
        ];
        // A stray lesson the board itself tags as a CT goes too when the list does not name it.
        let mut classes = classes;
        classes.push(UiClass { kind: ClassKind::CommonTest, ..lesson(day(16), "13:00") });
        let held = crate::screens::without_ct_week_lessons(classes, &list);
        let starts: Vec<(u32, &str)> = held.iter().map(|c| (c.date.day(), c.start.as_str())).collect();
        assert_eq!(starts, vec![(17, "16:00"), (15, "10:00"), (21, "09:00")]);
        // No tests in the list at all: nothing is hidden.
        let none = TimetableTests::default();
        let kept = crate::screens::without_ct_week_lessons(vec![lesson(day(14), "09:00")], &none);
        assert_eq!(kept.len(), 1);
    }

    #[test]
    fn the_next_test_is_only_offered_within_the_chosen_lead_time() {
        // Wed 16 Dec 2026, with the default lead time of one week (up to Wed 23 Dec).
        let tests = vec![
            test_on(day(15), "09:00", "10:00", ClassKind::CommonTest),
            test_on(day(18), "16:00", "17:30", ClassKind::CommonTest),
            test_on(day(22), "09:00", "10:00", ClassKind::Exam),
            test_on(day(17), "09:00", "10:00", ClassKind::Ipl),
        ];
        let pick = |now: u32| next_test_within(&tests, day(16), now, 7).map(|test| test.date);
        // Tuesday's has passed; Friday's is the next. Thursday's class is no test.
        assert_eq!(pick(8 * 60), Some(day(18)));
        // Once Friday's is over the exam on Tuesday the 22nd, six days away, is next.
        assert_eq!(next_test_within(&tests, day(18), 17 * 60 + 31, 7).map(|test| test.date), Some(day(22)));
        // ...but one still in progress is shown.
        assert_eq!(next_test_within(&tests, day(18), 17 * 60, 7).map(|test| test.date), Some(day(18)));
        // The last day of the lead time counts; the day after it does not.
        let edge = vec![test_on(day(23), "09:00", "10:00", ClassKind::Exam)];
        assert_eq!(next_test_within(&edge, day(16), 0, 7).map(|test| test.date), Some(day(23)));
        assert_eq!(next_test_within(&edge, day(15), 0, 7), None);
        // A shorter lead time keeps a test off Home until it is near; a longer one shows it early.
        assert_eq!(next_test_within(&edge, day(16), 0, 3), None);
        assert_eq!(next_test_within(&edge, day(22), 0, 1).map(|test| test.date), Some(day(23)));
        let far = vec![test_on(day(16) + chrono::Duration::days(24), "09:00", "10:00", ClassKind::Exam)];
        assert_eq!(next_test_within(&far, day(16), 0, 21), None);
        assert_eq!(next_test_within(&far, day(16), 0, 28).map(|test| test.date), Some(day(16) + chrono::Duration::days(24)));
        let past = vec![test_on(day(10), "09:00", "10:00", ClassKind::CommonTest)];
        assert_eq!(next_test_within(&past, day(16), 0, 28), None);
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
