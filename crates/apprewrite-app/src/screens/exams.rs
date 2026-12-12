//! Exam results: semester summary, GPA metrics and module grades.

use egui::{Color32, Ui};

use crate::kit::{self, Glyph, Row, Trailing};
use crate::loaders;
use crate::widgets::{self, HeaderAction, Icon};
use apprewrite_api::Screen;
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

pub fn ui(ui: &mut Ui, state: &mut AppState) -> Option<Screen> {
    if widgets::header(ui, "Exam results", "GPA and module grades", true, false)
        == HeaderAction::Back
    {
        state.back();
        return None;
    }
    state.auto_load_exams();
    super::banner(ui, state);
    widgets::error_banner(ui, state.last_error());

    let loading = state.exams_loading();
    let terminal = loaders::Terminal::track(ui, loading, || {
        let exam = &state.view().exam;
        (
            exam.modules.is_empty() && state.last_error().is_some(),
            exam.modules.len(),
            exam.curr_gpa.clone(),
        )
    });
    if let Some(terminal) = &terminal {
        terminal.show(ui);
    }
    if loading {
        exams_skeleton(ui);
        super::status(ui, state);
        return None;
    }

    let result = state.view().exam.clone();
    let blue = Color32::from_rgb(10, 132, 255);
    let details = [result.program.trim(), result.exam_date.trim()]
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    kit::hero_card(
        ui,
        Glyph {
            symbol: "graduationcap.fill",
            fallback: Icon::Document,
            tint: blue,
        },
        if result.career.trim().is_empty() {
            "Exam results"
        } else {
            result.career.trim()
        },
        result.semester.trim(),
        &details,
    );

    kit::section_title(ui, "GPA");
    let gpa = [
        (
            "Current GPA",
            "chart.line.uptrend.xyaxis",
            Icon::Info,
            blue,
            &result.curr_gpa,
        ),
        (
            "Cumulative GPA",
            "chart.bar.fill",
            Icon::Info,
            Color32::from_rgb(94, 92, 230),
            &result.cum_gpa,
        ),
        (
            "Graduating GPA",
            "checkmark.seal.fill",
            Icon::Info,
            Color32::from_rgb(48, 209, 88),
            &result.grad_gpa,
        ),
    ];
    kit::group(ui, |ui| {
        for (index, (title, symbol, fallback, tint, value)) in gpa.iter().enumerate() {
            if index > 0 {
                kit::separator(ui, kit::GLYPH_INSET);
            }
            kit::row(
                ui,
                &Row {
                    glyph: Some(Glyph {
                        symbol,
                        fallback: *fallback,
                        tint: *tint,
                    }),
                    title,
                    subtitle: "",
                    trailing: Trailing::Value(value_or_dash(value)),
                },
            );
        }
        if !result.credits.trim().is_empty() {
            kit::separator(ui, kit::GLYPH_INSET);
            kit::row(
                ui,
                &Row {
                    glyph: Some(Glyph {
                        symbol: "text.book.closed.fill",
                        fallback: Icon::Document,
                        tint: Color32::from_rgb(255, 159, 10),
                    }),
                    title: "Credits",
                    subtitle: "",
                    trailing: Trailing::Value(result.credits.trim()),
                },
            );
        }
    });

    kit::section_title(ui, "Module results");
    if result.modules.is_empty() {
        widgets::empty(ui, &super::empty_hint(&state.view().source, "exam results"));
    } else {
        kit::group(ui, |ui| {
            for (index, module) in result.modules.iter().enumerate() {
                if index > 0 {
                    kit::separator(ui, 0.0);
                }
                let mut detail = Vec::new();
                if !module.code.trim().is_empty() {
                    detail.push(module.code.trim().to_owned());
                }
                if !module.credits.trim().is_empty() {
                    detail.push(format!("{} credits", module.credits.trim()));
                }
                kit::row(
                    ui,
                    &Row {
                        glyph: None,
                        title: module.name.trim(),
                        subtitle: &detail.join(" · "),
                        trailing: Trailing::Pill(value_or_dash(&module.grade)),
                    },
                );
            }
        });
    }
    super::status(ui, state);
    None
}

fn exams_skeleton(ui: &mut Ui) {
    let sweep = loaders::BrailleSweep::track(ui, "exams");
    loaders::braille_card(ui, &[0.62, 0.38, 0.0, 0.8, 0.55], &sweep, 0);
    ui.add_space(10.0);
    ui.columns(3, |cols| {
        loaders::braille_metric(&mut cols[0], theme::primary_text(), &sweep, 1);
        loaders::braille_metric(&mut cols[1], theme::info(), &sweep, 1);
        loaders::braille_metric(&mut cols[2], theme::success(), &sweep, 1);
    });
    theme::section(ui, "Module results");
    for (index, widths) in [[0.7, 0.3], [0.55, 0.25], [0.66, 0.3], [0.5, 0.22]]
        .into_iter()
        .enumerate()
    {
        loaders::braille_card(ui, &widths, &sweep, index + 2);
        ui.add_space(8.0);
    }
}

fn value_or_dash(value: &str) -> &str {
    if value.trim().is_empty() {
        "—"
    } else {
        value
    }
}
