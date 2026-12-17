//! Keeps the academic calendar and the public holidays up to date without a new release.
//!
//! On launch the app reads what it saved last time (so it works offline), and when that is more
//! than half a day old it reads NP's "Academic Calendar" page and the Ministry of Manpower's open
//! data on data.gov.sg, saves what it understood and lays it over the numbers built into
//! `academic_calendar`. Anything that fails to load or does not look right is ignored: the
//! built-in numbers (and the last good copy) stay in use.

use crate::academic_calendar::{self as calendar, Fetched, PeriodKind, Span};
use apprewrite_platform as platform;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const NP_PAGE: &str = "https://www.np.edu.sg/admissions-enrolment/academic-matters/academic-calendar";
/// MOM's consolidated list of public holidays (2020 onwards), refreshed by MOM every year.
const HOLIDAYS_URL: &str = "https://data.gov.sg/api/action/datastore_search?resource_id=d_8ef23381f9417e4d4254ee8b4dcdb176&limit=1000";
/// MOM's list for 2027, which the consolidated one may not have yet.
const HOLIDAYS_2027_URL: &str = "https://data.gov.sg/api/action/datastore_search?resource_id=d_0ba69fc6d56717ff0bf8083c6af3bb84&limit=100";
const CACHE_FILE: &str = "academic-calendar.json";
/// How long a saved copy is trusted before it is read again.
const REFRESH_AFTER_SECS: i64 = 12 * 3600;
const USER_AGENT: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) NPGo";

/// Start the background read. The frame loop never waits on it.
pub fn start(ctx: egui::Context) {
    // Tests that drive the whole app must not reach the network or change the shared calendar.
    if cfg!(test) {
        return;
    }
    std::thread::spawn(move || run(&ctx));
}

fn run(ctx: &egui::Context) {
    let path = platform::cache_dir().map(|dir| dir.join(CACHE_FILE));
    let cached = path.as_deref().and_then(read_cache);
    if let Some(cache) = &cached {
        calendar::apply(&cache.to_fetched());
        ctx.request_repaint();
    }
    let now = chrono::Utc::now().timestamp();
    if let Some(cache) = &cached {
        let age = now - cache.fetched_at;
        if (0..REFRESH_AFTER_SECS).contains(&age) {
            return;
        }
    }
    let periods = fetch_periods();
    let holidays = fetch_holidays();
    if periods.is_none() && holidays.is_none() {
        return;
    }
    let mut next = cached.unwrap_or_default();
    if let Some(periods) = periods {
        next.periods = periods.iter().map(|span| encode_span(*span)).collect();
    }
    if let Some(holidays) = holidays {
        next.holidays = holidays.iter().map(|(day, name)| (day.to_string(), name.clone())).collect();
    }
    next.fetched_at = now;
    calendar::apply(&next.to_fetched());
    ctx.request_repaint();
    if let Some(path) = path {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string(&next) {
            let _ = std::fs::write(path, text);
        }
    }
}

fn client() -> Option<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .build()
        .ok()
}

fn get_text(client: &reqwest::blocking::Client, url: &str) -> Option<String> {
    client
        .get(url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .ok()?
        .text()
        .ok()
}

fn fetch_periods() -> Option<Vec<Span>> {
    let html = get_text(&client()?, NP_PAGE)?;
    validate_periods(parse_np_page(&html)).ok()
}

fn fetch_holidays() -> Option<Vec<(NaiveDate, String)>> {
    let client = client()?;
    let mut all = Vec::new();
    for url in [HOLIDAYS_URL, HOLIDAYS_2027_URL] {
        if let Some(text) = get_text(&client, url) {
            all.extend(parse_holidays(&text));
        }
    }
    all.sort();
    all.dedup();
    (!all.is_empty()).then_some(all)
}

// MARK: saved copy

#[derive(Serialize, Deserialize, Default)]
struct Cache {
    fetched_at: i64,
    /// (kind, first day, last day)
    periods: Vec<(String, String, String)>,
    /// (day, name)
    holidays: Vec<(String, String)>,
}

impl Cache {
    fn to_fetched(&self) -> Fetched {
        let periods: Vec<Span> = self
            .periods
            .iter()
            .filter_map(|(kind, first, last)| {
                Some((decode_kind(kind)?, parse_day(first)?, parse_day(last)?))
            })
            .collect();
        // A saved copy that no longer holds together is not used.
        let periods = validate_periods(periods).unwrap_or_default();
        let holidays = self
            .holidays
            .iter()
            .filter_map(|(day, name)| Some((parse_day(day)?, name.clone())))
            .collect();
        Fetched { periods, holidays }
    }
}

fn read_cache(path: &std::path::Path) -> Option<Cache> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn encode_span((kind, first, last): Span) -> (String, String, String) {
    let name = match kind {
        PeriodKind::Teaching => "teaching",
        PeriodKind::Break => "break",
        PeriodKind::StudyExam => "study",
        PeriodKind::Vacation => "vacation",
    };
    (name.to_owned(), first.to_string(), last.to_string())
}

fn decode_kind(name: &str) -> Option<PeriodKind> {
    Some(match name {
        "teaching" => PeriodKind::Teaching,
        "break" => PeriodKind::Break,
        "study" => PeriodKind::StudyExam,
        "vacation" => PeriodKind::Vacation,
        _ => return None,
    })
}

fn parse_day(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok()
}

// MARK: reading NP's page

/// The visible text of an HTML page: tags dropped, a few entities decoded, white space collapsed.
fn page_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => {
                in_tag = true;
                text.push(' ');
            }
            '>' => {
                in_tag = false;
                text.push(' ');
            }
            _ if in_tag => {}
            '\u{a0}' | '·' | '•' => text.push(' '),
            _ => text.push(ch),
        }
    }
    let text = text
        .replace("&amp;", "&")
        .replace("&nbsp;", " ")
        .replace("&#38;", "&")
        .replace("&#160;", " ")
        .replace("&ndash;", "-")
        .replace("&#8211;", "-");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn month_number(word: &str) -> Option<u32> {
    let lower = word.to_ascii_lowercase();
    let months = [
        "january", "february", "march", "april", "may", "june", "july", "august", "september",
        "october", "november", "december",
    ];
    months
        .iter()
        .position(|month| lower == *month || lower == month[..3] || (lower == "sept" && *month == "september"))
        .map(|index| index as u32 + 1)
}

/// "21 Apr 2025" at tokens `at..at + 3`.
fn date_at(tokens: &[&str], at: usize) -> Option<NaiveDate> {
    let clean = |token: &str| token.trim_matches(|c: char| !c.is_alphanumeric()).to_owned();
    let day: u32 = clean(tokens.get(at)?).parse().ok()?;
    let month = month_number(&clean(tokens.get(at + 1)?))?;
    let year: i32 = clean(tokens.get(at + 2)?).parse().ok()?;
    if !(2000..=2100).contains(&year) {
        return None;
    }
    NaiveDate::from_ymd_opt(year, month, day)
}

/// The kind a row's label names: the last of NP's words in it (whole words only, so "breaks" in
/// some other sentence is not a Break).
fn classify(label: &str) -> Option<PeriodKind> {
    label
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|word| match word {
            "teaching" => Some(PeriodKind::Teaching),
            "study" | "examination" => Some(PeriodKind::StudyExam),
            "vacation" => Some(PeriodKind::Vacation),
            "break" => Some(PeriodKind::Break),
            _ => None,
        })
        .last()
}

/// Every "<label> <date> to <date>" the page's text holds, in page order. Rows whose label is
/// not one of NP's four kinds are skipped. Nothing is checked beyond the shape of each row:
/// `validate_periods` decides whether the rows as a whole make sense.
pub fn parse_np_page(html: &str) -> Vec<Span> {
    let text = page_text(html);
    let tokens: Vec<&str> = text.split(' ').collect();
    let mut rows = Vec::new();
    let mut previous_end = 0;
    let mut at = 0;
    while at + 6 < tokens.len() {
        let separator = tokens[at + 3].trim_matches(|c: char| !c.is_alphanumeric());
        let range = if separator.is_empty() || separator.eq_ignore_ascii_case("to") {
            date_at(&tokens, at).zip(date_at(&tokens, at + 4))
        } else {
            None
        };
        let Some((first, last)) = range else {
            at += 1;
            continue;
        };
        // The few words just before the dates name the row.
        let from = previous_end.max(at.saturating_sub(8));
        let label = tokens[from..at].join(" ").to_ascii_lowercase();
        if let Some(kind) = classify(&label) {
            rows.push((kind, first, last));
        }
        previous_end = at + 7;
        at += 7;
    }
    rows
}

/// The rows, in date order and without repeats, when they make sense as a calendar: enough of
/// them, each a real range, none overlapping another.
pub fn validate_periods(mut rows: Vec<Span>) -> Result<Vec<Span>, String> {
    rows.sort_by_key(|row| (row.1, row.2));
    rows.dedup();
    if rows.len() < 8 {
        return Err(format!("Only {} calendar rows were found.", rows.len()));
    }
    for row in &rows {
        if row.1 > row.2 {
            return Err(format!("{} runs backwards.", row.1));
        }
    }
    for pair in rows.windows(2) {
        if pair[1].1 <= pair[0].2 {
            return Err(format!("{} overlaps {}.", pair[1].1, pair[0].1));
        }
    }
    Ok(rows)
}

// MARK: reading the holidays

/// The public holidays in a data.gov.sg datastore reply (`{"result": {"records": [...]}}`, or the
/// newer `{"data": {"records": [...]}}`): rows with a date and a name.
pub fn parse_holidays(json: &str) -> Vec<(NaiveDate, String)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let records = value
        .pointer("/result/records")
        .or_else(|| value.pointer("/data/records"))
        .or_else(|| value.get("records"))
        .and_then(serde_json::Value::as_array);
    let Some(records) = records else {
        return Vec::new();
    };
    records
        .iter()
        .filter_map(|record| {
            let day = parse_day(record.get("date")?.as_str()?)?;
            let name = record.get("holiday")?.as_str()?.trim();
            (!name.is_empty()).then(|| (day, name.to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use PeriodKind::{Break, StudyExam, Teaching, Vacation};

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    const SAMPLE_TEXT: &str = "Academic Calendar \
        Teaching Weeks · 21 Apr 2025 to 15 Jun 2025 Break · 16 Jun 2025 to 29 Jun 2025 \
        Teaching Weeks · 30 Jun 2025 to 17 Aug 2025 Study & Examination Weeks · 18 Aug 2025 to 31 Aug 2025 \
        Vacation · 1 Sep 2025 to 19 Oct 2025 \
        Teaching Weeks · 20 Oct 2025 to 21 Dec 2025 Break · 22 Dec 2025 to 4 Jan 2026 \
        Teaching Weeks · 5 Jan 2026 to 15 Feb 2026 Study & Examination Weeks · 16 Feb 2026 to 1 Mar 2026 \
        Vacation · 2 Mar 2026 to 19 Apr 2026";

    #[test]
    fn the_rows_of_nps_page_are_read_from_plain_text() {
        let rows = parse_np_page(SAMPLE_TEXT);
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0], (Teaching, day(2025, 4, 21), day(2025, 6, 15)));
        assert_eq!(rows[1], (Break, day(2025, 6, 16), day(2025, 6, 29)));
        assert_eq!(rows[3], (StudyExam, day(2025, 8, 18), day(2025, 8, 31)));
        assert_eq!(rows[4], (Vacation, day(2025, 9, 1), day(2025, 10, 19)));
        assert!(validate_periods(rows).is_ok());
    }

    #[test]
    fn the_rows_are_read_from_html_tables_too() {
        let html = "<table><tr><td>October 2026 Semester 2</td></tr>\
            <tr><td>Teaching Weeks</td><td>19 Oct 2026 &ndash; 20 Dec 2026</td></tr>\
            <tr><td>Break</td><td>21&nbsp;Dec 2026 to 3 Jan 2027</td></tr>\
            <tr><td>Study &amp; Examination Weeks</td><td>15 Feb 2027 to 28 Feb 2027</td></tr></table>";
        let rows = parse_np_page(html);
        assert_eq!(
            rows,
            vec![
                (Teaching, day(2026, 10, 19), day(2026, 12, 20)),
                (Break, day(2026, 12, 21), day(2027, 1, 3)),
                (StudyExam, day(2027, 2, 15), day(2027, 2, 28)),
            ]
        );
    }

    #[test]
    fn text_that_is_not_a_calendar_gives_nothing_and_is_rejected() {
        assert!(parse_np_page("<html><body>Page not found</body></html>").is_empty());
        assert!(validate_periods(Vec::new()).is_err());
        // Too few rows to trust.
        assert!(validate_periods(parse_np_page("Teaching Weeks 1 Jan 2026 to 8 Feb 2026")).is_err());
    }

    #[test]
    fn rows_that_overlap_are_rejected() {
        let mut rows = parse_np_page(SAMPLE_TEXT);
        rows.push((Break, day(2025, 12, 1), day(2025, 12, 31)));
        assert!(validate_periods(rows).is_err());
    }

    #[test]
    fn a_row_repeated_on_the_page_counts_once() {
        let mut rows = parse_np_page(SAMPLE_TEXT);
        rows.extend(parse_np_page(SAMPLE_TEXT));
        assert_eq!(validate_periods(rows).unwrap().len(), 10);
    }

    #[test]
    fn nearby_words_do_not_relabel_a_row() {
        // Words about something else, with no label of their own, are not mistaken for one.
        let rows = parse_np_page(
            "Vacation internships run in the semester breaks of every year Open day 3 May 2026 to 4 May 2026",
        );
        assert!(rows.is_empty(), "{rows:?}");
    }

    #[test]
    fn holidays_are_read_from_a_datastore_reply() {
        let json = r#"{"success":true,"result":{"records":[
            {"_id":1,"date":"2026-12-25","day":"Friday","holiday":"Christmas Day"},
            {"_id":2,"date":"2027-02-06","day":"Saturday","holiday":"Chinese New Year"},
            {"_id":3,"date":"not a date","day":"x","holiday":"Broken"},
            {"_id":4,"date":"2027-03-10","day":"Wednesday","holiday":"  "}]}}"#;
        let holidays = parse_holidays(json);
        assert_eq!(
            holidays,
            vec![
                (day(2026, 12, 25), "Christmas Day".to_owned()),
                (day(2027, 2, 6), "Chinese New Year".to_owned()),
            ]
        );
        assert!(parse_holidays("{}").is_empty());
        assert!(parse_holidays("<html>").is_empty());
    }

    #[test]
    fn the_saved_copy_round_trips_and_a_broken_one_is_ignored() {
        let rows = validate_periods(parse_np_page(SAMPLE_TEXT)).unwrap();
        let cache = Cache {
            fetched_at: 5,
            periods: rows.iter().map(|span| encode_span(*span)).collect(),
            holidays: vec![("2026-12-25".to_owned(), "Christmas Day".to_owned())],
        };
        let text = serde_json::to_string(&cache).unwrap();
        let back: Cache = serde_json::from_str(&text).unwrap();
        let fetched = back.to_fetched();
        assert_eq!(fetched.periods, rows);
        assert_eq!(fetched.holidays, vec![(day(2026, 12, 25), "Christmas Day".to_owned())]);
        // Rows that overlap are dropped as a whole rather than half used.
        let broken = Cache {
            fetched_at: 5,
            periods: vec![("teaching".to_owned(), "2026-01-01".to_owned(), "2026-03-01".to_owned())],
            holidays: Vec::new(),
        };
        assert!(broken.to_fetched().periods.is_empty());
    }
}
