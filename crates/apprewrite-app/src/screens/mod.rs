//! Screen modules and dispatch.

mod attendance;
pub(crate) mod deadlines;
mod library;
mod map;
pub(crate) mod balance;
mod diagnostics;
mod ecard;
mod exams;
mod gpa;
mod home;
mod login;
mod mc;
mod modules;
mod more;
mod notifications;
mod settings;
pub(crate) mod timetable;
pub(crate) mod timetable_month;

pub use timetable::timetable_bar_colors;

use egui::Ui;

/// Attendance colour bands shared by every attendance surface (module list,
/// module detail, and the attendance screen): green from 80%, the theme colour
/// in the 70–79% band, and red below the 70% grade cap.
pub(crate) fn attendance_accent(percentage: f64) -> egui::Color32 {
    use apprewrite_theme as theme;
    if percentage >= 80.0 {
        theme::success()
    } else if percentage >= apprewrite_api::model::ATTENDANCE_CAP_PERCENT {
        theme::accent()
    } else {
        theme::danger()
    }
}

use crate::widgets;
use apprewrite_api::Screen;
use apprewrite_service::state::AppState;

/// Render the default body for the current screen. Returns a navigation
/// request; the override registry is responsible for applying it exactly once.
pub(crate) fn default_ui(
    ui: &mut Ui,
    state: &mut AppState,
    barcode: &mut widgets::BarcodeCache,
) -> Option<Screen> {
    match state.screen().clone() {
        // On iOS these are drawn by UIKit above the app (Settings, Themes, the campus map, Exam
        // results and Balance); the page they were opened from stays underneath so the swipe
        // back out of them has something to reveal.
        Screen::Settings
        | Screen::Colors
        | Screen::Map
        | Screen::Exams
        | Screen::Balance
        | Screen::Cca
        | Screen::Notifications
        | Screen::NotificationDetail(_)
            if crate::native_settings::is_native_screen(state.screen()) =>
        {
            // The page underneath is the one the native screen was opened from (the Maps pill on
            // Home, a class sheet over the Timetable, Settings on More...), so what slides away
            // or is swiped back to is the page you came from, not always More.
            match crate::native_settings::page_under(state) {
                Screen::Home => {
                    let _ = home::ui(ui, state, barcode);
                }
                Screen::Timetable => {
                    let _ = timetable::ui(ui, state);
                }
                Screen::Modules => {
                    let _ = modules::ui(ui, state);
                }
                Screen::Library => {
                    let _ = library::ui(ui, state);
                }
                _ => {
                    let _ = more::ui(ui, state, barcode);
                }
            }
            None
        }
        Screen::Login => login::ui(ui, state),
        Screen::Home => home::ui(ui, state, barcode),
        Screen::Timetable => timetable::ui(ui, state),
        Screen::Modules => modules::ui(ui, state),
        Screen::Library => library::ui(ui, state),
        Screen::ModuleClasses(id) => modules::classes(ui, state, &id),
        Screen::Attendance => attendance::ui(ui, state),
        Screen::ECard => ecard::ui(ui, state, barcode),
        Screen::Notifications => notifications::ui(ui, state),
        Screen::NotificationDetail(id) => notifications::detail(ui, state, id),
        Screen::Exams => exams::ui(ui, state),
        Screen::Gpa => gpa::ui(ui, state),
        Screen::Balance => balance::ui(ui, state),
        // CCA Points is drawn by UIKit on iPhone only; elsewhere More stays.
        Screen::Cca => more::ui(ui, state, barcode),
        Screen::McList => mc::list(ui, state),
        Screen::McDetail => mc::detail(ui, state),
        Screen::McSubmit => mc::submit(ui, state),
        Screen::More => more::ui(ui, state, barcode),
        Screen::Settings => settings::ui(ui, state),
        Screen::Colors => settings::colors(ui, state),
        Screen::Map => map::ui(ui, state),
        Screen::Diagnostics => diagnostics::ui(ui, state),
    }
}

/// A page this wide (only an iPad held sideways gives one) is laid out in two columns.
pub(crate) const TWO_COLUMNS_FROM: f32 = 800.0;

/// Two columns side by side, each laid out like a page of its own. `draw` is called with 0 for
/// the left one and 1 for the right one.
pub(crate) fn two_columns(ui: &mut Ui, mut draw: impl FnMut(&mut Ui, usize)) {
    const GAP: f32 = 18.0;
    let width = ((ui.available_width() - GAP) / 2.0).floor();
    let top = ui.cursor().min;
    let mut bottom = top.y;
    for index in 0..2 {
        let left = top.x + index as f32 * (width + GAP);
        let rect = egui::Rect::from_min_max(
            egui::pos2(left, top.y),
            egui::pos2(left + width, ui.max_rect().bottom().max(top.y + 1.0)),
        );
        let mut column = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("column", index))
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        column.set_width(width);
        draw(&mut column, index);
        bottom = bottom.max(column.min_rect().bottom());
    }
    ui.advance_cursor_after_rect(egui::Rect::from_min_max(
        top,
        egui::pos2(top.x + width * 2.0 + GAP, bottom),
    ));
}

/// The colour of everything that marks a common test or exam: the student's own pick from
/// Settings → Themes, else the theme's red.
pub(crate) fn ct_color(state: &AppState) -> egui::Color32 {
    state.ct_color().map_or_else(apprewrite_theme::danger, |rgb| {
        egui::Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    })
}

/// The classes that are really held. In a CT week there are no lessons (the school's timetable
/// still lists them), so while "Show CT Timetable" is on the ordinary classes of such a week are
/// left out, exactly as the Timetable's CT view leaves them out. Tests and classes the student
/// added by hand stay.
/// "today at 14:03", "yesterday at 14:03" or "on Mon 21 Dec at 14:03" for a saved copy.
pub(crate) fn saved_text(saved_at: i64) -> String {
    use chrono::TimeZone;
    let Some(when) = chrono::Local.timestamp_opt(saved_at, 0).single() else {
        return "earlier".to_owned();
    };
    let today = chrono::Local::now().date_naive();
    let day = when.date_naive();
    let time = when.format("%H:%M");
    if day == today {
        format!("today at {time}")
    } else if day == today - chrono::Duration::days(1) {
        format!("yesterday at {time}")
    } else {
        format!("on {} at {time}", when.format("%a %-d %b"))
    }
}

/// The strip at the top of Home and the Timetable in offline mode: what is shown, and a way back.
pub(crate) fn offline_banner(ui: &mut Ui, state: &mut AppState) {
    use apprewrite_theme as theme;
    let Some(saved) = state.offline_notice() else {
        return;
    };
    let title = if state.is_offline() { "Offline" } else { "No connection" };
    let detail = match saved {
        Some(saved_at) => format!("Showing the timetable saved {}.", saved_text(saved_at)),
        None => "No saved timetable yet. One is kept after it loads online.".to_owned(),
    };
    widgets::card(ui, |ui| {
        ui.label(
            egui::RichText::new(title)
                .font(theme::font_semi(15.0))
                .color(theme::text_strong()),
        );
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(detail)
                    .font(theme::font_body(12.5))
                    .color(theme::muted()),
            )
            .wrap(),
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(122.0, 34.0), egui::Sense::hover());
            if widgets::glass_chip_at(
                ui,
                "offline_reconnect",
                rect,
                "Reconnect",
                "arrow.clockwise",
                None,
            ) {
                state.reconnect();
            }
            ui.add_space(6.0);
            if state.is_reconnecting() {
                crate::loaders::spinner(ui, 20.0, theme::muted());
            } else if let Some(reason) = state.connection_reason() {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(reason)
                            .font(theme::font_body(12.5))
                            .color(theme::muted()),
                    )
                    .wrap(),
                );
            }
        });
    });
    ui.add_space(10.0);
}

pub(crate) fn held_classes(state: &AppState) -> Vec<apprewrite_api::model::UiClass> {
    let classes = state.home_classes();
    match state.timetable_tests() {
        Some(list) if state.ct_only() => without_ct_week_lessons(classes, list),
        _ => classes,
    }
}

pub(crate) fn without_ct_week_lessons(
    classes: Vec<apprewrite_api::model::UiClass>,
    list: &apprewrite_api::model::TimetableTests,
) -> Vec<apprewrite_api::model::UiClass> {
    use apprewrite_api::model::ClassKind;
    use chrono::Datelike;
    let monday_of = |date: chrono::NaiveDate| {
        date - chrono::Duration::days(i64::from(date.weekday().num_days_from_monday()))
    };
    let ct_weeks: std::collections::HashSet<chrono::NaiveDate> = list
        .tests
        .iter()
        .filter(|test| test.kind == ClassKind::CommonTest)
        .map(|test| monday_of(test.date))
        .collect();
    if ct_weeks.is_empty() {
        return classes;
    }
    classes
        .into_iter()
        .filter(|class| {
            // The school's board may tag its stray lessons of a CT week as tests too, so any
            // row of those kinds goes unless the student's own CT list names it.
            !matches!(class.kind, ClassKind::Ipl | ClassKind::Oal | ClassKind::CommonTest)
                || !ct_weeks.contains(&monday_of(class.date))
                || timetable_month::is_listed_ct(class, list)
        })
        .collect()
}

/// Controls a page keeps fixed above its scrolling body (drawn before the scroll area, so
/// native glass controls in it never have to follow scrolling content).
pub(crate) fn pinned_ui(ui: &mut Ui, state: &mut AppState) {
    // The Timetable's header also stays up under a native page opened from it (the map from a
    // class sheet), so the page behind is whole.
    let under_native = crate::native_settings::is_native_screen(state.screen())
        && crate::native_settings::page_under(state) == Screen::Timetable;
    if matches!(state.screen(), Screen::Timetable) || under_native {
        widgets::set_pinned(true);
        timetable::pinned(ui, state);
        widgets::set_pinned(false);
    }
}

pub fn unread_count(state: &AppState) -> usize {
    state
        .view()
        .notifications
        .iter()
        .filter(|notification| {
            !notification.opened
                && !notification.acknowledged
                && !state.is_notification_acknowledged(notification.id)
        })
        .count()
}

/// Mandatory/security items keep their own action-required styling; this is
/// separate from the unread badge count.
pub fn action_required_count(state: &AppState) -> usize {
    state
        .view()
        .notifications
        .iter()
        .filter(|notification| {
            notification.mandatory
                && !notification.acknowledged
                && !state.is_notification_acknowledged(notification.id)
        })
        .count()
}

/// Open the QR scanner from the Home class card. The page stays as it is: leaving the camera
/// without a scan returns to it, and the result page opens only once a code was scanned.
pub fn scan_attendance(state: &mut AppState) {
    attendance::launch_scanner(state);
}

/// Shared status strip. Only real notices are shown; the old live-mode pill
/// duplicated what every screen already is. Diagnostic notices are hidden
/// unless the persisted Settings toggle is on.
pub fn banner(ui: &mut Ui, state: &AppState) {
    for note in visible_notices(state) {
        widgets::notice(ui, note);
    }
}

/// Notice lines that the current diagnostic preference allows. Kept separate
/// from rendering so the visibility rule has a direct test.
pub fn visible_notices(state: &AppState) -> Vec<&str> {
    if !state.show_diagnostics() {
        return Vec::new();
    }
    state
        .view()
        .notices
        .iter()
        .map(String::as_str)
        .filter(|note| !is_redundant_notice(note))
        .collect()
}

/// Bottom diagnostic status line for normal screens. Diagnostics off means the
/// routine "OK"/"returned 0" chatter is not rendered; `state.log()` and the
/// Diagnostics screen keep the complete record, and `error_banner` still
/// surfaces real errors.
pub fn status(ui: &mut Ui, state: &AppState) {
    if let Some(text) = visible_status(state) {
        widgets::status(ui, text);
    }
}

pub fn visible_status(state: &AppState) -> Option<&str> {
    state.show_diagnostics().then_some(state.status())
}

fn is_redundant_notice(note: &str) -> bool {
    note.starts_with("Live eCard: photo bytes")
}

/// Honest empty-state copy that distinguishes "not loaded" from "nothing there"
/// without telling the user about a refresh control that no longer exists.
pub fn empty_hint(source: &apprewrite_api::view::DataView, what: &str) -> String {
    match source {
        apprewrite_api::view::DataView::Live => format!("No live {what} available yet."),
        apprewrite_api::view::DataView::Empty => format!("No {what} available."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Isolate state tests from the developer's persisted desktop profile so
    /// preferences written by one test can never change another test's launch.
    fn fresh_state(tag: &str) -> AppState {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("apprewrite-screens-{tag}-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        AppState::new(Some(dir))
    }

    #[test]
    fn attendance_colour_bands_are_standardised() {
        use apprewrite_theme as theme;

        assert_eq!(attendance_accent(100.0), theme::success());
        assert_eq!(attendance_accent(80.0), theme::success());
        assert_eq!(attendance_accent(79.9), theme::accent());
        assert_eq!(attendance_accent(70.0), theme::accent());
        assert_eq!(attendance_accent(69.9), theme::danger());
    }

    #[test]
    fn diagnostic_preference_controls_notices_and_status() {
        let mut state = fresh_state("diagnostics");
        state.seed_notice("server returned 0 classes");
        assert!(visible_notices(&state).is_empty());
        assert!(visible_status(&state).is_none());
        state.set_show_diagnostics(true);
        assert_eq!(visible_notices(&state), vec!["server returned 0 classes"]);
        assert_eq!(visible_status(&state), Some(state.status()));
    }

    #[test]
    fn unread_count_uses_opened_and_acknowledged_state() {
        use apprewrite_api::model::{NotifKind, UiNotification};

        fn notification(
            id: i64,
            opened: bool,
            acknowledged: bool,
            mandatory: bool,
        ) -> UiNotification {
            UiNotification {
                id,
                title: format!("Notice {id}"),
                body: String::new(),
                kind: NotifKind::Notification,
                date: "2026-11-25".to_owned(),
                mandatory,
                opened,
                acknowledged,
                poll: None,
            }
        }

        let mut state = fresh_state("unread");
        state.seed_notifications(vec![
            notification(1, false, false, false),
            notification(2, true, false, false),
            notification(3, false, true, false),
            notification(4, false, false, true),
        ]);
        assert_eq!(unread_count(&state), 2, "unopened and unacknowledged");
        assert_eq!(action_required_count(&state), 1);

        // A local acknowledgement removes it from both counts immediately.
        state.acknowledge_notification(4);
        assert_eq!(unread_count(&state), 1);
        assert_eq!(action_required_count(&state), 0);
    }
}
