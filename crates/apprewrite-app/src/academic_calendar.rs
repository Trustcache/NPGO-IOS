//! Ngee Ann Polytechnic's academic calendar and Singapore's public holidays, for the month view
//! of the Timetable.
//!
//! The periods are copied from NP's "Academic Calendar" page
//! (np.edu.sg/admissions-enrolment/academic-matters/academic-calendar, as published through
//! April 2028) and the holidays from the Ministry of Manpower's lists for 2026 and 2027. The
//! numbers live here, in the app, so the month view works offline; a new release carries the
//! next years.

use chrono::{Datelike, NaiveDate, Weekday};

/// What a stretch of the academic calendar is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodKind {
    Teaching,
    /// The mid-semester break.
    Break,
    /// "Study & Examination Weeks".
    StudyExam,
    Vacation,
}

impl PeriodKind {
    /// The name NP's page uses.
    pub fn label(self) -> &'static str {
        match self {
            Self::Teaching => "Teaching week",
            Self::Break => "Semester break",
            Self::StudyExam => "Study & Examination Weeks",
            Self::Vacation => "Vacation",
        }
    }
}

/// How a day is shaded in the month grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// An ordinary day.
    Plain,
    /// A public holiday, the semester break or a vacation (blue).
    Holiday,
    /// Study and examination weeks (yellow).
    ExamWeek,
}

use PeriodKind::{Break, StudyExam, Teaching, Vacation};

/// `(kind, first day, last day)`, both ends included, each as (year, month, day).
type Row = (PeriodKind, (i32, u32, u32), (i32, u32, u32));

const PERIODS: &[Row] = &[
    // October 2025 Semester 2
    (Teaching, (2025, 10, 20), (2025, 12, 21)),
    (Break, (2025, 12, 22), (2026, 1, 4)),
    (Teaching, (2026, 1, 5), (2026, 2, 15)),
    (StudyExam, (2026, 2, 16), (2026, 3, 1)),
    (Vacation, (2026, 3, 2), (2026, 4, 19)),
    // April 2026 Semester 1
    (Teaching, (2026, 4, 20), (2026, 6, 14)),
    (Break, (2026, 6, 15), (2026, 6, 28)),
    (Teaching, (2026, 6, 29), (2026, 8, 16)),
    (StudyExam, (2026, 8, 17), (2026, 8, 30)),
    (Vacation, (2026, 8, 31), (2026, 10, 18)),
    // October 2026 Semester 2
    (Teaching, (2026, 10, 19), (2026, 12, 20)),
    (Break, (2026, 12, 21), (2027, 1, 3)),
    (Teaching, (2027, 1, 4), (2027, 2, 14)),
    (StudyExam, (2027, 2, 15), (2027, 2, 28)),
    (Vacation, (2027, 3, 1), (2027, 4, 18)),
    // April 2027 Semester 1
    (Teaching, (2027, 4, 19), (2027, 6, 6)),
    (Break, (2027, 6, 7), (2027, 6, 27)),
    (Teaching, (2027, 6, 28), (2027, 8, 22)),
    (StudyExam, (2027, 8, 23), (2027, 9, 5)),
    (Vacation, (2027, 9, 6), (2027, 10, 17)),
    // October 2027 Semester 2
    (Teaching, (2027, 10, 18), (2027, 12, 12)),
    (Break, (2027, 12, 13), (2028, 1, 2)),
    (Teaching, (2028, 1, 3), (2028, 2, 20)),
    (StudyExam, (2028, 2, 21), (2028, 3, 5)),
    (Vacation, (2028, 3, 6), (2028, 4, 16)),
];

/// Gazetted public holidays (a holiday on a Sunday also lists the Monday that replaces it).
const HOLIDAYS: &[((i32, u32, u32), &str)] = &[
    ((2026, 1, 1), "New Year's Day"),
    ((2026, 2, 17), "Chinese New Year"),
    ((2026, 2, 18), "Chinese New Year"),
    ((2026, 3, 21), "Hari Raya Puasa"),
    ((2026, 4, 3), "Good Friday"),
    ((2026, 5, 1), "Labour Day"),
    ((2026, 5, 27), "Hari Raya Haji"),
    ((2026, 5, 31), "Vesak Day"),
    ((2026, 6, 1), "Vesak Day (observed)"),
    ((2026, 8, 9), "National Day"),
    ((2026, 8, 10), "National Day (observed)"),
    ((2026, 11, 8), "Deepavali"),
    ((2026, 11, 9), "Deepavali (observed)"),
    ((2026, 12, 25), "Christmas Day"),
    ((2027, 1, 1), "New Year's Day"),
    ((2027, 2, 6), "Chinese New Year"),
    ((2027, 2, 7), "Chinese New Year"),
    ((2027, 2, 8), "Chinese New Year (observed)"),
    ((2027, 3, 10), "Hari Raya Puasa"),
    ((2027, 3, 26), "Good Friday"),
    ((2027, 5, 1), "Labour Day"),
    ((2027, 5, 17), "Hari Raya Haji"),
    ((2027, 5, 20), "Vesak Day"),
    ((2027, 8, 9), "National Day"),
    ((2027, 10, 28), "Deepavali"),
    ((2027, 12, 25), "Christmas Day"),
];

fn date((year, month, day): (i32, u32, u32)) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, day)
}

/// The part of the academic calendar `day` falls in, if the calendar covers it.
pub fn period_on(day: NaiveDate) -> Option<PeriodKind> {
    PERIODS.iter().find_map(|&(kind, first, last)| {
        let (first, last) = (date(first)?, date(last)?);
        (first <= day && day <= last).then_some(kind)
    })
}

/// The public holiday on `day`, if any.
pub fn public_holiday(day: NaiveDate) -> Option<&'static str> {
    HOLIDAYS
        .iter()
        .find(|&&(when, _)| date(when) == Some(day))
        .map(|&(_, name)| name)
}

/// How the day is shaded: public holidays, the break and vacations are blue, study and
/// examination weeks yellow.
pub fn tone(day: NaiveDate) -> Tone {
    if public_holiday(day).is_some() {
        return Tone::Holiday;
    }
    match period_on(day) {
        Some(Break | Vacation) => Tone::Holiday,
        Some(StudyExam) => Tone::ExamWeek,
        _ => Tone::Plain,
    }
}

/// A line that says what is special about `day` (empty for an ordinary teaching day).
pub fn note(day: NaiveDate) -> Option<String> {
    if let Some(name) = public_holiday(day) {
        return Some(format!("Public holiday · {name}"));
    }
    match period_on(day) {
        Some(Teaching) | None => None,
        Some(kind) => Some(kind.label().to_owned()),
    }
}

/// Whether ordinary classes are held on `day`: a weekday in a teaching week that is not a
/// public holiday.
pub fn is_teaching_day(day: NaiveDate) -> bool {
    !matches!(day.weekday(), Weekday::Sat | Weekday::Sun)
        && period_on(day) == Some(Teaching)
        && public_holiday(day).is_none()
}

/// Which semester `day` belongs to (a number that only has to differ between semesters): the
/// teaching weeks, the break and the study and examination weeks of one semester share it, and a
/// vacation belongs to none. A student's classes change from one semester to the next, so
/// nothing carries over between two different numbers.
pub fn semester_of(day: NaiveDate) -> Option<usize> {
    let mut semester = 0;
    let mut after_vacation = true;
    for &(kind, first, last) in PERIODS {
        let (first, last) = (date(first)?, date(last)?);
        if kind == Vacation {
            after_vacation = true;
        } else if after_vacation {
            semester += 1;
            after_vacation = false;
        }
        if first <= day && day <= last {
            return (kind != Vacation).then_some(semester);
        }
    }
    None
}

/// What is special about the Monday-to-Friday of the week starting `monday`, one line per
/// thing: the public holidays, or the whole week's label when it is not a teaching week.
pub fn week_notes(monday: NaiveDate) -> Vec<String> {
    let mut notes = Vec::new();
    let period = period_on(monday).filter(|kind| *kind != Teaching);
    if let Some(kind) = period {
        notes.push(kind.label().to_owned());
    }
    for offset in 0..5 {
        let day = monday + chrono::Duration::days(offset);
        if let Some(name) = public_holiday(day) {
            notes.push(format!("{} {} · {name}", day.format("%a"), day.day()));
        }
    }
    notes
}

/// The last day the calendar knows about.
pub fn covered_until() -> Option<NaiveDate> {
    PERIODS.last().and_then(|&(_, _, last)| date(last))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn every_period_is_a_real_range_and_each_one_starts_the_day_after_the_last() {
        let mut previous_last: Option<NaiveDate> = None;
        for &(_, first, last) in PERIODS {
            let (first, last) = (date(first).unwrap(), date(last).unwrap());
            assert!(first <= last, "{first} is after {last}");
            assert_eq!(first.weekday(), Weekday::Mon, "{first} should be a Monday");
            assert_eq!(last.weekday(), Weekday::Sun, "{last} should be a Sunday");
            if let Some(previous) = previous_last {
                assert_eq!(first, previous + chrono::Duration::days(1), "gap before {first}");
            }
            previous_last = Some(last);
        }
    }

    #[test]
    fn december_2026_matches_the_calendar_on_np_s_site() {
        assert_eq!(period_on(day(2026, 12, 16)), Some(Teaching));
        assert_eq!(period_on(day(2026, 12, 20)), Some(Teaching));
        assert_eq!(period_on(day(2026, 12, 21)), Some(Break));
        assert_eq!(period_on(day(2027, 1, 3)), Some(Break));
        assert_eq!(period_on(day(2027, 1, 4)), Some(Teaching));
        assert_eq!(period_on(day(2027, 2, 15)), Some(StudyExam));
        assert_eq!(period_on(day(2027, 3, 1)), Some(Vacation));
        assert_eq!(period_on(day(2024, 1, 1)), None, "before the calendar");
    }

    #[test]
    fn tones_follow_the_month_view_colours() {
        assert_eq!(tone(day(2026, 12, 16)), Tone::Plain);
        assert_eq!(tone(day(2026, 12, 25)), Tone::Holiday, "Christmas, also in the break");
        assert_eq!(tone(day(2026, 12, 29)), Tone::Holiday, "semester break");
        assert_eq!(tone(day(2027, 2, 16)), Tone::ExamWeek);
        // A public holiday in a teaching week is blue too.
        assert_eq!(tone(day(2026, 11, 9)), Tone::Holiday);
        assert_eq!(public_holiday(day(2026, 11, 9)), Some("Deepavali (observed)"));
    }

    #[test]
    fn classes_are_expected_only_on_weekdays_of_teaching_weeks_without_a_holiday() {
        assert!(is_teaching_day(day(2026, 12, 17)));
        assert!(!is_teaching_day(day(2026, 12, 19)), "Saturday");
        assert!(!is_teaching_day(day(2026, 12, 22)), "break");
        assert!(!is_teaching_day(day(2027, 2, 16)), "exam week");
        assert!(!is_teaching_day(day(2026, 11, 9)), "public holiday");
        assert!(is_teaching_day(day(2027, 1, 4)));
    }

    #[test]
    fn notes_name_what_is_special() {
        assert_eq!(note(day(2026, 12, 16)), None);
        assert_eq!(note(day(2026, 12, 25)).as_deref(), Some("Public holiday · Christmas Day"));
        assert_eq!(note(day(2026, 12, 23)).as_deref(), Some("Semester break"));
        assert_eq!(note(day(2027, 2, 20)).as_deref(), Some("Study & Examination Weeks"));
    }

    #[test]
    fn holidays_are_unique_and_valid() {
        let mut seen = std::collections::HashSet::new();
        for &(when, _) in HOLIDAYS {
            let valid = date(when).expect("a real date");
            assert!(seen.insert(valid), "{valid} listed twice");
        }
        assert!(covered_until().is_some_and(|until| until >= day(2028, 4, 1)));
    }

    #[test]
    fn a_semester_runs_from_its_first_teaching_week_to_its_last_examination_week() {
        let first = semester_of(day(2026, 10, 19)).unwrap();
        assert_eq!(semester_of(day(2026, 12, 22)), Some(first)); // the break
        assert_eq!(semester_of(day(2027, 1, 11)), Some(first));
        assert_eq!(semester_of(day(2027, 2, 20)), Some(first)); // examination weeks
        assert_eq!(semester_of(day(2027, 3, 10)), None); // vacation
        let second = semester_of(day(2027, 4, 19)).unwrap();
        assert_ne!(first, second);
        assert_eq!(semester_of(day(2027, 6, 14)), Some(second));
        assert_eq!(semester_of(day(2030, 1, 1)), None);
    }

    #[test]
    fn week_notes_name_the_holidays_and_the_kind_of_week() {
        assert!(week_notes(day(2026, 12, 14)).is_empty());
        // Christmas Day 2026 is a Friday in the semester break.
        assert_eq!(
            week_notes(day(2026, 12, 21)),
            vec!["Semester break".to_owned(), "Fri 25 · Christmas Day".to_owned()]
        );
        // Deepavali (observed) on Monday 9 Nov 2026 inside a teaching week.
        assert_eq!(week_notes(day(2026, 11, 9)), vec!["Mon 9 · Deepavali (observed)".to_owned()]);
    }
}
