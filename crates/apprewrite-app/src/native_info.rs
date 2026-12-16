//! The content of the native Exam results and Balance pages.
//!
//! These two pages are real UIKit screens pushed through the same navigation stack as Settings
//! (see `native_settings`), because that is the path that is smooth on a phone: UIKit does the
//! slide itself and no egui frame has to be built while the page comes in. This module only
//! turns the app's data into a small JSON description of a page (a title, an optional header
//! card and lists of rows); Swift draws it. Rust stays the owner of all data.

use apprewrite_api::Screen;
use apprewrite_service::state::AppState;
use serde_json::{Value, json};

const BLUE: u32 = 0x0A84FF;
const INDIGO: u32 = 0x5E5CE6;
const GREEN: u32 = 0x30D158;
const ORANGE: u32 = 0xFF9F0A;
const GRAY: u32 = 0x8E8E93;

/// True for the pages described here.
pub fn is_info_screen(screen: &Screen) -> bool {
    matches!(screen, Screen::Exams | Screen::Balance)
}

/// The name Swift knows the page by.
pub fn screen_name(screen: &Screen) -> Option<&'static str> {
    match screen {
        Screen::Exams => Some("exams"),
        Screen::Balance => Some("balance"),
        _ => None,
    }
}

/// The page for `screen`, or `Null` for any other screen.
pub fn page(state: &AppState, screen: &Screen) -> Value {
    match screen {
        Screen::Exams => exams(state),
        Screen::Balance => balance(state),
        _ => Value::Null,
    }
}

struct Row<'a> {
    symbol: &'a str,
    tint: u32,
    title: &'a str,
    subtitle: &'a str,
    value: &'a str,
    pill: &'a str,
}

impl Default for Row<'_> {
    fn default() -> Self {
        Row { symbol: "", tint: GRAY, title: "", subtitle: "", value: "", pill: "" }
    }
}

fn row(row: Row<'_>) -> Value {
    json!({
        "symbol": row.symbol,
        "tint": row.tint,
        "title": row.title,
        "subtitle": row.subtitle,
        "value": row.value,
        "pill": row.pill,
    })
}

fn section(title: &str, rows: Vec<Value>) -> Value {
    json!({ "title": title, "rows": rows })
}

/// A row with a spinner, shown while the first load is on its way.
fn spinner(title: &str) -> Value {
    json!({ "spinner": true, "title": title })
}

/// A line of text in a list of its own (an error, or an honest "nothing here").
fn notice(symbol: &str, tint: u32, text: &str) -> Value {
    section("", vec![row(Row { symbol, tint, title: text, ..Row::default() })])
}

fn error_notice(state: &AppState) -> Option<Value> {
    state
        .last_error()
        .map(|error| notice("exclamationmark.triangle.fill", ORANGE, &error.message))
}

fn value_or_dash(value: &str) -> &str {
    if value.trim().is_empty() { "—" } else { value.trim() }
}

fn exams(state: &AppState) -> Value {
    let loading = state.exams_loading();
    let mut sections = Vec::new();
    if loading {
        sections.push(section("", vec![spinner("Loading results")]));
        return json!({
            "title": "Exam Results",
            "hero": Value::Null,
            "loading": true,
            "sections": sections,
        });
    }
    if let Some(error) = error_notice(state) {
        sections.push(error);
    }
    let result = &state.view().exam;
    let details = [result.program.trim(), result.exam_date.trim()]
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let hero = json!({
        "symbol": "graduationcap.fill",
        "tint": BLUE,
        "title": if result.career.trim().is_empty() { "Exam Results" } else { result.career.trim() },
        "subtitle": result.semester.trim(),
        "detail": details,
    });
    let mut gpa = vec![
        row(Row {
            symbol: "chart.line.uptrend.xyaxis",
            tint: BLUE,
            title: "Current GPA",
            value: value_or_dash(&result.curr_gpa),
            ..Row::default()
        }),
        row(Row {
            symbol: "chart.bar.fill",
            tint: INDIGO,
            title: "Cumulative GPA",
            value: value_or_dash(&result.cum_gpa),
            ..Row::default()
        }),
        row(Row {
            symbol: "checkmark.seal.fill",
            tint: GREEN,
            title: "Graduating GPA",
            value: value_or_dash(&result.grad_gpa),
            ..Row::default()
        }),
    ];
    if !result.credits.trim().is_empty() {
        gpa.push(row(Row {
            symbol: "text.book.closed.fill",
            tint: ORANGE,
            title: "Credits",
            value: result.credits.trim(),
            ..Row::default()
        }));
    }
    sections.push(section("GPA", gpa));
    if result.modules.is_empty() {
        sections.push(section(
            "Module results",
            vec![row(Row {
                symbol: "info.circle.fill",
                title: &crate::screens::empty_hint(&state.view().source, "exam results"),
                ..Row::default()
            })],
        ));
    } else {
        let modules = result
            .modules
            .iter()
            .map(|module| {
                let mut detail = Vec::new();
                if !module.code.trim().is_empty() {
                    detail.push(module.code.trim().to_owned());
                }
                if !module.credits.trim().is_empty() {
                    detail.push(format!("{} credits", module.credits.trim()));
                }
                row(Row {
                    title: module.name.trim(),
                    subtitle: &detail.join(" · "),
                    pill: value_or_dash(&module.grade),
                    ..Row::default()
                })
            })
            .collect();
        sections.push(section("Module results", modules));
    }
    json!({ "title": "Exam Results", "hero": hero, "loading": false, "sections": sections })
}

fn balance(state: &AppState) -> Value {
    let loading = state.balance_loading();
    let mut sections = Vec::new();
    if loading {
        sections.push(section("", vec![spinner("Loading balance")]));
        return json!({
            "title": "Balance",
            "hero": Value::Null,
            "loading": true,
            "sections": sections,
        });
    }
    if let Some(error) = error_notice(state) {
        sections.push(error);
    }
    let view = state.view();
    if view.balance_total.is_empty() {
        sections.push(notice(
            "info.circle.fill",
            GRAY,
            &crate::screens::empty_hint(&view.source, "balance data"),
        ));
    }
    let note = view.balance_note.trim();
    let hero = json!({
        "symbol": "creditcard.fill",
        "tint": GREEN,
        "title": "Outstanding Balance",
        "subtitle": "",
        "detail": if note.is_empty() { "Fees and payment details from the school." } else { note },
    });
    sections.push(section(
        "Balance",
        vec![row(Row {
            symbol: "dollarsign.circle.fill",
            tint: GREEN,
            title: "Total outstanding",
            value: &crate::screens::balance::money(&view.balance_total),
            ..Row::default()
        })],
    ));
    let url = view.payment_url.as_str();
    sections.push(section(
        "Payment",
        vec![
            row(Row {
                symbol: "link",
                tint: BLUE,
                title: "Payment link",
                subtitle: if url.is_empty() { "No payment link received." } else { url },
                ..Row::default()
            }),
            row(Row {
                symbol: "info.circle.fill",
                tint: GRAY,
                title: "About payments",
                subtitle: "This app does not open or process payments. Use the reference \
                           above with the school's official payment channel.",
                ..Row::default()
            }),
        ],
    ));
    json!({ "title": "Balance", "hero": hero, "loading": false, "sections": sections })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        AppState::new(None)
    }

    fn rows(page: &Value) -> Vec<&Value> {
        page["sections"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|section| section["rows"].as_array().unwrap().iter())
            .collect()
    }

    #[test]
    fn only_exams_and_balance_have_a_page() {
        let state = state();
        assert!(page(&state, &Screen::More).is_null());
        assert!(page(&state, &Screen::Exams).is_object());
        assert!(page(&state, &Screen::Balance).is_object());
        assert!(is_info_screen(&Screen::Exams) && is_info_screen(&Screen::Balance));
        assert!(!is_info_screen(&Screen::Settings));
        assert_eq!(screen_name(&Screen::Exams), Some("exams"));
        assert_eq!(screen_name(&Screen::Balance), Some("balance"));
        assert_eq!(screen_name(&Screen::More), None);
    }

    #[test]
    fn the_exam_page_lists_the_gpa_and_every_module_grade() {
        let mut state = state();
        state.seed_exam_result(apprewrite_api::model::UiExamResult {
            career: "Diploma".into(),
            semester: "AY2026 Sem 1".into(),
            curr_gpa: "3.50".into(),
            credits: "20".into(),
            modules: vec![
                apprewrite_api::model::UiModuleResult {
                    name: "Analogue Electronics ".into(),
                    code: "28ANAE".into(),
                    credits: "4".into(),
                    grade: "A".into(),
                },
                apprewrite_api::model::UiModuleResult {
                    name: "Maths".into(),
                    code: String::new(),
                    credits: String::new(),
                    grade: String::new(),
                },
            ],
            ..Default::default()
        });
        let page = page(&state, &Screen::Exams);
        assert_eq!(page["title"], "Exam Results");
        assert_eq!(page["hero"]["title"], "Diploma");
        assert_eq!(page["hero"]["subtitle"], "AY2026 Sem 1");
        let rows = rows(&page);
        let titles: Vec<_> = rows.iter().map(|row| row["title"].as_str().unwrap()).collect();
        assert!(titles.contains(&"Current GPA") && titles.contains(&"Credits"));
        let analogue = rows.iter().find(|row| row["title"] == "Analogue Electronics").unwrap();
        assert_eq!(analogue["pill"], "A");
        assert_eq!(analogue["subtitle"], "28ANAE · 4 credits");
        let maths = rows.iter().find(|row| row["title"] == "Maths").unwrap();
        assert_eq!(maths["pill"], "—", "a missing grade shows a dash");
        let current = rows.iter().find(|row| row["title"] == "Current GPA").unwrap();
        assert_eq!(current["value"], "3.50");
        let cumulative = rows.iter().find(|row| row["title"] == "Cumulative GPA").unwrap();
        assert_eq!(cumulative["value"], "—");
    }

    #[test]
    fn the_balance_page_shows_the_amount_with_a_dollar_sign_and_the_payment_link() {
        let mut state = state();
        state.seed_balance("1550.00", "Due 1 Jan", "https://pay.example/ref");
        let page = page(&state, &Screen::Balance);
        assert_eq!(page["hero"]["detail"], "Due 1 Jan");
        let rows = rows(&page);
        let total = rows.iter().find(|row| row["title"] == "Total outstanding").unwrap();
        assert_eq!(total["value"], "$1550.00");
        let link = rows.iter().find(|row| row["title"] == "Payment link").unwrap();
        assert_eq!(link["subtitle"], "https://pay.example/ref");
    }

    #[test]
    fn an_empty_balance_says_so_instead_of_showing_a_blank_page() {
        let state = state();
        let page = page(&state, &Screen::Balance);
        let rows = rows(&page);
        assert!(rows.iter().any(|row| row["title"].as_str().is_some_and(|t| t.contains("balance data"))));
        let total = rows.iter().find(|row| row["title"] == "Total outstanding").unwrap();
        assert_eq!(total["value"], "—");
    }
}
