//! The countdown that goes on the Lock Screen and in the Dynamic Island while a class's
//! attendance can still be taken (an iOS Live Activity, drawn by the widget extension).
//!
//! A class gives a 4 minute 59 second window from its start: a 9:00 class can be scanned in up to
//! 9:04:59. The countdown starts when the class starts, at 4:59, and runs down to 0:00 at the end
//! of that window.
//!
//! This file only decides *whether* there is one and *what it says*; Swift shows it. The
//! countdown belongs to a class that has started and has not been checked into: once the
//! attendance is taken (the QR scanned) it goes away, and it never shows for a class already
//! marked.

use chrono::{DateTime, Local, NaiveTime, TimeZone};
use serde_json::json;

use apprewrite_api::model::{UiClass, clock_minutes};

/// How long after a class starts its attendance can still be taken: 4 minutes 59 seconds.
pub const WINDOW_SECONDS: i64 = 4 * 60 + 59;

/// The class the countdown is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Countdown {
    /// Identifies the class (and its day), so a new class gets a new countdown.
    pub key: String,
    pub subject: String,
    pub location: String,
    /// When the attendance window closes (the class start plus [`WINDOW_SECONDS`]), in seconds
    /// since the Unix epoch. The countdown runs down to this moment.
    pub deadline: i64,
}

impl Countdown {
    /// What Swift reads: one JSON object. An empty string means no countdown.
    pub fn to_json(&self) -> String {
        json!({
            "key": self.key,
            "subject": self.subject,
            "location": self.location,
            "deadline": self.deadline,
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

/// The class whose attendance window is open at `now` (it started less than [`WINDOW_SECONDS`]
/// ago) and has not been marked, the earliest first. `marked` says whether attendance was
/// already taken for a class.
pub fn due(classes: &[UiClass], now: DateTime<Local>, marked: impl Fn(&UiClass) -> bool) -> Option<Countdown> {
    classes
        .iter()
        .filter_map(|class| start_of(class).map(|start| (class, start)))
        .filter(|(_, start)| {
            let since = (now - *start).num_milliseconds();
            (0..WINDOW_SECONDS * 1000).contains(&since)
        })
        .filter(|(class, _)| !marked(class))
        .min_by(|(a, a_start), (b, b_start)| a_start.cmp(b_start).then_with(|| a.subject.cmp(&b.subject)))
        .map(|(class, start)| Countdown {
            key: format!("{}|{}|{}", class.date, class.start.trim(), class.key),
            subject: class.subject.trim().to_owned(),
            location: class.location.trim().to_owned(),
            deadline: start.timestamp() + WINDOW_SECONDS,
        })
}

/// Seconds until the first moment a countdown could appear (the start of the soonest class whose
/// window has not closed and that is not marked), or `None` when there is none. It says when the
/// app has to look again; `0` means a window is open now.
pub fn seconds_until_window(
    classes: &[UiClass],
    now: DateTime<Local>,
    marked: impl Fn(&UiClass) -> bool,
) -> Option<i64> {
    classes
        .iter()
        .filter(|class| !marked(class))
        .filter_map(start_of)
        .map(|start| (start - now).num_seconds())
        .filter(|wait| *wait > -WINDOW_SECONDS)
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
    fn the_countdown_starts_when_the_class_starts_and_lasts_4_59() {
        let classes = vec![class("AC CIRCUITS", "14:00")];
        let none = |_: &UiClass| false;
        assert_eq!(due(&classes, at(13, 59, 59), none), None, "not before the class starts");
        let at_start = due(&classes, at(14, 0, 0), none).expect("the class has started");
        assert_eq!(at_start.subject, "AC CIRCUITS");
        assert_eq!(at_start.location, "Blk 8 #06-04", "trimmed");
        assert_eq!(
            at_start.deadline,
            at(14, 4, 59).timestamp(),
            "a 14:00 class can be scanned in up to 14:04:59"
        );
        assert_eq!(at_start.deadline - at(14, 0, 0).timestamp(), 299, "4 minutes 59 seconds at the start");
        assert!(due(&classes, at(14, 4, 58), none).is_some(), "still counting a second before the end");
        assert_eq!(due(&classes, at(14, 4, 59), none), None, "gone when the window closes");
        assert_eq!(due(&classes, at(14, 20, 0), none), None);
    }

    #[test]
    fn no_countdown_once_the_attendance_is_taken() {
        let classes = vec![class("AC CIRCUITS", "14:00")];
        assert!(due(&classes, at(14, 1, 0), |_| false).is_some());
        assert_eq!(due(&classes, at(14, 1, 0), |_| true), None, "scanned: nothing to count down to");
        // Only the marked class is left out.
        let two = vec![class("AC CIRCUITS", "14:00"), class("EM2", "14:01")];
        let countdown = due(&two, at(14, 2, 0), |class| class.subject == "AC CIRCUITS").unwrap();
        assert_eq!(countdown.subject, "EM2");
    }

    #[test]
    fn the_earliest_open_unmarked_class_gets_the_countdown_and_a_new_class_a_new_key() {
        let classes = vec![class("EM2", "14:02"), class("AC CIRCUITS", "14:00")];
        let first = due(&classes, at(14, 2, 30), |_| false).unwrap();
        assert_eq!(first.subject, "AC CIRCUITS");
        let other_day = UiClass { date: NaiveDate::from_ymd_opt(2026, 12, 18).unwrap(), ..classes[1].clone() };
        let again = due(&[other_day], Local.with_ymd_and_hms(2026, 12, 18, 14, 1, 0).earliest().unwrap(), |_| false).unwrap();
        assert_ne!(first.key, again.key);
        // A class with no readable time is never counted down to.
        assert_eq!(due(&[class("X", "soon")], at(14, 1, 0), |_| false), None);
    }

    #[test]
    fn the_json_carries_what_the_widget_shows() {
        let countdown = due(&[class("AC CIRCUITS", "14:00")], at(14, 1, 0), |_| false).unwrap();
        let value: serde_json::Value = serde_json::from_str(&countdown.to_json()).unwrap();
        assert_eq!(value["subject"], "AC CIRCUITS");
        assert_eq!(value["location"], "Blk 8 #06-04");
        assert_eq!(value["deadline"], at(14, 4, 59).timestamp());
        assert!(value["key"].as_str().unwrap().contains("2026-12-17"));
    }

    #[test]
    fn the_app_knows_when_to_look_again() {
        let classes = vec![class("AC CIRCUITS", "14:00")];
        let none = |_: &UiClass| false;
        // From 13:00 the window opens, with the class, in an hour.
        assert_eq!(seconds_until_window(&classes, at(13, 0, 0), none), Some(60 * 60));
        // Inside the window: look now.
        assert_eq!(seconds_until_window(&classes, at(14, 2, 0), none), Some(0));
        // After the window closed there is nothing ahead.
        assert_eq!(seconds_until_window(&classes, at(14, 5, 0), none), None);
        assert_eq!(seconds_until_window(&[], at(13, 0, 0), none), None);
        // A marked class never needs a look.
        assert_eq!(seconds_until_window(&classes, at(14, 2, 0), |_| true), None);
    }
}
