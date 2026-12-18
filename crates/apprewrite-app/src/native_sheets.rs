//! The app's pop-up sheets (Add class, Export, Import, Class details, Saved timetables, the late
//! remark) as real iOS sheets.
//!
//! They used to be drawn by egui, frame by frame, which never moved like Apple's own sheets. On
//! iOS they are now a `UISheetPresentationController` written in Swift (`FormSheet.swift`): the
//! system's rise and spring, rounded top, dimmed page behind and swipe down to close.
//!
//! Rust still owns every piece of state. Once a frame `NativeSheets::sync` builds a JSON snapshot
//! of whichever overlay is open and hands it to Swift; Swift reports what the student does
//! (`sheet_field`, `sheet_pick`, `sheet_tap`, `sheet_left`, `sheet_right`, `sheet_back`,
//! `sheet_closed`) and `apply_event` turns that into the same state changes the egui sheets made.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use apprewrite_api::model::{UiClass, weekday_name};
use apprewrite_api::view::ClassDetailsState;
use apprewrite_service::state::AppState;

/// Which overlay is showing, in the order `AppState::dismiss_overlay` closes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    SavedView,
    SavedList,
    Detail,
    Add,
    Export,
    Import,
    Remark,
}

/// The overlay on top, if it is one of the native sheets.
pub fn active(state: &AppState) -> Option<Kind> {
    if state.saved_view().is_some() {
        Some(Kind::SavedView)
    } else if state.saved_list_open() {
        Some(Kind::SavedList)
    } else if state.selected_class().is_some() {
        Some(Kind::Detail)
    } else if state.add_open() {
        Some(Kind::Add)
    } else if state.export_open() {
        Some(Kind::Export)
    } else if state.import_open() {
        Some(Kind::Import)
    } else if state.attendance_remark_open() {
        Some(Kind::Remark)
    } else {
        None
    }
}

/// Until when the Export sheet's button says "Copied".
static COPIED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

fn copied_now() -> bool {
    COPIED_UNTIL
        .lock()
        .ok()
        .and_then(|until| *until)
        .is_some_and(|until| Instant::now() < until)
}

// --- Rows -------------------------------------------------------------------------------

fn heading(text: &str, pill: Option<&str>) -> Value {
    json!({ "t": "heading", "text": text, "pill": pill })
}

fn value_row(id: &str, title: &str, subtitle: &str, value: &str, chevron: bool) -> Value {
    json!({ "t": "value", "id": id, "title": title, "subtitle": subtitle, "value": value, "chevron": chevron })
}

fn field(id: &str, title: &str, value: &str, placeholder: &str, max: usize, keyboard: &str) -> Value {
    json!({
        "t": "field", "id": id, "title": title, "value": value,
        "placeholder": placeholder, "max": max, "keyboard": keyboard,
    })
}

fn button(id: &str, title: &str, destructive: bool) -> Value {
    json!({ "t": "button", "id": id, "title": title, "destructive": destructive })
}

fn note(text: &str) -> Value {
    json!({ "t": "note", "text": text })
}

fn section(header: &str, rows: Vec<Value>) -> Value {
    json!({ "header": header, "rows": rows })
}

fn error_section(text: &str) -> Option<Value> {
    (!text.is_empty()).then(|| json!({ "header": "", "rows": [ { "t": "error", "text": text } ] }))
}

fn page(title: &str, left: Option<&str>, right: Option<&str>, sections: Vec<Value>) -> Value {
    json!({ "title": title, "left": left, "right": right, "sections": sections })
}

const WEEKDAYS: [&str; 5] = ["Mon", "Tue", "Wed", "Thu", "Fri"];

fn saved_date(saved_at: &str) -> &str {
    if saved_at.is_empty() {
        return "date unknown";
    }
    saved_at.get(..10).unwrap_or(saved_at)
}

// --- Pages ------------------------------------------------------------------------------

fn add_page(state: &AppState) -> Value {
    let form = state.add_form();
    let day = usize::from(form.weekday.unwrap_or(0)).min(4);
    let mut sections = vec![
        section(
            "Class",
            vec![field("subject", "Subject", &form.subject, "Industrial Automation", 0, "text")],
        ),
        section(
            "Weekday",
            vec![
                json!({ "t": "segment", "id": "weekday", "options": WEEKDAYS, "index": day }),
                note("The class repeats every week."),
            ],
        ),
        section(
            "Time",
            vec![
                field("start", "Starts", &form.start, "09:00", 5, "numbers"),
                field("end", "Ends", &form.end, "10:00", 5, "numbers"),
            ],
        ),
        section(
            "Location",
            vec![
                field("blk", "Block", &form.blk, "Blk 37", 3, "numbers"),
                field("unit", "Unit", &form.unit, "04-02", 5, "numbers"),
            ],
        ),
    ];
    sections.extend(error_section(state.add_error()));
    page("Add class", Some("Cancel"), Some("Add"), sections)
}

fn export_page(state: &AppState) -> Value {
    let text = state.export_timetable_json();
    page(
        "Export timetable",
        Some("Close"),
        Some(if copied_now() { "Copied" } else { "Copy" }),
        vec![
            section("", vec![note("Share this JSON. It contains this week's timetable entries only.")]),
            section(
                "",
                vec![json!({ "t": "textbox", "id": "export", "value": text, "editable": false, "placeholder": "", "lines": 10 })],
            ),
        ],
    )
}

fn import_page(state: &mut AppState) -> Value {
    let text = state.import_text_mut().clone();
    let mut sections = vec![
        section(
            "",
            vec![note(
                "Paste an exported NPGo timetable or a JSON array of classes. It is saved under the owner's name in Saved timetables.",
            )],
        ),
        section(
            "",
            vec![json!({
                "t": "textbox", "id": "import", "value": text, "editable": true,
                "placeholder": "{ \"format\": \"npgo.timetable\", … }", "lines": 8,
            })],
        ),
    ];
    sections.extend(error_section(state.import_error()));
    page("Import timetable", Some("Cancel"), Some("Import"), sections)
}

fn teacher_rows(state: &ClassDetailsState) -> Vec<Value> {
    match state {
        ClassDetailsState::Pending => vec![json!({ "t": "spinner", "text": "Loading teacher details…" })],
        ClassDetailsState::Unavailable => vec![note("Teacher details unavailable")],
        ClassDetailsState::Loaded(teachers) if teachers.is_empty() => {
            vec![note("No teacher listed for this class")]
        }
        ClassDetailsState::Loaded(teachers) => teachers
            .iter()
            .map(|teacher| {
                json!({
                    "t": "teacher", "name": teacher.name, "email": teacher.email,
                    "id": format!("copy:{}", teacher.email),
                })
            })
            .collect(),
    }
}

fn detail_page(state: &AppState, class: &UiClass) -> Value {
    let mut sections = vec![section("", vec![heading(&class.subject, class.kind.tag())])];
    let day = weekday_name(class.date);
    let mut when = Vec::new();
    if class.repeat_weekly {
        when.push(value_row("", "Repeats", "", &format!("Every {day}"), false));
    } else {
        when.push(value_row("", "Date", &class.date.format("%A, %d %B %Y").to_string(), "", false));
    }
    when.push(value_row("", "Time", "", &format!("{} – {}", class.start, class.end), false));
    sections.push(section("When", when));

    let has_location = !class.location.trim().is_empty();
    let mut place = vec![value_row(
        if has_location && apprewrite_platform::HAS_NATIVE_NAV { "location" } else { "" },
        "Location",
        "",
        if has_location { class.location.as_str() } else { "—" },
        has_location && apprewrite_platform::HAS_NATIVE_NAV,
    )];
    if !class.seat.is_empty() {
        place.push(value_row("", "Seat", "", &class.seat, false));
    }
    if !class.module_id.is_empty() {
        place.push(value_row("", "Module", "", &class.module_id, false));
    }
    sections.push(section("Where", place));

    if let Some(teachers) = state.class_details(&class.key) {
        sections.push(section("Teachers", teacher_rows(teachers)));
    }
    if state.can_delete_custom(&class.key) {
        sections.push(section("", vec![button("delete", "Delete class", true)]));
    }
    page("Class", None, Some("Done"), sections)
}

fn saved_list_page(state: &AppState) -> Value {
    let entries = state.saved_timetables();
    let mut sections = Vec::new();
    if entries.is_empty() {
        sections.push(section(
            "",
            vec![note("No saved timetables yet. Import an exported timetable to save it here.")],
        ));
    }
    for entry in entries {
        let info = format!("{} class(es) · saved {}", entry.classes.len(), saved_date(&entry.saved_at));
        sections.push(section(
            "",
            vec![
                value_row(&format!("view:{}", entry.id), &entry.owner, &info, "", true),
                button(&format!("del:{}", entry.id), "Delete", true),
            ],
        ));
    }
    page("Saved timetables", None, Some("Done"), sections)
}

fn saved_view_page(state: &AppState, id: &str) -> Option<Value> {
    let entry = state.saved_timetable(id)?;
    let today = chrono::Local::now().date_naive();
    let mut classes: Vec<UiClass> = entry
        .classes
        .iter()
        .filter_map(|class| apprewrite_api::model::class_on_date(class, today))
        .collect();
    classes.sort_by(|a, b| a.start.cmp(&b.start));
    let mut sections = vec![section("", vec![note("Classes today")])];
    if classes.is_empty() {
        sections.push(section("", vec![note("No classes today.")]));
    }
    for class in &classes {
        let place = if class.location.trim().is_empty() { "—" } else { class.location.as_str() };
        sections.push(section(
            "",
            vec![value_row("", &class.subject, &format!("{} – {} · {}", class.start, class.end, place), "", false)],
        ));
    }
    Some(page(&entry.owner, None, Some("Done"), sections))
}

fn remark_page(state: &mut AppState) -> Value {
    let text = state.attendance_remark_draft_mut().clone();
    page(
        "Remark or reason",
        Some("Cancel"),
        Some("Submit"),
        vec![
            section(
                "",
                vec![note("Explain why you were late. This is sent with your attendance record.")],
            ),
            section(
                "",
                vec![json!({
                    "t": "textbox", "id": "remark", "value": text, "editable": true,
                    "placeholder": "Reason for the late check-in", "lines": 5,
                })],
            ),
        ],
    )
}

/// The JSON for the overlay that is open, or `None` when no native sheet should be showing.
pub fn snapshot(state: &mut AppState) -> Option<String> {
    let kind = active(state)?;
    let pages: Vec<Value> = match kind {
        Kind::SavedView => {
            let id = state.saved_view().map(str::to_owned)?;
            vec![saved_list_page(state), saved_view_page(state, &id)?]
        }
        Kind::SavedList => vec![saved_list_page(state)],
        Kind::Detail => {
            let class = state.selected_class().cloned()?;
            vec![detail_page(state, &class)]
        }
        Kind::Add => vec![add_page(state)],
        Kind::Export => vec![export_page(state)],
        Kind::Import => vec![import_page(state)],
        Kind::Remark => vec![remark_page(state)],
    };
    let tall = matches!(kind, Kind::Export | Kind::Import);
    Some(
        json!({
            "kind": format!("{kind:?}"),
            "tall": tall,
            "pages": pages,
        })
        .to_string(),
    )
}

// --- Events -----------------------------------------------------------------------------

fn limit(text: &str, max: usize) -> String {
    if max == 0 { text.to_owned() } else { text.chars().take(max).collect() }
}

/// Close every native sheet that is open (the student swiped the sheet away).
fn close_all(state: &mut AppState) {
    let mut guard = 0;
    while active(state).is_some() && guard < 8 {
        if !state.dismiss_overlay() {
            break;
        }
        guard += 1;
    }
}

/// Handle one event from the Swift sheet. Returns whether the key was one of this module's.
pub fn apply_event(state: &mut AppState, key: &str, value: &str) -> bool {
    if !key.starts_with("sheet_") {
        return false;
    }
    let Some(kind) = active(state) else {
        // The sheet was already gone when the event arrived (a late swipe): nothing to do.
        return true;
    };
    match key {
        "sheet_closed" => close_all(state),
        "sheet_back" => {
            state.dismiss_overlay();
        }
        "sheet_field" => {
            let (id, text) = value.split_once(':').unwrap_or((value, ""));
            match (kind, id) {
                (Kind::Add, "subject") => state.add_form_mut().subject = text.to_owned(),
                (Kind::Add, "start") => state.add_form_mut().start = limit(text, 5),
                (Kind::Add, "end") => state.add_form_mut().end = limit(text, 5),
                (Kind::Add, "blk") => state.add_form_mut().blk = limit(text, 3),
                (Kind::Add, "unit") => state.add_form_mut().unit = limit(text, 5),
                (Kind::Import, "import") => *state.import_text_mut() = text.to_owned(),
                (Kind::Remark, "remark") => *state.attendance_remark_draft_mut() = text.to_owned(),
                _ => {}
            }
            if kind == Kind::Add {
                // Any edit invalidates the previous inline error; the next submit validates again.
                state.clear_add_error();
            }
        }
        "sheet_pick" => {
            let (id, index) = value.split_once(':').unwrap_or((value, "0"));
            if kind == Kind::Add && id == "weekday" {
                if let Ok(index) = index.parse::<u8>() {
                    state.add_form_mut().weekday = Some(index.min(4));
                    state.clear_add_error();
                }
            }
        }
        "sheet_left" => match kind {
            Kind::Remark => state.close_attendance_remark(),
            _ => close_all(state),
        },
        "sheet_right" => match kind {
            Kind::Add => {
                let _ = state.add_custom_class();
            }
            Kind::Export => {
                let json = state.export_timetable_json();
                if apprewrite_platform::copy_to_clipboard(&json).is_err() {
                    // No other clipboard route here: the sheet just shows the text.
                }
                if let Ok(mut until) = COPIED_UNTIL.lock() {
                    *until = Some(Instant::now() + Duration::from_millis(2500));
                }
                state.note_timetable_copied();
            }
            Kind::Import => {
                let _ = state.import_timetable_from_text();
            }
            Kind::Remark => {
                state.submit_attendance_remark();
            }
            Kind::Detail | Kind::SavedList | Kind::SavedView => close_all(state),
        },
        "sheet_tap" => match kind {
            Kind::Detail => {
                let Some(class) = state.selected_class().cloned() else { return true };
                if value == "location" && !class.location.trim().is_empty() {
                    crate::native_settings::set_map_destination(&class.location);
                    state.dismiss_overlay();
                    state.navigate(apprewrite_api::Screen::Map);
                } else if value == "delete" {
                    state.delete_custom_class(&class.key);
                } else if let Some(email) = value.strip_prefix("copy:") {
                    let _ = apprewrite_platform::copy_to_clipboard(email);
                    state.note_teacher_email_copied();
                }
            }
            Kind::SavedList => {
                if let Some(id) = value.strip_prefix("view:") {
                    state.open_saved_view(id);
                } else if let Some(id) = value.strip_prefix("del:") {
                    let _ = state.delete_saved_timetable(id);
                }
            }
            _ => {}
        },
        _ => {}
    }
    true
}

// --- Syncing with Swift -----------------------------------------------------------------

/// Keeps the Swift sheet in step with the app's overlay state, once per frame.
#[derive(Default)]
pub struct NativeSheets {
    open: bool,
    last_json: String,
    last_style: Option<apprewrite_platform::NativeSettingsStyle>,
}

impl NativeSheets {
    pub fn sync(&mut self, state: &mut AppState, ctx: &egui::Context) {
        if !apprewrite_platform::HAS_NATIVE_NAV {
            return;
        }
        // The add form starts on Monday, as the egui sheet did.
        if state.add_open() && state.add_form().weekday.is_none() {
            state.add_form_mut().weekday = Some(0);
        }
        match snapshot(state) {
            Some(json) => {
                // The sheet takes the app's colours and light or dark, including a theme that
                // follows the system: without this it used the defaults until Settings had been
                // opened once (a light sheet over a dark app).
                let style = crate::native_settings::style_now();
                if self.last_style != Some(style) {
                    apprewrite_platform::set_native_settings_style(style);
                    self.last_style = Some(style);
                }
                if !self.open {
                    apprewrite_platform::open_native_sheet(&json);
                    self.open = true;
                    self.last_json = json;
                } else if json != self.last_json {
                    apprewrite_platform::update_native_sheet(&json);
                    self.last_json = json;
                }
                if copied_now() {
                    // Come back when "Copied" should turn back into "Copy".
                    ctx.request_repaint_after(Duration::from_millis(2600));
                }
            }
            None => {
                if self.open {
                    apprewrite_platform::close_native_sheet();
                    self.open = false;
                    self.last_json.clear();
                }
            }
        }
    }

    /// Whether a native sheet is up (the page under it should not take touches meant for it).
    pub fn is_open(&self) -> bool {
        self.open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        AppState::new(Some(std::env::temp_dir().join("npgo-native-sheets-test")))
    }

    #[test]
    fn nothing_is_showing_until_an_overlay_opens() {
        let mut state = state();
        assert!(snapshot(&mut state).is_none());
    }

    #[test]
    fn the_add_sheet_carries_the_form_and_follows_its_edits() {
        let mut state = state();
        state.open_add_modal();
        assert_eq!(active(&state), Some(Kind::Add));
        assert!(apply_event(&mut state, "sheet_field", "subject:Maths"));
        assert!(apply_event(&mut state, "sheet_field", "start:09:00:99"));
        assert!(apply_event(&mut state, "sheet_pick", "weekday:2"));
        assert_eq!(state.add_form().subject, "Maths");
        assert_eq!(state.add_form().start, "09:00", "the field keeps its five characters");
        assert_eq!(state.add_form().weekday, Some(2));
        let json: Value = serde_json::from_str(&snapshot(&mut state).unwrap()).unwrap();
        assert_eq!(json["kind"], "Add");
        assert_eq!(json["pages"][0]["title"], "Add class");
        assert_eq!(json["pages"][0]["right"], "Add");
    }

    #[test]
    fn a_bad_add_shows_its_error_inside_the_sheet_and_stays_open() {
        let mut state = state();
        state.open_add_modal();
        apply_event(&mut state, "sheet_right", "");
        assert!(state.add_open(), "an invalid class does not close the sheet");
        let json: Value = serde_json::from_str(&snapshot(&mut state).unwrap()).unwrap();
        assert!(json.to_string().contains("\"error\""));
    }

    #[test]
    fn swiping_the_sheet_away_closes_the_overlay() {
        let mut state = state();
        state.open_import_modal();
        assert_eq!(active(&state), Some(Kind::Import));
        apply_event(&mut state, "sheet_closed", "");
        assert_eq!(active(&state), None);
    }

    #[test]
    fn the_import_text_is_what_the_sheet_typed() {
        let mut state = state();
        state.open_import_modal();
        apply_event(&mut state, "sheet_field", "import:{\"a\":1}");
        assert_eq!(state.import_text_mut().as_str(), "{\"a\":1}");
    }

    #[test]
    fn events_after_the_sheet_is_gone_are_ignored() {
        let mut state = state();
        assert!(apply_event(&mut state, "sheet_right", ""));
        assert!(!apply_event(&mut state, "screen", "settings"), "other keys are not ours");
    }
}
