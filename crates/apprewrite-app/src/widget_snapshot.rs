//! The data the home-screen and lock-screen widgets show, as JSON.
//!
//! The widgets are a separate program that cannot ask the app anything, so the app writes
//! this snapshot (through the platform layer, into the shared app-group folder) whenever it
//! changes. It holds the classes for the next weeks (synced ones and the expected ones the
//! month view shows), the days with a CT or exam, the blue days (holidays and breaks) and the
//! two theme colours, so a widget can draw the next class, a live countdown and a month
//! calendar without the app running.

use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{Value, json};

use crate::academic_calendar::{self as calendar, Tone};
use crate::screens::timetable_month::entries_for;
use apprewrite_api::model::{ClassKind, UiClass};
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

/// How many days ahead of today the snapshot reaches.
pub const DAYS_AHEAD: i64 = 75;

fn rgb(color: egui::Color32) -> u32 {
    (u32::from(color.r()) << 16) | (u32::from(color.g()) << 8) | u32::from(color.b())
}

fn day_text(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

fn class_row(class: &UiClass, expected: bool, test: bool) -> Value {
    let mut row = json!({
        "d": day_text(class.date),
        "s": class.start,
        "e": class.end,
        "n": class.subject.trim(),
        "l": class.location.trim(),
    });
    if expected {
        row["x"] = json!(1);
    }
    if test {
        row["t"] = json!(1);
    }
    row
}

/// The next few Brightspace deadlines (what the filter shows) for Siri to read out. Empty without
/// a calendar link.
fn deadline_rows(state: &AppState, today: NaiveDate) -> Vec<Value> {
    rows_from(&crate::deadlines::snapshot(), state.deadlines_hidden(), today)
}

fn rows_from(snapshot: &crate::deadlines::Snapshot, hidden: &[String], today: NaiveDate) -> Vec<Value> {
    if !snapshot.has_link {
        return Vec::new();
    }
    crate::deadlines::upcoming(&snapshot.items, hidden, today, 25)
        .iter()
        .map(|item| {
            // `w` is the moment it drops off the widget's list (seconds since the epoch): the due
            // time, or the end of the day for an entry with no time of day.
            let due = item.stamp - crate::deadlines::SINGAPORE_OFFSET_SECS;
            json!({
                "d": day_text(item.date()),
                "t": item.time_text(),
                "n": item.title.trim(),
                "k": item.kind.short(),
                "p": item.phase_text(),
                "w": if item.all_day { due + 86_399 } else { due },
            })
        })
        .collect()
}

/// The snapshot for `today`, as JSON text.
pub fn build(state: &AppState, today: NaiveDate) -> String {
    // While "Show CT Timetable" is on only the common tests and exams are shown, as in the
    // Timetable itself: the widgets list no ordinary classes at all.
    let ct_only = state.ct_only();
    let classes = if ct_only { Vec::new() } else { crate::screens::held_classes(state) };
    let show_tentative = state.show_tentative_exams();
    let tests: Vec<UiClass> = state
        .timetable_tests()
        .map(|list| {
            list.tests
                .iter()
                .filter(|test| matches!(test.kind, ClassKind::CommonTest | ClassKind::Exam))
                .filter(|test| show_tentative || !crate::screens::timetable::is_tentative(test))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let first_of_month = today.with_day(1).unwrap_or(today);
    let last = today + Duration::days(DAYS_AHEAD);

    let mut rows: Vec<Value> = Vec::new();
    let mut blue: Vec<String> = Vec::new();
    let mut date = first_of_month;
    while date <= last {
        if calendar::tone(date) == Tone::Holiday {
            blue.push(day_text(date));
        }
        if date >= today {
            let mut entries = entries_for(&classes, date, today);
            if let Some(list) = state.timetable_tests() {
                entries.retain(|entry| !crate::screens::timetable_month::is_listed_ct(&entry.class, list));
            }
            rows.extend(
                entries
                    .iter()
                    .map(|entry| class_row(&entry.class, entry.expected, false)),
            );
        }
        date += Duration::days(1);
    }
    // Days this month that have already passed still get their dots on the calendar.
    for past in 0..today.day0() as i64 {
        let day = first_of_month + Duration::days(past);
        rows.extend(
            classes
                .iter()
                .filter(|class| class.date == day && matches!(class.kind, ClassKind::Ipl | ClassKind::Oal))
                .map(|class| class_row(class, false, false)),
        );
    }
    rows.extend(
        tests
            .iter()
            .filter(|test| test.date >= first_of_month && test.date <= last)
            .map(|test| class_row(test, false, true)),
    );

    // For iPhone search. Empty until the live module list has been read.
    let modules: Vec<Value> = if state.is_logged_in() && state.is_live() {
        state
            .view()
            .modules
            .iter()
            .map(|module| json!({ "i": module.id, "c": module.code, "n": module.name }))
            .collect()
    } else {
        Vec::new()
    };

    json!({
        "v": 1,
        "modules": modules,
        "who": state.account_key(),
        "deadlines": deadline_rows(state, today),
        "today": day_text(today),
        "signed_in": state.is_logged_in(),
        "nickname": state.nickname(),
        "hero": rgb(theme::palette().hero_fill()),
        "primary": rgb(theme::primary()),
        "danger": rgb(theme::danger()),
        "classes": rows,
        "blue": blue,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        AppState::new(Some(std::env::temp_dir().join("npgo-widget-snapshot-test")))
    }

    #[test]
    fn the_snapshot_has_the_fields_the_widgets_read() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let value: Value = serde_json::from_str(&build(&state(), today)).unwrap();
        assert_eq!(value["v"], 1);
        assert_eq!(value["today"], "2026-12-16");
        assert_eq!(value["signed_in"], false);
        assert!(value["hero"].as_u64().is_some());
        assert!(value["primary"].as_u64().is_some());
        assert!(value["danger"].as_u64().is_some());
        assert!(value["classes"].as_array().is_some());
        // 21 Dec 2026 starts the semester break and Christmas is a public holiday.
        let blue = value["blue"].as_array().unwrap();
        assert!(blue.iter().any(|day| day == "2026-12-25"));
        assert!(blue.iter().any(|day| day == "2026-12-22"));
        assert!(!blue.iter().any(|day| day == "2026-12-16"));
        // The calendar widget draws the whole month, so the blue days start on the 1st.
        let first_blue = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        assert!(first_blue <= today);
    }

    #[test]
    fn the_deadlines_for_siri_are_the_visible_upcoming_ones() {
        use crate::deadlines::{Deadline, Kind, Phase, Snapshot};
        let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let at = |day: u32, title: &str, kind: Kind, phase: Phase| Deadline {
            uid: format!("{title}{day}"),
            title: title.to_owned(),
            course: String::new(),
            kind,
            phase,
            stamp: NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(23, 59, 0).unwrap().and_utc().timestamp(),
            all_day: false,
        };
        let items = vec![
            at(20, "Already past", Kind::Assignment, Phase::Due),
            at(23, "Essay 2", Kind::Assignment, Phase::Due),
            at(24, "Quiz 4 opens", Kind::Quiz, Phase::Opens),
            at(26, "Chapter 5 Quiz", Kind::Quiz, Phase::Closes),
        ];
        let snapshot = Snapshot { items: std::sync::Arc::new(items), has_link: true, ..Default::default() };
        let rows = rows_from(&snapshot, &crate::deadlines::default_hidden(), today);
        let titles: Vec<&str> = rows.iter().map(|row| row["n"].as_str().unwrap()).collect();
        assert_eq!(titles, ["Essay 2", "Chapter 5 Quiz"], "past and hidden ones are left out");
        assert_eq!(rows[0]["d"], "2026-12-23");
        assert_eq!(rows[0]["t"], "11:59 PM");
        assert_eq!(rows[0]["k"], "Assignment");
        assert_eq!(rows[0]["p"], "Due");
        assert_eq!(rows[1]["p"], "Closes");
        assert_eq!(rows[0]["w"], at(23, "x", Kind::Assignment, Phase::Due).stamp - 8 * 3600);
        let without_link = Snapshot { has_link: false, ..snapshot };
        assert!(rows_from(&without_link, &[], today).is_empty());
    }

    #[test]
    fn only_tests_and_exams_are_listed_while_the_ct_timetable_is_on() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let mut state = state();
        state.set_ct_only(true);
        let value: Value = serde_json::from_str(&build(&state, today)).unwrap();
        assert!(
            value["classes"].as_array().unwrap().iter().all(|row| row["t"] == 1),
            "no ordinary class may reach the widgets in CT mode"
        );
    }

    #[test]
    fn the_snapshot_reaches_the_end_of_the_window_and_no_further() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let value: Value = serde_json::from_str(&build(&state(), today)).unwrap();
        let last = (today + Duration::days(DAYS_AHEAD)).format("%Y-%m-%d").to_string();
        assert!(value["blue"].as_array().unwrap().iter().all(|day| day.as_str().unwrap() <= last.as_str()));
    }
}
