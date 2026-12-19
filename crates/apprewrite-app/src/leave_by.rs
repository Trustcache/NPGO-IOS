//! "Leave by": a notification that says when to set off for the next class, and the countdown
//! card on Home that it opens.
//!
//! Rust decides *which* classes need one and sends them to Swift ([`payload`]). Swift knows where
//! the places are and how long the way takes (it walks the campus legs, and asks Apple Maps for a
//! car or public transport journey that arrives in time), schedules the notification for the
//! moment to leave, and reports its plan back ([`plans`]). Home shows the plan as a countdown
//! card ([`card`]), and tapping the notification opens Home, where that card is.
//!
//! Which classes: those that start in the next 36 hours, have a place, and are not a test or exam
//! the school has only pencilled in (seat 0). A class in the same place as the one before it needs
//! none (the student is already there). When the class before is close enough in time the student
//! is taken to be in its place, so the way is the walk from there; otherwise it starts wherever
//! the phone is.

use chrono::{DateTime, Local, NaiveTime, TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};

use apprewrite_api::model::{ClassKind, UiClass, clock_minutes};

/// How far ahead classes are planned, in seconds.
pub const HORIZON_SECONDS: i64 = 36 * 3600;
/// The most classes planned at once (iOS keeps 64 notifications per app in all).
pub const MAX_LEGS: usize = 10;
/// When the class before ended no more than this many minutes before, the student is taken to
/// still be in its place; after a longer break they could be anywhere.
pub const SAME_PLACE_MINUTES: i64 = 150;
/// How long before it is time to leave the Home card appears, in seconds.
pub const SHOW_AHEAD_SECONDS: i64 = 3 * 3600;

/// One class to plan the way to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leg {
    pub key: String,
    pub subject: String,
    pub location: String,
    /// "CT", "Exam" or "" for an ordinary class.
    pub label: String,
    /// When it starts, in seconds since the Unix epoch.
    pub start: i64,
    /// The place the student is coming from, when it is the class before.
    pub from: Option<String>,
    /// When that class ends.
    pub from_end: Option<i64>,
}

/// Identifies a class (and its day); the same key the attendance countdown uses.
pub fn class_key(class: &UiClass) -> String {
    format!("{}|{}|{}", class.date, class.start.trim(), class.key)
}

fn time_of(class: &UiClass, clock: &str) -> Option<DateTime<Local>> {
    let minutes = clock_minutes(clock)?;
    let time = NaiveTime::from_hms_opt(minutes / 60, minutes % 60, 0)?;
    Local.from_local_datetime(&class.date.and_time(time)).earliest()
}

/// A place compared without case, spacing or stray punctuation: "BLK 68 # 01-01" and
/// "blk 68  #01-01" are the same place.
fn place_key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A test or exam with seat 0 is only pencilled in by the school.
fn is_pencilled_in(class: &UiClass) -> bool {
    matches!(class.kind, ClassKind::CommonTest | ClassKind::Exam) && class.seat.trim() == "0"
}

/// The classes to plan the way to, soonest first.
pub fn legs(classes: &[UiClass], now: DateTime<Local>) -> Vec<Leg> {
    let mut timed: Vec<(&UiClass, DateTime<Local>, DateTime<Local>)> = classes
        .iter()
        .filter(|class| class.is_valid() && !is_pencilled_in(class))
        .filter_map(|class| Some((class, time_of(class, &class.start)?, time_of(class, &class.end)?)))
        .collect();
    timed.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.subject.cmp(&b.0.subject)));
    let horizon = now.timestamp() + HORIZON_SECONDS;
    let mut out = Vec::new();
    for (class, start, _) in &timed {
        let at = start.timestamp();
        if at <= now.timestamp() || at > horizon || class.location.trim().is_empty() {
            continue;
        }
        // The class that ended last before this one starts, that day.
        let before = timed
            .iter()
            .filter(|(other, _, end)| {
                other.date == class.date && !other.location.trim().is_empty() && end <= start && other.key != class.key
            })
            .max_by_key(|(_, _, end)| end.timestamp());
        let mut from = None;
        let mut from_end = None;
        if let Some((other, _, end)) = before {
            let gap = (*start - *end).num_minutes();
            if gap <= SAME_PLACE_MINUTES {
                if place_key(&other.location) == place_key(&class.location) {
                    // Already there.
                    continue;
                }
                from = Some(other.location.trim().to_owned());
                from_end = Some(end.timestamp());
            }
        }
        out.push(Leg {
            key: class_key(class),
            subject: class.subject.trim().to_owned(),
            location: class.location.trim().to_owned(),
            label: match class.kind {
                ClassKind::CommonTest => "CT".to_owned(),
                ClassKind::Exam => "Exam".to_owned(),
                _ => String::new(),
            },
            start: at,
            from,
            from_end,
        });
        if out.len() == MAX_LEGS {
            break;
        }
    }
    out
}

/// What Swift reads: the settings that matter to it, and the classes to plan for. With the
/// feature off the list is empty and `enabled` false, which clears every notification.
pub fn payload(enabled: bool, extra_minutes: u8, away_mode: u8, legs: &[Leg]) -> String {
    let legs: Vec<Value> = legs
        .iter()
        .map(|leg| {
            json!({
                "key": leg.key,
                "subject": leg.subject,
                "location": leg.location,
                "label": leg.label,
                "start": leg.start,
                "from": leg.from,
                "fromEnd": leg.from_end,
            })
        })
        .collect();
    json!({
        "enabled": enabled,
        "extraMinutes": extra_minutes,
        "awayMode": away_mode,
        "legs": if enabled { legs } else { Vec::new() },
    })
    .to_string()
}

/// Swift's plan for one class.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub key: String,
    pub subject: String,
    pub location: String,
    /// When to set off, in seconds since the Unix epoch.
    pub leave_at: i64,
    /// When the class starts.
    pub start: i64,
    /// How long the way takes, to the door of the class, in seconds.
    pub travel_seconds: i64,
    /// "walk", "drive" or "transit"; "estimate" when only a guess could be made.
    pub mode: String,
}

/// The plans Swift last reported, read from the platform's copy (an empty list before any).
pub fn plans() -> Vec<Plan> {
    parse_plans(&apprewrite_platform::leave_plan_json())
}

pub fn parse_plans(json: &str) -> Vec<Plan> {
    serde_json::from_str(json).unwrap_or_default()
}

/// Where the card is in its countdown.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    /// Seconds until it is time to leave.
    Before(i64),
    /// Time to go already; seconds until the class starts.
    GoNow(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub plan: Plan,
    pub phase: Phase,
}

/// The countdown card for Home: the soonest class whose plan is still current (the class is still
/// in the timetable and has not started) and whose time to leave is within three hours.
pub fn card(plans: &[Plan], classes: &[UiClass], now: i64) -> Option<Card> {
    plans
        .iter()
        .filter(|plan| plan.start > now && plan.leave_at - now <= SHOW_AHEAD_SECONDS)
        .filter(|plan| classes.iter().any(|class| class_key(class) == plan.key))
        .min_by_key(|plan| (plan.leave_at, plan.start))
        .map(|plan| Card {
            phase: if now < plan.leave_at {
                Phase::Before(plan.leave_at - now)
            } else {
                Phase::GoNow(plan.start - now)
            },
            plan: plan.clone(),
        })
}

/// "14 min", "1 h 05 min" (rounded up to the minute, at least one).
pub fn travel_text(seconds: i64) -> String {
    let minutes = ((seconds.max(0) + 59) / 60).max(1);
    if minutes >= 60 {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

/// How the way is travelled, as the card says it after the time: "14 min walk".
pub fn how(mode: &str) -> &'static str {
    match mode {
        "walk" => "walk",
        "drive" => "drive",
        "transit" => "by public transport",
        _ => "to get there",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apprewrite_api::model::ClassKind;
    use chrono::NaiveDate;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 21).unwrap()
    }

    fn class(key: &str, start: &str, end: &str, place: &str) -> UiClass {
        UiClass {
            key: key.to_owned(),
            date: day(),
            subject: format!("Module {key}"),
            location: place.to_owned(),
            start: start.to_owned(),
            end: end.to_owned(),
            kind: ClassKind::Ipl,
            seat: String::new(),
            module_id: key.to_owned(),
            repeat_weekly: false,
        }
    }

    fn at(hour: u32, minute: u32) -> DateTime<Local> {
        Local.from_local_datetime(&day().and_hms_opt(hour, minute, 0).unwrap()).earliest().unwrap()
    }

    #[test]
    fn a_class_after_a_break_starts_from_the_phone_and_one_right_after_another_from_its_place() {
        let classes = vec![
            class("a", "09:00", "11:00", "BLK 68 # 01-01"),
            class("b", "11:30", "13:30", "BLK 4 # 02-02"),
            class("c", "17:00", "19:00", "BLK 1 # 01-01"),
        ];
        let found = legs(&classes, at(7, 0));
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].from, None, "nothing before it: the phone's own place");
        assert_eq!(found[1].from.as_deref(), Some("BLK 68 # 01-01"));
        assert_eq!(found[1].from_end, Some(at(11, 0).timestamp()));
        assert_eq!(found[2].from, None, "after a 3.5 hour break they could be anywhere");
    }

    #[test]
    fn a_class_in_the_same_place_as_the_one_before_needs_no_notification() {
        let classes = vec![
            class("a", "09:00", "11:00", "BLK 68 # 01-01"),
            class("b", "11:00", "13:00", "blk 68  #01-01"),
        ];
        let found = legs(&classes, at(7, 0));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].key, class_key(&classes[0]));
    }

    #[test]
    fn past_far_off_placeless_and_pencilled_in_classes_are_left_out() {
        let mut exam = class("x", "10:00", "12:00", "BLK 1");
        exam.kind = ClassKind::Exam;
        exam.seat = "0".to_owned();
        let mut real_exam = class("y", "14:00", "16:00", "BLK 2");
        real_exam.kind = ClassKind::Exam;
        real_exam.seat = "17".to_owned();
        let classes = vec![
            class("past", "08:00", "09:00", "BLK 3"),
            class("nowhere", "09:30", "10:30", ""),
            exam,
            real_exam,
        ];
        let found = legs(&classes, at(8, 30));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label, "Exam");
        assert_eq!(found[0].location, "BLK 2");
        // Two days away is outside the planning window.
        assert!(legs(&classes, at(8, 30) - chrono::Duration::days(3)).is_empty());
    }

    #[test]
    fn at_most_ten_classes_are_planned() {
        let classes: Vec<UiClass> = (0..14)
            .map(|index| class(&index.to_string(), &format!("{:02}:00", 6 + index), &format!("{:02}:30", 6 + index), &format!("BLK {index}")))
            .collect();
        assert_eq!(legs(&classes, at(0, 0)).len(), MAX_LEGS);
    }

    #[test]
    fn the_payload_is_empty_when_the_feature_is_off() {
        let classes = vec![class("a", "09:00", "11:00", "BLK 68")];
        let found = legs(&classes, at(7, 0));
        let on: Value = serde_json::from_str(&payload(true, 5, 1, &found)).unwrap();
        assert_eq!(on["enabled"], true);
        assert_eq!(on["extraMinutes"], 5);
        assert_eq!(on["awayMode"], 1);
        assert_eq!(on["legs"].as_array().unwrap().len(), 1);
        assert_eq!(on["legs"][0]["start"], at(9, 0).timestamp());
        assert_eq!(on["legs"][0]["from"], Value::Null);
        let off: Value = serde_json::from_str(&payload(false, 5, 1, &found)).unwrap();
        assert_eq!(off["enabled"], false);
        assert!(off["legs"].as_array().unwrap().is_empty());
    }

    fn plan_for(class: &UiClass, leave_at: i64, start: i64) -> Plan {
        Plan {
            key: class_key(class),
            subject: class.subject.clone(),
            location: class.location.clone(),
            leave_at,
            start,
            travel_seconds: 840,
            mode: "transit".to_owned(),
        }
    }

    #[test]
    fn the_card_counts_down_to_leaving_then_to_the_class() {
        let a = class("a", "09:00", "11:00", "BLK 68");
        let start = at(9, 0).timestamp();
        let leave = at(8, 40).timestamp();
        let plans = vec![plan_for(&a, leave, start)];
        let classes = vec![a.clone()];
        let early = card(&plans, &classes, at(8, 0).timestamp()).unwrap();
        assert_eq!(early.phase, Phase::Before(40 * 60));
        let late = card(&plans, &classes, at(8, 50).timestamp()).unwrap();
        assert_eq!(late.phase, Phase::GoNow(10 * 60));
        // Not shown more than three hours ahead, nor once the class has started.
        assert!(card(&plans, &classes, at(5, 0).timestamp()).is_none());
        assert!(card(&plans, &classes, at(9, 0).timestamp()).is_none());
        // Nor for a class that is no longer in the timetable.
        assert!(card(&plans, &[], at(8, 0).timestamp()).is_none());
    }

    #[test]
    fn the_card_is_for_the_soonest_time_to_leave() {
        let a = class("a", "09:00", "10:00", "BLK 68");
        let b = class("b", "12:00", "13:00", "BLK 4");
        let plans = vec![
            plan_for(&b, at(11, 40).timestamp(), at(12, 0).timestamp()),
            plan_for(&a, at(8, 40).timestamp(), at(9, 0).timestamp()),
        ];
        let shown = card(&plans, &[a.clone(), b], at(8, 0).timestamp()).unwrap();
        assert_eq!(shown.plan.key, class_key(&a));
    }

    #[test]
    fn plans_are_read_from_swifts_json_and_rubbish_is_no_plan() {
        let text = r#"[{"key":"k","subject":"S","location":"L","leaveAt":100,"start":200,"travelSeconds":300,"mode":"walk"}]"#;
        let plans = parse_plans(text);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].leave_at, 100);
        assert_eq!(plans[0].mode, "walk");
        assert!(parse_plans("").is_empty());
        assert!(parse_plans("not json").is_empty());
    }

    #[test]
    fn travel_times_are_said_in_whole_minutes() {
        assert_eq!(travel_text(1), "1 min");
        assert_eq!(travel_text(840), "14 min");
        assert_eq!(travel_text(841), "15 min");
        assert_eq!(travel_text(3900), "1 h 05 min");
        assert_eq!(how("walk"), "walk");
        assert_eq!(how("transit"), "by public transport");
        assert_eq!(how("estimate"), "to get there");
    }
}
