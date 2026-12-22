//! The arithmetic of the GPA calculator.
//!
//! Ngee Ann Polytechnic grades on a 4-point scale (A, A+ and AD are 4.0, B+ 3.5, B 3.0, C+ 2.5,
//! C 2.0, D+ 1.5, D 1.0, F 0). A GPA is the credit-weighted average of the grade points of the
//! graded modules; modules without a grade point (PM, PX, or a grade not out yet) are left out.

/// The grades the calculator steps through, best first.
pub const GRADES: [&str; 8] = ["A", "B+", "B", "C+", "C", "D+", "D", "F"];

/// The most a GPA can be.
pub const MAX_GPA: f32 = 4.0;

/// The grade point of a grade, or `None` for one that has none (PM, PX, blank, anything else).
pub fn grade_point(grade: &str) -> Option<f32> {
    match grade.trim().to_ascii_uppercase().as_str() {
        "AD" | "A+" | "A" => Some(4.0),
        "B+" => Some(3.5),
        "B" => Some(3.0),
        "C+" => Some(2.5),
        "C" => Some(2.0),
        "D+" => Some(1.5),
        "D" => Some(1.0),
        "F" => Some(0.0),
        _ => None,
    }
}

/// The grade a tap moves to: A, B+, B ... F, then round to A. A blank or unknown grade starts at A.
pub fn next_grade(current: &str) -> &'static str {
    let grade = match current.trim().to_ascii_uppercase().as_str() {
        "AD" | "A+" => "A".to_owned(),
        other => other.to_owned(),
    };
    match GRADES.iter().position(|candidate| *candidate == grade) {
        Some(index) => GRADES[(index + 1) % GRADES.len()],
        None => GRADES[0],
    }
}

/// A number written in the results ("4", "4.0", " 2.5 "), or `None`.
pub fn number(text: &str) -> Option<f32> {
    let value: f32 = text.trim().parse().ok()?;
    (value.is_finite() && value >= 0.0).then_some(value)
}

/// One module: its credit units and, once it has a grade point, the points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entry {
    pub credits: f32,
    pub points: Option<f32>,
}

/// The semester GPA of the modules that have a grade point, or `None` when none does.
pub fn semester_gpa(entries: &[Entry]) -> Option<f32> {
    let (mut weighted, mut total) = (0.0_f32, 0.0_f32);
    for entry in entries {
        if let Some(points) = entry.points {
            if entry.credits > 0.0 {
                weighted += entry.credits * points;
                total += entry.credits;
            }
        }
    }
    (total > 0.0).then(|| weighted / total)
}

/// The credits of the modules that count towards the GPA.
pub fn graded_credits(entries: &[Entry]) -> f32 {
    entries
        .iter()
        .filter(|entry| entry.points.is_some() && entry.credits > 0.0)
        .map(|entry| entry.credits)
        .sum()
}

/// What the next semester has to average to reach a cumulative target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Need {
    /// There are no credits to plan with.
    NoCredits,
    /// The target is reached whatever the grades (even all F).
    Any,
    /// This semester GPA, rounded up to two decimals, reaches it.
    Average(f32),
    /// Even a 4.0 semester falls short; `best` is the cumulative GPA that would give.
    Impossible { best: f32 },
}

/// The semester GPA needed over `next_credits` to bring a cumulative GPA of `gpa_so_far` over
/// `credits_so_far` credits up to `target`.
pub fn needed_average(credits_so_far: f32, gpa_so_far: f32, next_credits: f32, target: f32) -> Need {
    if next_credits <= 0.0 {
        return Need::NoCredits;
    }
    let total = credits_so_far + next_credits;
    let required = (target * total - gpa_so_far * credits_so_far) / next_credits;
    if required <= 0.0 {
        Need::Any
    } else if required > MAX_GPA + 1e-4 {
        Need::Impossible { best: (gpa_so_far * credits_so_far + MAX_GPA * next_credits) / total }
    } else {
        // Rounded up: the figure shown is one that really reaches the target.
        Need::Average(((required * 100.0 - 1e-3).ceil() / 100.0).min(MAX_GPA))
    }
}

/// A GPA as written: two decimals.
pub fn text(value: f32) -> String {
    format!("{value:.2}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(credits: f32, grade: &str) -> Entry {
        Entry { credits, points: grade_point(grade) }
    }

    #[test]
    fn grade_points_follow_the_np_scale() {
        for (grade, points) in [("A", 4.0), ("a+", 4.0), ("AD", 4.0), ("B+", 3.5), ("B", 3.0), ("C+", 2.5), ("C", 2.0), ("D+", 1.5), ("D", 1.0), (" F ", 0.0)] {
            assert_eq!(grade_point(grade), Some(points), "{grade}");
        }
        for none in ["", "PM", "PX", "-", "Z"] {
            assert_eq!(grade_point(none), None, "{none}");
        }
    }

    #[test]
    fn a_tap_steps_down_the_grades_and_round_to_the_top() {
        assert_eq!(next_grade(""), "A");
        assert_eq!(next_grade("A"), "B+");
        assert_eq!(next_grade("AD"), "B+");
        assert_eq!(next_grade("D"), "F");
        assert_eq!(next_grade("F"), "A");
        assert_eq!(next_grade("PX"), "A");
    }

    /// The worked example on np.edu.sg: the Pass/Fail module (PX) is left out, so the graded
    /// credits are 4+5+5+4+2 = 20 and the points 16+20+15+10+0 = 61.
    #[test]
    fn the_semester_gpa_leaves_out_modules_without_a_grade_point() {
        let entries = [entry(4.0, "AD"), entry(5.0, "A"), entry(5.0, "B"), entry(4.0, "C+"), entry(2.0, "F"), entry(3.0, "PX")];
        assert!((semester_gpa(&entries).unwrap() - 61.0 / 20.0).abs() < 1e-5);
        assert_eq!(graded_credits(&entries), 20.0);
        assert_eq!(semester_gpa(&[entry(3.0, "PX"), entry(4.0, "")]), None);
        assert_eq!(semester_gpa(&[]), None);
        // A module of no credits never counts.
        assert_eq!(semester_gpa(&[entry(0.0, "A")]), None);
    }

    #[test]
    fn the_needed_average_reaches_the_target_exactly_or_says_why_not() {
        // 60 credits at 3.0, 20 more, target 3.2: (3.2*80 - 3.0*60)/20 = 3.8.
        match needed_average(60.0, 3.0, 20.0, 3.2) {
            Need::Average(value) => assert!((value - 3.8).abs() < 1e-4, "{value}"),
            other => panic!("{other:?}"),
        }
        // The figure shown is never short of the target.
        for (done, gpa, next, target) in [(33.0, 2.91, 21.0, 3.1), (47.0, 3.27, 19.0, 3.45), (10.0, 2.0, 7.0, 3.0)] {
            if let Need::Average(value) = needed_average(done, gpa, next, target) {
                let reached = (gpa * done + value * next) / (done + next);
                assert!(reached + 1e-4 >= target, "{reached} < {target}");
            }
        }
        // Already at the target: anything does. (Just above it, only a little is needed.)
        assert_eq!(needed_average(60.0, 4.0, 20.0, 3.0), Need::Any);
        match needed_average(60.0, 3.9, 20.0, 3.0) {
            Need::Average(value) => assert!((value - 0.3).abs() < 1e-4, "{value}"),
            other => panic!("{other:?}"),
        }
        // Out of reach: the best a 4.0 semester gives is (3.0*60 + 4*20)/80 = 3.25.
        match needed_average(60.0, 3.0, 20.0, 3.9) {
            Need::Impossible { best } => assert!((best - 3.25).abs() < 1e-4),
            other => panic!("{other:?}"),
        }
        assert_eq!(needed_average(60.0, 3.0, 0.0, 3.5), Need::NoCredits);
        // No credits so far: the target is the semester's own GPA.
        match needed_average(0.0, 0.0, 20.0, 3.4) {
            Need::Average(value) => assert!((value - 3.4).abs() < 1e-4),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn numbers_are_read_loosely() {
        assert_eq!(number(" 4 "), Some(4.0));
        assert_eq!(number("2.5"), Some(2.5));
        assert_eq!(number(""), None);
        assert_eq!(number("-1"), None);
        assert_eq!(number("abc"), None);
        assert_eq!(text(3.456), "3.46");
    }
}
