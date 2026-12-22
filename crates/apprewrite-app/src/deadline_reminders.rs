//! Notifications for Brightspace deadlines.
//!
//! The planner is pure: from the deadlines, the student's notification switches and the time now
//! it lists the reminders to schedule (a day before and an hour before, each switchable, for the
//! kinds of deadline the student chose). The app hands the list to the platform, which replaces
//! the ones it set before, so a changed or removed deadline never leaves a stale reminder.

use apprewrite_platform::PlannedReminder;
use apprewrite_service::NotificationPrefs;

use crate::deadlines::{Deadline, Kind, Phase, SINGAPORE_OFFSET_SECS};

const HOUR_MS: i64 = 3_600_000;
/// iOS keeps 64 pending notifications per app, and the lesson reminders use some of them.
const MAX_REMINDERS: usize = 30;
/// Nothing is scheduled further ahead than this: the feed changes before then.
const HORIZON_MS: i64 = 45 * 24 * HOUR_MS;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lead {
    Day,
    Hour,
}

/// Whether the student wants reminders for this sort of deadline.
fn wants_kind(kind: Kind, prefs: &NotificationPrefs) -> bool {
    match kind {
        Kind::Assignment => prefs.deadline_assignments,
        Kind::Quiz => prefs.deadline_quizzes,
        Kind::Test => prefs.deadline_tests,
        Kind::ETest => prefs.deadline_etests,
        Kind::Discussion => prefs.deadline_discussions,
        Kind::Task | Kind::Other => false,
    }
}

/// FNV-1a over a stable key, as a positive 31-bit id.
fn request_code(key: &str) -> i32 {
    let mut hash = 0x811c_9dc5_u32;
    for byte in key.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let code = (hash & 0x7fff_ffff) as i32;
    if code == 0 { 1 } else { code }
}

/// When the reminder should ring (milliseconds since the epoch), and the words for it.
fn when_and_title(item: &Deadline, lead: Lead) -> (i64, String) {
    let verb = if item.phase == Phase::Closes { "Closes" } else { "Due" };
    // `stamp` is Singapore time written as if it were UTC.
    let at_ms = (item.stamp - SINGAPORE_OFFSET_SECS) * 1000;
    if item.all_day {
        // No time of day: a day before at 9 am, and the morning itself at 8 am.
        return match lead {
            Lead::Day => (at_ms - 15 * HOUR_MS, format!("{verb} tomorrow")),
            Lead::Hour => (at_ms + 8 * HOUR_MS, format!("{verb} today")),
        };
    }
    match lead {
        Lead::Day => (at_ms - 24 * HOUR_MS, format!("{verb} in 1 day")),
        Lead::Hour => (at_ms - HOUR_MS, format!("{verb} in 1 hour")),
    }
}

fn body(item: &Deadline) -> String {
    let mut text = format!("{}: {}", item.kind.short(), item.title.trim());
    let course = item.course.trim();
    if !course.is_empty() {
        text.push_str(" · ");
        text.push_str(course);
    }
    let time = item.time_text();
    if !time.is_empty() {
        text.push_str(" · ");
        text.push_str(&time);
    }
    text
}

/// The reminders to have scheduled at `now_ms`, soonest first.
pub fn plan(items: &[Deadline], prefs: &NotificationPrefs, now_ms: i64) -> Vec<PlannedReminder> {
    if !prefs.deadlines {
        return Vec::new();
    }
    let mut seen = std::collections::HashSet::new();
    let mut reminders: Vec<PlannedReminder> = Vec::new();
    for item in items {
        if !matches!(item.phase, Phase::Due | Phase::Closes) || !wants_kind(item.kind, prefs) {
            continue;
        }
        for (lead, wanted) in [(Lead::Day, prefs.deadline_day), (Lead::Hour, prefs.deadline_hour)] {
            if !wanted {
                continue;
            }
            let (trigger, title) = when_and_title(item, lead);
            if trigger <= now_ms || trigger > now_ms + HORIZON_MS {
                continue;
            }
            let key = format!("dl:{}|{}|{}", item.uid, item.stamp, if lead == Lead::Day { "day" } else { "hour" });
            if !seen.insert(key.clone()) {
                continue;
            }
            reminders.push(PlannedReminder {
                request_code: request_code(&key),
                dedupe_key: key,
                title,
                body: body(item),
                trigger_at_millis: trigger,
                lesson_at_millis: (item.stamp - SINGAPORE_OFFSET_SECS) * 1000,
            });
        }
    }
    reminders.sort_by(|left, right| {
        left.trigger_at_millis
            .cmp(&right.trigger_at_millis)
            .then_with(|| left.dedupe_key.cmp(&right.dedupe_key))
    });
    reminders.truncate(MAX_REMINDERS);
    // Two keys can, very rarely, share a code: keep the first.
    let mut codes = std::collections::HashSet::new();
    reminders.retain(|reminder| codes.insert(reminder.request_code));
    reminders
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deadline(uid: &str, kind: Kind, phase: Phase, stamp: i64, all_day: bool) -> Deadline {
        Deadline {
            uid: uid.to_owned(),
            title: format!("{uid} title"),
            course: "ELEC101".to_owned(),
            kind,
            phase,
            stamp,
            all_day,
        }
    }

    /// 2026-12-30 23:59 Singapore, as the feed's fake-UTC stamp.
    const DUE: i64 = 1_798_675_140;

    fn real_ms(stamp: i64) -> i64 {
        (stamp - SINGAPORE_OFFSET_SECS) * 1000
    }

    #[test]
    fn a_timed_deadline_gets_a_reminder_a_day_and_an_hour_before() {
        let items = vec![deadline("a", Kind::Quiz, Phase::Due, DUE, false)];
        let now = real_ms(DUE) - 48 * HOUR_MS;
        let plan = plan(&items, &NotificationPrefs::default(), now);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].title, "Due in 1 day");
        assert_eq!(plan[0].trigger_at_millis, real_ms(DUE) - 24 * HOUR_MS);
        assert_eq!(plan[1].title, "Due in 1 hour");
        assert_eq!(plan[1].trigger_at_millis, real_ms(DUE) - HOUR_MS);
        assert_eq!(plan[0].body, "Quiz: a title · ELEC101 · 11:59 PM");
        assert_ne!(plan[0].request_code, plan[1].request_code);
    }

    #[test]
    fn a_reminder_already_past_is_not_made() {
        let items = vec![deadline("a", Kind::Quiz, Phase::Due, DUE, false)];
        // Three hours before: the day-before one has gone by, the hour-before one has not.
        let now = real_ms(DUE) - 3 * HOUR_MS;
        let plan = plan(&items, &NotificationPrefs::default(), now);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].title, "Due in 1 hour");
        // After the deadline: nothing.
        assert!(super::plan(&items, &NotificationPrefs::default(), real_ms(DUE) + 1).is_empty());
    }

    #[test]
    fn every_switch_is_honoured() {
        let items = vec![
            deadline("as", Kind::Assignment, Phase::Due, DUE, false),
            deadline("qz", Kind::Quiz, Phase::Closes, DUE + 60, false),
            deadline("ts", Kind::Test, Phase::Due, DUE + 120, false),
            deadline("et", Kind::ETest, Phase::Due, DUE + 180, false),
            deadline("di", Kind::Discussion, Phase::Due, DUE + 240, false),
            deadline("tk", Kind::Task, Phase::Due, DUE + 300, false),
            deadline("op", Kind::Quiz, Phase::Opens, DUE + 360, false),
        ];
        let now = real_ms(DUE) - 48 * HOUR_MS;
        let ids = |prefs: &NotificationPrefs| -> Vec<String> {
            let mut keys: Vec<String> = plan(&items, prefs, now)
                .iter()
                .map(|reminder| reminder.dedupe_key.split('|').next().unwrap().trim_start_matches("dl:").to_owned())
                .collect();
            keys.sort();
            keys.dedup();
            keys
        };
        // Defaults: everything but discussions (and tasks, and "opens" dates, never).
        assert_eq!(ids(&NotificationPrefs::default()), vec!["as", "et", "qz", "ts"]);
        let mut prefs = NotificationPrefs::default();
        prefs.deadline_discussions = true;
        prefs.deadline_tests = false;
        prefs.deadline_etests = false;
        assert_eq!(ids(&prefs), vec!["as", "di", "qz"]);
        prefs.deadlines = false;
        assert!(plan(&items, &prefs, now).is_empty());
        let mut prefs = NotificationPrefs::default();
        prefs.deadline_day = false;
        assert!(plan(&items, &prefs, now).iter().all(|reminder| reminder.title.ends_with("1 hour")));
        prefs.deadline_hour = false;
        assert!(plan(&items, &prefs, now).is_empty());
    }

    #[test]
    fn a_closing_time_says_closes_and_an_all_day_one_has_morning_times() {
        let midnight = DUE - (DUE % 86_400); // 00:00 of that day, fake-UTC
        let items = vec![
            deadline("c", Kind::Quiz, Phase::Closes, DUE, false),
            deadline("d", Kind::Assignment, Phase::Due, midnight, true),
        ];
        let now = real_ms(midnight) - 72 * HOUR_MS;
        let all = plan(&items, &NotificationPrefs::default(), now);
        let closing = all.iter().find(|reminder| reminder.dedupe_key.starts_with("dl:c|")).unwrap();
        assert!(closing.title.starts_with("Closes"));
        let day = all.iter().find(|reminder| reminder.title == "Due tomorrow").unwrap();
        assert_eq!(day.trigger_at_millis, real_ms(midnight) - 15 * HOUR_MS);
        let morning = all.iter().find(|reminder| reminder.title == "Due today").unwrap();
        assert_eq!(morning.trigger_at_millis, real_ms(midnight) + 8 * HOUR_MS);
        // An all-day entry has no time of day to print.
        assert_eq!(day.body, "Assignment: d title · ELEC101");
    }

    #[test]
    fn far_off_deadlines_wait_and_the_list_is_capped() {
        let far = vec![deadline("far", Kind::Quiz, Phase::Due, DUE, false)];
        assert!(plan(&far, &NotificationPrefs::default(), real_ms(DUE) - 90 * 24 * HOUR_MS).is_empty());
        let many: Vec<Deadline> = (0..60)
            .map(|index| deadline(&format!("n{index}"), Kind::Quiz, Phase::Due, DUE + index * 3600, false))
            .collect();
        let now = real_ms(DUE) - 48 * HOUR_MS;
        let all = plan(&many, &NotificationPrefs::default(), now);
        assert_eq!(all.len(), MAX_REMINDERS);
        assert!(all.windows(2).all(|pair| pair[0].trigger_at_millis <= pair[1].trigger_at_millis));
    }
}
