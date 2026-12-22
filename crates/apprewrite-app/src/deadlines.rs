//! Deadlines from the student's Brightspace calendar feed.
//!
//! Brightspace can hand out a private calendar link (Calendar, then Subscribe). The student pastes
//! it once in Settings; this module reads it in the background, keeps the last good copy so the
//! list works offline, and sorts every entry into a kind (assignment, quiz, test, discussion,
//! task) and a phase (due, closes, opens) so the student can hide the ones that are noise, such as
//! the "opens" dates or the eTests (the practice quizzes in the "(eTest)" courses). Nothing here needs the student to be signed in: the link
//! carries its own key, which is why it is never logged.

use apprewrite_platform as platform;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

const CACHE_FILE: &str = "deadlines.json";
/// A saved copy is read again when it is older than this.
const REFRESH_AFTER_SECS: i64 = 15 * 60;
/// After a failed read, wait this long before trying again.
const RETRY_AFTER_SECS: i64 = 90;
/// The largest feed that is read (a term of deadlines is a few hundred kilobytes at most).
const MAX_FEED_BYTES: usize = 6 * 1024 * 1024;
const USER_AGENT: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) NPGo";
/// Singapore is a fixed UTC+8: the feed's UTC times are moved by this much.
pub(crate) const SINGAPORE_OFFSET_SECS: i64 = 8 * 3600;

// MARK: kinds

/// What sort of thing a deadline is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Assignment,
    Quiz,
    /// Tests that need a password or the lockdown browser, and exams.
    Test,
    /// Anything from an "(eTest)" course (the practice and revision material), or called an eTest.
    ETest,
    Discussion,
    Task,
    Other,
}

/// What the date means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Due,
    /// A quiz or an assignment folder stops taking work.
    Closes,
    /// It becomes available: rarely worth a line of its own.
    Opens,
    /// Anything else on the calendar (a session, an office hour).
    Event,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Assignment,
        Kind::Quiz,
        Kind::Test,
        Kind::ETest,
        Kind::Discussion,
        Kind::Task,
        Kind::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Assignment => "Assignments",
            Kind::Quiz => "Quizzes",
            Kind::Test => "Tests",
            Kind::ETest => "eTests",
            Kind::Discussion => "Discussions",
            Kind::Task => "Tasks",
            Kind::Other => "Other",
        }
    }

    /// The short name on a row.
    pub fn short(self) -> &'static str {
        match self {
            Kind::Assignment => "Assignment",
            Kind::Quiz => "Quiz",
            Kind::Test => "Test",
            Kind::ETest => "eTest",
            Kind::Discussion => "Discussion",
            Kind::Task => "Task",
            Kind::Other => "Event",
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Kind::Assignment => "assignment",
            Kind::Quiz => "quiz",
            Kind::Test => "test",
            Kind::ETest => "etest",
            Kind::Discussion => "discussion",
            Kind::Task => "task",
            Kind::Other => "other",
        }
    }
}

/// The settings key that hides a kind.
pub fn kind_key(kind: Kind) -> String {
    format!("kind:{}", kind.slug())
}

/// The settings key that hides the "opens" dates.
pub const OPENS_KEY: &str = "phase:opens";

/// What is hidden until the student says otherwise: the dates a thing opens.
pub fn default_hidden() -> Vec<String> {
    vec![OPENS_KEY.to_owned()]
}

// MARK: a deadline

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deadline {
    pub uid: String,
    pub title: String,
    pub course: String,
    pub kind: Kind,
    pub phase: Phase,
    /// Singapore time, written as seconds as if it were UTC (so no zone is ever applied twice).
    pub stamp: i64,
    pub all_day: bool,
}

impl Deadline {
    pub fn when(&self) -> NaiveDateTime {
        chrono::DateTime::from_timestamp(self.stamp, 0)
            .map(|moment| moment.naive_utc())
            .unwrap_or_default()
    }

    pub fn date(&self) -> NaiveDate {
        self.when().date()
    }

    /// "11:59 PM", or "" for an entry that has no time of day.
    pub fn time_text(&self) -> String {
        if self.all_day {
            return String::new();
        }
        let when = self.when();
        let (hour, minute) = (when.hour(), when.minute());
        let (twelve, suffix) = match hour {
            0 => (12, "AM"),
            1..=11 => (hour, "AM"),
            12 => (12, "PM"),
            _ => (hour - 12, "PM"),
        };
        format!("{twelve}:{minute:02} {suffix}")
    }

    /// The label of the date's meaning: "Due", "Closes" or "Opens".
    pub fn phase_text(&self) -> &'static str {
        match self.phase {
            Phase::Due => "Due",
            Phase::Closes => "Closes",
            Phase::Opens => "Opens",
            Phase::Event => "",
        }
    }
}

// MARK: the filter

/// Whether a deadline is shown, given what the student hid.
pub fn is_visible(item: &Deadline, hidden: &[String]) -> bool {
    let hides = |key: &str| hidden.iter().any(|entry| entry == key);
    if item.phase == Phase::Opens && hides(OPENS_KEY) {
        return false;
    }
    !hides(&kind_key(item.kind))
}

/// The visible deadlines from `from` on (earlier today's are kept: they are still "today"), at
/// most `limit` of them.
pub fn upcoming(items: &[Deadline], hidden: &[String], from: NaiveDate, limit: usize) -> Vec<Deadline> {
    items
        .iter()
        .filter(|item| item.date() >= from && is_visible(item, hidden))
        .take(limit)
        .cloned()
        .collect()
}

/// Days that have at least one visible deadline inside the month shown.
pub fn days_with_deadlines(items: &[Deadline], hidden: &[String], year: i32, month: u32) -> Vec<NaiveDate> {
    let mut days: Vec<NaiveDate> = items
        .iter()
        .filter(|item| item.date().year() == year && item.date().month() == month && is_visible(item, hidden))
        .map(Deadline::date)
        .collect();
    days.dedup();
    days
}

// MARK: reading the feed

/// A link that may be read: `https` (or Apple's `webcal`, which is the same thing). Anything else
/// is refused, so a pasted sentence is never sent anywhere.
pub fn clean_link(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let url = if let Some(rest) = trimmed.strip_prefix("webcal://") {
        format!("https://{rest}")
    } else {
        trimmed.to_owned()
    };
    let rest = url.strip_prefix("https://")?;
    (rest.len() > 4 && !rest.contains(char::is_whitespace) && rest.contains('.')).then_some(url)
}

/// Every deadline in an iCalendar file, soonest first. A feed that does not parse gives none.
pub fn parse_feed(text: &str) -> Vec<Deadline> {
    let mut items: Vec<Deadline> = Vec::new();
    let mut current: Option<Vec<(String, String, String)>> = None;
    for line in unfold(text) {
        let upper = line.to_ascii_uppercase();
        if upper == "BEGIN:VEVENT" || upper == "BEGIN:VTODO" {
            current = Some(Vec::new());
        } else if upper == "END:VEVENT" || upper == "END:VTODO" {
            if let Some(props) = current.take() {
                if let Some(item) = to_deadline(&props) {
                    items.push(item);
                }
            }
        } else if let Some(props) = current.as_mut() {
            if let Some((name, params, value)) = split_property(&line) {
                props.push((name, params, value));
            }
        }
    }
    items.sort_by(|a, b| a.stamp.cmp(&b.stamp).then_with(|| a.title.cmp(&b.title)));
    items.dedup_by(|a, b| a.uid == b.uid && a.stamp == b.stamp);
    items
}

/// Lines with their continuations joined (a line that starts with a space or a tab goes on).
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let raw = raw.trim_end_matches('\r');
        if raw.starts_with(' ') || raw.starts_with('\t') {
            if let Some(last) = lines.last_mut() {
                last.push_str(&raw[1..]);
                continue;
            }
        }
        lines.push(raw.to_owned());
    }
    lines
}

/// `NAME;PARAM=x:value` as (NAME, ";PARAM=x", value), the name in capitals.
fn split_property(line: &str) -> Option<(String, String, String)> {
    // The first colon outside quotes ends the name and its parameters.
    let mut quoted = false;
    let mut at = None;
    for (index, ch) in line.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            ':' if !quoted => {
                at = Some(index);
                break;
            }
            _ => {}
        }
    }
    let at = at?;
    let (head, value) = (&line[..at], &line[at + 1..]);
    let (name, params) = match head.find(';') {
        Some(semi) => (&head[..semi], &head[semi..]),
        None => (head, ""),
    };
    Some((name.to_ascii_uppercase(), params.to_ascii_uppercase(), value.to_owned()))
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push(' '),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find<'a>(props: &'a [(String, String, String)], name: &str) -> Option<&'a (String, String, String)> {
    props.iter().find(|(key, _, _)| key == name)
}

fn to_deadline(props: &[(String, String, String)]) -> Option<Deadline> {
    if let Some((_, _, status)) = find(props, "STATUS") {
        let status = status.to_ascii_uppercase();
        if status == "CANCELLED" || status == "COMPLETED" {
            return None;
        }
    }
    let summary = unescape(&find(props, "SUMMARY")?.2);
    if summary.is_empty() {
        return None;
    }
    let (_, params, value) = find(props, "DUE").or_else(|| find(props, "DTSTART"))?;
    let (stamp, all_day) = parse_moment(value, params)?;
    let description = find(props, "DESCRIPTION").map(|(_, _, text)| unescape(text)).unwrap_or_default();
    let location = find(props, "LOCATION").map(|(_, _, text)| unescape(text)).unwrap_or_default();
    let categories = find(props, "CATEGORIES").map(|(_, _, text)| unescape(text)).unwrap_or_default();
    let uid = find(props, "UID").map(|(_, _, text)| text.trim().to_owned()).unwrap_or_default();
    let (title, phase) = split_phase(&summary);
    let course = if !location.is_empty() { location } else { categories };
    let kind = classify(&title, &description, &course);
    Some(Deadline {
        uid: if uid.is_empty() { format!("{title}@{stamp}") } else { uid },
        title,
        course,
        kind,
        phase,
        stamp,
        all_day,
    })
}

/// A date or date-time from the feed, as Singapore time. A time ending in Z is UTC and is moved
/// to Singapore; one without it is taken to be Singapore time already.
fn parse_moment(value: &str, params: &str) -> Option<(i64, bool)> {
    let value = value.trim();
    let all_day = params.contains("VALUE=DATE") && !params.contains("VALUE=DATE-TIME") || value.len() == 8;
    if all_day {
        let day = NaiveDate::parse_from_str(value.get(..8)?, "%Y%m%d").ok()?;
        return Some((day.and_hms_opt(0, 0, 0)?.and_utc().timestamp(), true));
    }
    let utc = value.ends_with('Z') || value.ends_with('z');
    let digits = value.trim_end_matches(['Z', 'z']);
    let naive = NaiveDateTime::parse_from_str(digits, "%Y%m%dT%H%M%S").ok()?;
    let mut stamp = naive.and_utc().timestamp();
    if utc {
        stamp += SINGAPORE_OFFSET_SECS;
    }
    Some((stamp, false))
}

/// "Essay 2 - Due" → ("Essay 2", Due).
fn split_phase(summary: &str) -> (String, Phase) {
    const TAILS: [(&str, Phase); 12] = [
        ("availability ends", Phase::Closes),
        ("availability starts", Phase::Opens),
        ("availability start", Phase::Opens),
        ("availability end", Phase::Closes),
        ("end date", Phase::Closes),
        ("start date", Phase::Opens),
        ("due date", Phase::Due),
        ("due", Phase::Due),
        ("closes", Phase::Closes),
        ("opens", Phase::Opens),
        ("ends", Phase::Closes),
        ("starts", Phase::Opens),
    ];
    let lower = summary.to_ascii_lowercase();
    for (tail, phase) in TAILS {
        for separator in [" - ", " – ", " — ", ": ", " | "] {
            let suffix = format!("{separator}{tail}");
            if lower.ends_with(&suffix) {
                let cut = summary.len() - suffix.len();
                let title = summary[..cut].trim();
                if !title.is_empty() {
                    return (title.to_owned(), phase);
                }
            }
        }
    }
    // "Due: Essay 2" the other way round.
    for (head, phase) in [("due: ", Phase::Due), ("due - ", Phase::Due)] {
        if lower.starts_with(head) && summary.len() > head.len() {
            return (summary[head.len()..].trim().to_owned(), phase);
        }
    }
    (summary.to_owned(), Phase::Event)
}

/// The lower-case words of a text (letters and digits; everything else separates).
fn words(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether one of `list` is a whole word of the text, or that word with an "s" ("exams"): never
/// a piece of a longer word ("examples" is not "exam", "label" is not "lab").
fn has_word(text: &[String], list: &[&str]) -> bool {
    text.iter().any(|word| {
        list.iter()
            .any(|wanted| word == wanted || (word.len() == wanted.len() + 1 && word.starts_with(wanted) && word.ends_with('s')))
    })
}

/// An eTest: the practice and revision material that lives in a course called "(eTest) ...", whose
/// code ends in "-ET". The word eTest in a title counts too.
fn is_etest(course: &[String], title: &[String], description: &[String]) -> bool {
    let named = |text: &[String]| {
        has_word(text, &["etest"]) || text.windows(2).any(|pair| pair[0] == "e" && has_word(&pair[1..], &["test"]))
    };
    // A course code such as 26S2-28DIGF_012422-ET: the word "et" next to a word that starts with a digit.
    let code = course.iter().any(|word| word == "et") && course.iter().any(|word| word.starts_with(|ch: char| ch.is_ascii_digit()));
    named(course) || named(title) || named(description) || code
}

/// The kind of a deadline.
///
/// An eTest is whatever comes from an "(eTest)" course. A test is one that asks for a password or the
/// lockdown browser, or that is called a test or an exam (unless it is only revision for one). The
/// rest is told from the words of the title, whole words only, and failing that from the
/// Brightspace address in the description (which names the tool it belongs to).
fn classify(title: &str, description: &str, course: &str) -> Kind {
    let title_words = words(title);
    let description_words = words(description);
    let course_words = words(course);
    if is_etest(&course_words, &title_words, &description_words) {
        return Kind::ETest;
    }
    if has_word(&title_words, &["discussion", "forum"]) {
        return Kind::Discussion;
    }
    let spoken = format!("{} {}", title.to_lowercase(), description.to_lowercase());
    let locked = ["lockdown", "lock down", "respondus", "safe exam browser", "password"]
        .iter()
        .any(|hint| spoken.contains(hint));
    let revision = has_word(
        &title_words,
        &[
            "revision", "revise", "practice", "past", "mock", "sample", "review", "prepare", "preparation", "tutorial", "guide",
            "briefing", "video", "solution", "answer", "paper", "consultation",
        ],
    );
    let called_a_test =
        has_word(&title_words, &["test", "exam", "examination", "midterm"]) || spoken.contains("final assessment");
    if locked || (called_a_test && !revision) {
        return Kind::Test;
    }
    if has_word(&title_words, &["quiz", "quizzes"]) {
        return Kind::Quiz;
    }
    if has_word(
        &title_words,
        &[
            "assignment", "assgn", "essay", "report", "project", "worksheet", "submission", "presentation", "reflection", "lab",
            "homework",
        ],
    ) {
        return Kind::Assignment;
    }
    let has = |text: &str, words: &[&str]| words.iter().any(|word| text.contains(word));
    let description = description.to_ascii_lowercase();
    if has(&description, &["/discussions/", "/discussion/"]) {
        return Kind::Discussion;
    }
    if has(&description, &["/quizzing/", "/quizzes/", "/quiz/"]) {
        return Kind::Quiz;
    }
    if has(&description, &["/dropbox/", "/assignments/", "folders_submissions"]) {
        return Kind::Assignment;
    }
    if has(&description, &["/checklist", "/tasks/"]) {
        return Kind::Task;
    }
    Kind::Other
}

// MARK: what the app holds

#[derive(Default)]
struct Store {
    link: String,
    items: Arc<Vec<Deadline>>,
    fetched_at: i64,
    attempted_at: i64,
    in_flight: bool,
    error: Option<String>,
    loaded_cache_for: String,
    force: bool,
}

fn store() -> std::sync::MutexGuard<'static, Store> {
    static STORE: std::sync::OnceLock<Mutex<Store>> = std::sync::OnceLock::new();
    STORE
        .get_or_init(|| Mutex::new(Store::default()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What the screens read: the deadlines (cheap to clone, it is shared) and how the reading is going.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub items: Arc<Vec<Deadline>>,
    pub has_link: bool,
    pub loading: bool,
    pub error: Option<String>,
    /// Seconds since the epoch of the last good read, 0 if none.
    pub fetched_at: i64,
}

pub fn snapshot() -> Snapshot {
    let store = store();
    Snapshot {
        items: Arc::clone(&store.items),
        has_link: !store.link.is_empty(),
        loading: store.in_flight,
        error: store.error.clone(),
        fetched_at: store.fetched_at,
    }
}

/// Read the feed again at the next `tick`, whatever the age of the saved copy.
pub fn refresh_now() {
    store().force = true;
}

/// Called every frame with the link from Settings: starts a background read when there is one to
/// do (a new link, a stale copy, a refresh asked for). The frame never waits on it.
pub fn tick(ctx: &egui::Context, link_text: &str) {
    if cfg!(test) {
        return;
    }
    let link = clean_link(link_text).unwrap_or_default();
    let now = chrono::Utc::now().timestamp();
    let mut guard = store();
    if guard.link != link {
        // A different link: what was held belongs to the old one.
        guard.link = link.clone();
        guard.items = Arc::new(Vec::new());
        guard.fetched_at = 0;
        guard.attempted_at = 0;
        guard.error = if link.is_empty() && !link_text.trim().is_empty() {
            Some("That is not a link Brightspace gave you. It should start with https://".to_owned())
        } else {
            None
        };
        guard.loaded_cache_for = String::new();
    }
    if link.is_empty() || guard.in_flight {
        return;
    }
    if guard.loaded_cache_for != link {
        guard.loaded_cache_for = link.clone();
        if let Some(cache) = read_cache(&link) {
            guard.items = Arc::new(cache.items);
            guard.fetched_at = cache.fetched_at;
            ctx.request_repaint();
        }
    }
    let age = now - guard.fetched_at;
    // A failed read is tried again after a short wait, not left until the copy is 15 minutes old.
    let due = guard.force
        || guard.fetched_at == 0
        || guard.error.is_some()
        || !(0..REFRESH_AFTER_SECS).contains(&age);
    let waited = now - guard.attempted_at >= if guard.error.is_some() { RETRY_AFTER_SECS } else { 5 };
    if !due || !waited {
        return;
    }
    guard.force = false;
    guard.in_flight = true;
    guard.attempted_at = now;
    drop(guard);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let result = fetch(&link);
        let mut guard = store();
        // The link may have changed while the read was running: that answer is not wanted.
        if guard.link == link {
            match result {
                Ok(items) => {
                    guard.items = Arc::new(items.clone());
                    guard.fetched_at = chrono::Utc::now().timestamp();
                    guard.error = None;
                    write_cache(&link, &items, guard.fetched_at);
                }
                Err(message) => guard.error = Some(message),
            }
        }
        guard.in_flight = false;
        drop(guard);
        ctx.request_repaint();
    });
}

fn fetch(link: &str) -> Result<Vec<Deadline>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(StdDuration::from_secs(20))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|_| "Could not start the read.".to_owned())?;
    let response = client
        .get(link)
        .send()
        .map_err(|_| "Could not reach Brightspace. Showing the last copy.".to_owned())?;
    if !response.status().is_success() {
        return Err(format!(
            "Brightspace did not accept the link (code {}). Make a new one in Calendar, Subscribe.",
            response.status().as_u16()
        ));
    }
    let bytes = response
        .bytes()
        .map_err(|_| "The calendar did not finish loading.".to_owned())?;
    if bytes.len() > MAX_FEED_BYTES {
        return Err("That calendar is too large to read.".to_owned());
    }
    let text = String::from_utf8_lossy(&bytes);
    if !text.trim_start().to_ascii_uppercase().starts_with("BEGIN:VCALENDAR") {
        return Err("That link is not a calendar feed. Copy the one from Calendar, Subscribe.".to_owned());
    }
    Ok(parse_feed(&text))
}

// MARK: saved copy

#[derive(Serialize, Deserialize, Default)]
struct Cache {
    /// A fingerprint of the link the copy was made from (never the link itself).
    link_fingerprint: u64,
    fetched_at: i64,
    items: Vec<Deadline>,
}

fn fingerprint(link: &str) -> u64 {
    // FNV-1a: only to tell one link from another, not a secret.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in link.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn cache_path() -> Option<std::path::PathBuf> {
    platform::cache_dir().map(|dir| dir.join(CACHE_FILE))
}

fn read_cache(link: &str) -> Option<Cache> {
    let text = std::fs::read_to_string(cache_path()?).ok()?;
    let cache: Cache = serde_json::from_str(&text).ok()?;
    (cache.link_fingerprint == fingerprint(link)).then_some(cache)
}

fn write_cache(link: &str, items: &[Deadline], fetched_at: i64) {
    let Some(path) = cache_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let cache = Cache { link_fingerprint: fingerprint(link), fetched_at, items: items.to_vec() };
    if let Ok(text) = serde_json::to_string(&cache) {
        let _ = std::fs::write(path, text);
    }
}

/// Put a link and a list straight into the store (screens are tested without the network).
#[cfg(test)]
pub fn set_for_test(link: &str, items: Vec<Deadline>) {
    let mut store = store();
    store.link = link.to_owned();
    store.items = Arc::new(items);
    store.fetched_at = chrono::Utc::now().timestamp();
    store.error = None;
}

// MARK: text for rows

/// "Today", "Tomorrow", "Wed 24 Dec", or "Overdue" style heading for a day.
pub fn day_heading(day: NaiveDate, today: NaiveDate) -> String {
    let days = (day - today).num_days();
    match days {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        -1 => "Yesterday".to_owned(),
        2..=6 => day.format("%A").to_string(),
        _ => day.format("%a %-d %b").to_string(),
    }
}

/// "in 3 days", "today", "tomorrow", "2 days ago" for a deadline's day.
pub fn relative(day: NaiveDate, today: NaiveDate) -> String {
    let days = (day - today).num_days();
    match days {
        0 => "today".to_owned(),
        1 => "tomorrow".to_owned(),
        -1 => "yesterday".to_owned(),
        d if d > 1 => format!("in {d} days"),
        d => format!("{} days ago", -d),
    }
}

/// The start of the week window used by Home: deadlines up to this many days ahead.
pub const HOME_WINDOW_DAYS: i64 = 7;

pub fn within_days(from: NaiveDate, days: i64) -> NaiveDate {
    from + Duration::days(days)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:a1@d2l\r\nSUMMARY:Assignment 1 - Due\r\nDTSTART:20261224T155900Z\r\nDESCRIPTION:Open https://x.brightspace.com/d2l/lms/dropbox/user/folders_submissions.d2l\r\nLOCATION:ABC1234 Maths\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a2@d2l\r\nSUMMARY:Assignment 1 - Availability Starts\r\nDTSTART:20261201T000000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a3@d2l\r\nSUMMARY:eTest 2 (Week 7) - Availability Ends\r\nDTSTART:20261223T150000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a4@d2l\r\nSUMMARY:Week 5 Discussion\r\n  Topic - Due\r\nDTSTART:20261222T100000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a5@d2l\r\nSUMMARY:Cancelled thing - Due\r\nSTATUS:CANCELLED\r\nDTSTART:20261222T100000Z\r\nEND:VEVENT\r\n\
BEGIN:VTODO\r\nUID:t1\r\nSUMMARY:Read chapter 3\r\nDUE;VALUE=DATE:20261226\r\nDESCRIPTION:see /d2l/le/checklist/1\r\nEND:VTODO\r\n\
END:VCALENDAR\r\n";

    fn feed() -> Vec<Deadline> {
        parse_feed(FEED)
    }

    #[test]
    fn it_reads_every_entry_soonest_first_and_skips_cancelled_ones() {
        let items = feed();
        let titles: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Assignment 1", "Week 5 Discussion Topic", "eTest 2 (Week 7)", "Assignment 1", "Read chapter 3"]
        );
    }

    #[test]
    fn utc_times_become_singapore_times_and_dates_stay_dates() {
        let items = feed();
        let due = items.iter().find(|item| item.uid == "a1@d2l").unwrap();
        // 15:59 UTC on the 24th is 23:59 in Singapore the same day.
        assert_eq!(due.when().to_string(), "2026-12-24 23:59:00");
        assert_eq!(due.time_text(), "11:59 PM");
        // 15:00 UTC on the 23rd is 23:00 Singapore time.
        let test = items.iter().find(|item| item.uid == "a3@d2l").unwrap();
        assert_eq!(test.when().to_string(), "2026-12-23 23:00:00");
        let todo = items.iter().find(|item| item.uid == "t1").unwrap();
        assert!(todo.all_day);
        assert_eq!(todo.date(), NaiveDate::from_ymd_opt(2026, 12, 26).unwrap());
        assert_eq!(todo.time_text(), "");
    }

    #[test]
    fn a_time_that_crosses_midnight_in_singapore_moves_to_the_next_day() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:x\nSUMMARY:Late - Due\nDTSTART:20261224T170000Z\nEND:VEVENT\nEND:VCALENDAR\n";
        let items = parse_feed(text);
        assert_eq!(items[0].when().to_string(), "2026-12-25 01:00:00");
    }

    #[test]
    fn kinds_and_phases_come_from_the_title_and_the_address() {
        let items = feed();
        let by = |uid: &str| items.iter().find(|item| item.uid == uid).unwrap();
        assert_eq!((by("a1@d2l").kind, by("a1@d2l").phase), (Kind::Assignment, Phase::Due));
        assert_eq!((by("a2@d2l").kind, by("a2@d2l").phase), (Kind::Assignment, Phase::Opens));
        assert_eq!((by("a3@d2l").kind, by("a3@d2l").phase), (Kind::ETest, Phase::Closes));
        assert_eq!((by("a4@d2l").kind, by("a4@d2l").phase), (Kind::Discussion, Phase::Due));
        // No word in the title, but a checklist address in the description.
        assert_eq!(by("t1").kind, Kind::Task);
        assert_eq!(by("a1@d2l").course, "ABC1234 Maths");
    }

    fn kind_of(title: &str, description: &str, course: &str) -> Kind {
        classify(title, description, course)
    }

    /// The titles from a real calendar that were wrong: "Examples" is not "exam", and the practice
    /// material in the eTest courses is eTest, not Test.
    #[test]
    fn words_are_whole_words_and_etests_come_from_their_course() {
        let course = "ENGINEERING MATHEMATICS 2";
        assert_eq!(kind_of("Chapter 3 (Video Examples)", "", course), Kind::Other);
        assert_eq!(kind_of("Chapter 4 (Video Examples)", "see /d2l/lms/quizzing/user/x.d2l", course), Kind::Quiz);
        assert_eq!(kind_of("Written Test Revision", "", course), Kind::Other);
        assert_eq!(kind_of("Revision for Written Test, Common Test and Exam", "", course), Kind::Other);
        assert_eq!(kind_of("Common Test Chapter Revisions and Past Year Papers", "", course), Kind::Other);
        assert_eq!(kind_of("Table label", "", course), Kind::Other);
        // The same titles inside an eTest course are eTests.
        let etest = "(eTest) ENGINEERING MATHEMATICS 2 (28EMAT_012421)";
        assert_eq!(kind_of("Chapter 3 (Video Examples)", "", etest), Kind::ETest);
        assert_eq!(kind_of("Written Test Revision", "", etest), Kind::ETest);
        assert_eq!(kind_of("Chapter 3", "", "26S2-28DIGF_012422-ET"), Kind::ETest);
        assert_eq!(kind_of("eTest 2 (Week 7)", "", course), Kind::ETest);
        assert_eq!(kind_of("E-Test 1", "", course), Kind::ETest);
        // A test is one that asks for a password or the lockdown browser, or is called a test.
        assert_eq!(kind_of("Chapter 5 Quiz", "Requires Respondus LockDown Browser", course), Kind::Test);
        assert_eq!(kind_of("Chapter 5 Quiz", "Password: given in class", course), Kind::Test);
        assert_eq!(kind_of("Common Test 1", "", course), Kind::Test);
        assert_eq!(kind_of("Midterm exams", "", course), Kind::Test);
        assert_eq!(kind_of("Chapter 5 Quiz", "", course), Kind::Quiz);
        assert_eq!(kind_of("Lab reports", "", course), Kind::Assignment);
        assert_eq!(kind_of("Week 3 Discussion", "", etest), Kind::ETest);
        assert_eq!(kind_of("Week 3 Discussion", "", course), Kind::Discussion);
    }

    #[test]
    fn the_filter_hides_what_the_student_hid() {
        let items = feed();
        let hidden = default_hidden();
        let shown: Vec<&str> = items.iter().filter(|item| is_visible(item, &hidden)).map(|item| item.uid.as_str()).collect();
        assert!(!shown.contains(&"a2@d2l"), "the opens date is hidden by default");
        assert_eq!(shown.len(), 4);
        let hidden = vec![OPENS_KEY.to_owned(), kind_key(Kind::ETest)];
        assert!(!items.iter().filter(|item| is_visible(item, &hidden)).any(|item| item.kind == Kind::ETest));
        assert_eq!(items.iter().filter(|item| is_visible(item, &hidden)).count(), 3);
        let nothing_hidden: Vec<String> = Vec::new();
        assert_eq!(items.iter().filter(|item| is_visible(item, &nothing_hidden)).count(), 5);
    }

    #[test]
    fn upcoming_starts_today_and_respects_the_limit_and_the_filter() {
        let items = feed();
        let today = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        let list = upcoming(&items, &default_hidden(), today, 2);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title, "eTest 2 (Week 7)");
        assert_eq!(list[1].title, "Assignment 1");
        let december = days_with_deadlines(&items, &default_hidden(), 2026, 12);
        assert_eq!(december.len(), 4);
    }

    #[test]
    fn only_https_links_are_read() {
        assert_eq!(clean_link(" webcal://school.brightspace.com/d2l/le/calendar/feed/user/feed.ics?token=abc ").unwrap(),
            "https://school.brightspace.com/d2l/le/calendar/feed/user/feed.ics?token=abc");
        assert!(clean_link("https://school.brightspace.com/feed.ics").is_some());
        assert!(clean_link("http://school.brightspace.com/feed.ics").is_none());
        assert!(clean_link("file:///etc/passwd").is_none());
        assert!(clean_link("my link is somewhere").is_none());
        assert!(clean_link("").is_none());
    }

    #[test]
    fn folded_lines_and_escapes_are_undone() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:y\nSUMMARY:Lab report\\, part 1\n  - Due\nDTSTART;TZID=Asia/Singapore:20261230T120000\nEND:VEVENT\nEND:VCALENDAR\n";
        let items = parse_feed(text);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Lab report, part 1");
        assert_eq!(items[0].when().to_string(), "2026-12-30 12:00:00");
    }

    #[test]
    fn headings_and_relative_words() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        assert_eq!(day_heading(today, today), "Today");
        assert_eq!(day_heading(today + Duration::days(1), today), "Tomorrow");
        assert_eq!(day_heading(today + Duration::days(3), today), "Friday");
        assert_eq!(day_heading(today + Duration::days(10), today), "Fri 1 Jan");
        assert_eq!(relative(today + Duration::days(4), today), "in 4 days");
        assert_eq!(relative(today - Duration::days(2), today), "2 days ago");
    }

    #[test]
    fn a_saved_copy_is_only_used_for_the_link_it_came_from() {
        assert_ne!(fingerprint("https://a.example.com/x"), fingerprint("https://a.example.com/y"));
    }
}
