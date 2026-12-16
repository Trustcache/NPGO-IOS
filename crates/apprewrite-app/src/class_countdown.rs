//! The countdown that goes on the Lock Screen and in the Dynamic Island for the last three
//! minutes before a class (an iOS Live Activity, drawn by the widget extension).
//!
//! This file only decides *whether* there is one and *what it says*; Swift shows it. The
//! countdown belongs to a class that is about to start and has not been checked into: once the
//! attendance is taken (the QR scanned) it goes away, and it never shows for a class already
//! marked.

use chrono::{DateTime, Local, NaiveTime, TimeZone};
use serde_json::json;

use apprewrite_api::model::{UiClass, clock_minutes};

/// How long before the class the countdown appears.
pub const LEAD_SECONDS: i64 = 180;

/// The class the countdown is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Countdown {
    /// Identifies the class (and its day), so a new class gets a new countdown.
    pub key: String,
    pub subject: String,
    pub location: String,
    /// When the class starts, in seconds since the Unix epoch.
    pub start: i64,
}

impl Countdown {
    /// What Swift reads: one JSON object. An empty string means no countdown.
    pub fn to_json(&self) -> String {
        json!({
            "key": self.key,
            "subject": self.subject,
            "location": self.location,
            "start": self.start,
        })
        .to_string()
    }
}

/// When `class` starts, to the minute its time says.
fn start_of(class: &UiClass) -> Option<DateTime<Local>> {
    let minutes = clock_minutes(&class.start)?;
    let time = NaiveTime::from_hms_opt(minutes / 60, minutes % 60, 0)?;
    Local.from_local_datetime(&class.date.and_time(time)).earliest()
}

/// The class that starts within [`LEAD_SECONDS`] from `now` and has not been marked, the soonest
/// first. `marked` says whether attendance was already taken for a class.
pub fn due(classes: &[UiClass], now: DateTime<Local>, marked: impl Fn(&UiClass) -> bool) -> Option<Countdown> {
    classes
        .iter()
        .filter_map(|class| start_of(class).map(|start| (class, start)))
        .filter(|(_, start)| {
            let ahead = (*start - now).num_seconds();
            ahead > 0 && ahead <= LEAD_SECONDS
        })
        .filter(|(class, _)| !marked(class))
        .min_by(|(a, a_start), (b, b_start)| a_start.cmp(b_start).then_with(|| a.subject.cmp(&b.subject)))
        .map(|(class, start)| Countdown {
            key: format!("{}|{}|{}", class.date, class.start.trim(), class.key),
            subject: class.subject.trim().to_owned(),
            location: class.location.trim().to_owned(),
            start: start.timestamp(),
        })
}

/// Seconds until the first moment a countdown could appear (three minutes before the soonest class
/// that is still ahead), or `None` when no class is ahead. It says when the app has to look again.
pub fn seconds_until_window(classes: &[UiClass], now: DateTime<Local>) -> Option<i64> {
    classes
        .iter()
        .filter_map(start_of)
        .map(|start| (start - now).num_seconds() - LEAD_SECONDS)
        .filter(|wait| *wait > -LEAD_SECONDS)
        .min()
        .map(|wait| wait.max(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use apprewrite_api::model::ClassKind;
    use chrono::NaiveDate;

    fn at(hour: u32, minute: u32, second: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 12, 17, hour, minute, second)
            .earliest()
            .unwrap()
    }

    fn class(subject: &str, start: &str) -> UiClass {
        UiClass {
            key: format!("{subject}-{start}"),
            date: NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(),
            subject: subject.to_owned(),
            location: " Blk 8 #06-04 ".to_owned(),
            start: start.to_owned(),
            end: "16:00".to_owned(),
            kind: ClassKind::Ipl,
            seat: String::new(),
            module_id: String::new(),
            repeat_weekly: false,
        }
    }

    #[test]
    fn the_countdown_starts_exactly_three_minutes_before_and_stops_at_the_start() {
        let classes = vec![class("AC CIRCUITS", "14:00")];
        let none = |_: &UiClass| false;
        assert_eq!(due(&classes, at(13, 56, 59), none), None, "4 minutes 1 second before: not yet");
        let at_window = due(&classes, at(13, 57, 0), none).expect("three minutes before");
        assert_eq!(at_window.subject, "AC CIRCUITS");
        assert_eq!(at_window.location, "Blk 8 #06-04", "trimmed");
        assert_eq!(at_window.start, at(14, 0, 0).timestamp());
        assert!(due(&classes, at(13, 59, 59), none).is_some(), "the last second still counts down");
        assert_eq!(due(&classes, at(14, 0, 0), none), None, "gone when the class starts");
        assert_eq!(due(&classes, at(14, 20, 0), none), None);
    }

    #[test]
    fn no_countdown_once_the_attendance_is_taken() {
        let classes = vec![class("AC CIRCUITS", "14:00")];
        assert!(due(&classes, at(13, 58, 0), |_| false).is_some());
        assert_eq!(due(&classes, at(13, 58, 0), |_| true), None, "scanned: nothing to count down to");
        // Only the marked class is left out.
        let two = vec![class("AC CIRCUITS", "14:00"), class("EM2", "14:01")];
        let countdown = due(&two, at(13, 58, 0), |class| class.subject == "AC CIRCUITS").unwrap();
        assert_eq!(countdown.subject, "EM2");
    }

    #[test]
    fn the_soonest_unmarked_class_gets_the_countdown_and_a_new_class_a_new_key() {
        let classes = vec![class("EM2", "14:02"), class("AC CIRCUITS", "14:00")];
        let first = due(&classes, at(13, 58, 30), |_| false).unwrap();
        assert_eq!(first.subject, "AC CIRCUITS");
        let other_day = UiClass { date: NaiveDate::from_ymd_opt(2026, 12, 18).unwrap(), ..classes[1].clone() };
        let again = due(&[other_day], Local.with_ymd_and_hms(2026, 12, 18, 13, 58, 0).earliest().unwrap(), |_| false).unwrap();
        assert_ne!(first.key, again.key);
        // A class with no readable time is never counted down to.
        assert_eq!(due(&[class("X", "soon")], at(13, 58, 0), |_| false), None);
    }

    #[test]
    fn the_json_carries_what_the_widget_shows() {
        let countdown = due(&[class("AC CIRCUITS", "14:00")], at(13, 58, 0), |_| false).unwrap();
        let value: serde_json::Value = serde_json::from_str(&countdown.to_json()).unwrap();
        assert_eq!(value["subject"], "AC CIRCUITS");
        assert_eq!(value["location"], "Blk 8 #06-04");
        assert_eq!(value["start"], at(14, 0, 0).timestamp());
        assert!(value["key"].as_str().unwrap().contains("2026-12-17"));
    }

    #[test]
    fn the_app_knows_when_to_look_again() {
        let classes = vec![class("AC CIRCUITS", "14:00")];
        // From 13:00 the window opens in 57 minutes.
        assert_eq!(seconds_until_window(&classes, at(13, 0, 0)), Some(57 * 60));
        // Inside the window: look now.
        assert_eq!(seconds_until_window(&classes, at(13, 58, 0)), Some(0));
        // After the class started there is nothing ahead.
        assert_eq!(seconds_until_window(&classes, at(14, 5, 0)), None);
        assert_eq!(seconds_until_window(&[], at(13, 0, 0)), None);
    }
}
