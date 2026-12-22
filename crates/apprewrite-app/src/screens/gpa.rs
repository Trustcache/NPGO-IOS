//! The GPA calculator: try a grade for each module of the latest results to see the semester GPA,
//! and work out what the next semester has to average to reach a cumulative GPA.

use egui::{Align, Layout, RichText, Ui};

use crate::gpa::{self, Entry, Need};
use crate::kit::{self, Row, Trailing};
use crate::loaders;
use crate::widgets::{self, HeaderAction};
use apprewrite_api::model::UiModuleResult;
use apprewrite_api::Screen;
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

/// What the student has tried this visit (kept while the app is open).
#[derive(Clone, Default)]
struct Tried {
    /// The grade tried for a module, by its key (see `module_key`).
    grades: Vec<(String, String)>,
    plan: Option<Plan>,
}

/// The numbers of the plan-ahead part.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Plan {
    credits_so_far: f32,
    gpa_so_far: f32,
    next_credits: f32,
    target: f32,
}

fn module_key(index: usize, module: &UiModuleResult) -> String {
    format!("{index}:{}", module.code.trim())
}

impl Tried {
    fn grade_for(&self, key: &str) -> Option<&str> {
        self.grades.iter().find(|(k, _)| k == key).map(|(_, grade)| grade.as_str())
    }

    fn set(&mut self, key: String, grade: String) {
        match self.grades.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = grade,
            None => self.grades.push((key, grade)),
        }
    }
}

/// The grade shown for a module: the one tried, else the real one.
fn shown_grade<'a>(tried: &'a Tried, key: &str, module: &'a UiModuleResult) -> &'a str {
    tried.grade_for(key).unwrap_or(module.grade.trim())
}

/// The modules as the calculator counts them, with the tried grades applied.
fn entries(modules: &[UiModuleResult], tried: &Tried) -> Vec<Entry> {
    modules
        .iter()
        .enumerate()
        .map(|(index, module)| Entry {
            credits: gpa::number(&module.credits).unwrap_or(0.0),
            points: gpa::grade_point(shown_grade(tried, &module_key(index, module), module)),
        })
        .collect()
}

/// Where the plan starts: the results' credits and cumulative GPA, a semester of the same size as
/// this one, and the next tenth above where the GPA stands.
fn default_plan(cum_gpa: &str, credits: &str, semester_credits: f32) -> Plan {
    let gpa_so_far = gpa::number(cum_gpa).unwrap_or(0.0).min(gpa::MAX_GPA);
    let target = (((gpa_so_far + 0.05) * 10.0).ceil() / 10.0).clamp(0.1, gpa::MAX_GPA);
    Plan {
        credits_so_far: gpa::number(credits).unwrap_or(0.0),
        gpa_so_far,
        next_credits: if semester_credits > 0.0 { semester_credits } else { 20.0 },
        target,
    }
}

pub fn ui(ui: &mut Ui, state: &mut AppState) -> Option<Screen> {
    if widgets::header(ui, "GPA Calculator", "Try grades, plan ahead", true, false) == HeaderAction::Back {
        state.back();
        return None;
    }
    state.auto_load_exams();
    super::banner(ui, state);
    widgets::error_banner(ui, state.last_error());
    if state.exams_loading() {
        loaders::loading(ui, "Loading results");
        super::status(ui, state);
        return None;
    }

    let result = state.view().exam.clone();
    let id = egui::Id::NULL.with("gpa_calculator_state");
    let mut tried: Tried = ui.ctx().data(|data| data.get_temp(id)).unwrap_or_default();
    if tried.plan.is_none() {
        let semester_credits = entries(&result.modules, &Tried::default()).iter().map(|entry| entry.credits).sum();
        tried.plan = Some(default_plan(&result.cum_gpa, &result.credits, semester_credits));
    }

    semester_part(ui, &result.modules, &result.curr_gpa, &mut tried);
    plan_part(ui, &mut tried);

    ui.add_space(14.0);
    ui.label(
        RichText::new("Grade points: A 4.0, B+ 3.5, B 3.0, C+ 2.5, C 2.0, D+ 1.5, D 1.0, F 0. Modules without a grade point (PM, PX) are not counted. This is a planning tool; your official GPA is the one on Exam Results.")
            .font(theme::font_body(12.5))
            .color(theme::muted()),
    );
    // Room for the floating tab bar, so the last line is never under it.
    ui.add_space(110.0);
    ui.ctx().data_mut(|data| data.insert_temp(id, tried));
    None
}

fn semester_part(ui: &mut Ui, modules: &[UiModuleResult], official: &str, tried: &mut Tried) {
    kit::section_title(ui, "This semester");
    if modules.is_empty() {
        widgets::empty(ui, "No module results yet. Pull down on Exam Results to load them.");
        return;
    }
    let now = gpa::semester_gpa(&entries(modules, tried));
    let before = gpa::semester_gpa(&entries(modules, &Tried::default()));
    result_card(ui, "Semester GPA", &now.map_or_else(|| "–".to_owned(), gpa::text), &{
        let mut line = Vec::new();
        if let Some(before) = before {
            if now.is_some_and(|now| (now - before).abs() > 0.004) {
                line.push(format!("Results say {}", gpa::text(before)));
            }
        }
        if line.is_empty() && !official.trim().is_empty() {
            line.push(format!("Official {}", official.trim()));
        }
        line.push("Tap a module to try a grade".to_owned());
        line.join(" · ")
    });
    ui.add_space(10.0);
    kit::group(ui, |ui| {
        for (index, module) in modules.iter().enumerate() {
            if index > 0 {
                kit::separator(ui, 0.0);
            }
            let key = module_key(index, module);
            let grade = shown_grade(tried, &key, module).to_owned();
            let changed = tried.grade_for(&key).is_some_and(|new| !new.eq_ignore_ascii_case(module.grade.trim()));
            let credits = module.credits.trim();
            let mut subtitle = Vec::new();
            if !module.code.trim().is_empty() {
                subtitle.push(module.code.trim().to_owned());
            }
            if !credits.is_empty() {
                subtitle.push(format!("{credits} credits"));
            }
            if changed {
                subtitle.push(if module.grade.trim().is_empty() {
                    "no grade yet".to_owned()
                } else {
                    format!("was {}", module.grade.trim())
                });
            }
            let title = if module.name.trim().is_empty() { module.code.trim() } else { module.name.trim() };
            let response = kit::row(
                ui,
                &Row {
                    glyph: None,
                    title,
                    subtitle: &subtitle.join(" · "),
                    trailing: Trailing::Pill(if grade.is_empty() { "–" } else { &grade }),
                },
            );
            if response.clicked() {
                tried.set(key, gpa::next_grade(&grade).to_owned());
            }
        }
    });
    if !tried.grades.is_empty() {
        ui.add_space(10.0);
        if theme::button(ui, "Reset to my results", false) {
            tried.grades.clear();
        }
    }
}

fn plan_part(ui: &mut Ui, tried: &mut Tried) {
    let Some(mut plan) = tried.plan else { return };
    kit::section_title(ui, "Plan ahead");
    widgets::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        value_line(ui, "Credits so far", &format!("{}", plan.credits_so_far));
        if widgets_stepper(ui, &[("−5", -5.0), ("−1", -1.0), ("+1", 1.0), ("+5", 5.0)], &mut plan.credits_so_far) {
            plan.credits_so_far = plan.credits_so_far.clamp(0.0, 300.0);
        }
        ui.add_space(12.0);
        value_line(ui, "Cumulative GPA so far", &gpa::text(plan.gpa_so_far));
        if widgets_stepper(ui, &[("−0.1", -0.1), ("−0.01", -0.01), ("+0.01", 0.01), ("+0.1", 0.1)], &mut plan.gpa_so_far) {
            plan.gpa_so_far = round2(plan.gpa_so_far.clamp(0.0, gpa::MAX_GPA));
        }
        ui.add_space(12.0);
        value_line(ui, "Credits next semester", &format!("{}", plan.next_credits));
        if widgets_stepper(ui, &[("−5", -5.0), ("−1", -1.0), ("+1", 1.0), ("+5", 5.0)], &mut plan.next_credits) {
            plan.next_credits = plan.next_credits.clamp(0.0, 60.0);
        }
        ui.add_space(12.0);
        value_line(ui, "Target cumulative GPA", &gpa::text(plan.target));
        if widgets_stepper(ui, &[("−0.1", -0.1), ("−0.01", -0.01), ("+0.01", 0.01), ("+0.1", 0.1)], &mut plan.target) {
            plan.target = round2(plan.target.clamp(0.0, gpa::MAX_GPA));
        }
    });
    ui.add_space(10.0);
    let (headline, detail) = match gpa::needed_average(plan.credits_so_far, plan.gpa_so_far, plan.next_credits, plan.target) {
        Need::NoCredits => ("–".to_owned(), "Add the credits you will take next semester.".to_owned()),
        Need::Any => (
            "Any".to_owned(),
            format!("You are already at or above {}, whatever the grades.", gpa::text(plan.target)),
        ),
        Need::Average(value) => (
            gpa::text(value),
            format!("Semester GPA needed over {} credits to reach {}.", plan.next_credits, gpa::text(plan.target)),
        ),
        Need::Impossible { best } => (
            "Not reachable".to_owned(),
            format!("Even straight A's next semester give {}.", gpa::text(best)),
        ),
    };
    result_card(ui, "You need", &headline, &detail);
    tried.plan = Some(plan);
}

fn round2(value: f32) -> f32 {
    (value * 100.0).round() / 100.0
}

/// A big number with a line under it.
fn result_card(ui: &mut Ui, title: &str, value: &str, detail: &str) {
    widgets::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(RichText::new(title).font(theme::font_semi(13.0)).color(theme::muted()));
        ui.add_space(2.0);
        ui.label(RichText::new(value).font(theme::font_bold(34.0)).color(theme::text_strong()));
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(detail).font(theme::font_body(13.5)).color(theme::muted())).wrap());
    });
}

/// "Title ........ value".
fn value_line(ui: &mut Ui, title: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(theme::font_semi(16.0)).color(theme::text_strong()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).font(theme::font_bold(18.0)).color(theme::text_strong()));
        });
    });
    ui.add_space(6.0);
}

/// A row of buttons that add the given amounts. True when one was tapped (the value is changed).
fn widgets_stepper(ui: &mut Ui, steps: &[(&str, f32)], value: &mut f32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (label, amount) in steps {
            if stepper_button(ui, label) {
                *value += amount;
                changed = true;
            }
        }
    });
    changed
}

/// One stepper button, always drawn by egui. (The native glass buttons swap with an egui stand-in
/// while a page scrolls, which showed here as the buttons changing look at every scroll.)
fn stepper_button(ui: &mut Ui, label: &str) -> bool {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        theme::font_semi(15.0),
        theme::accent(),
    );
    let size = egui::vec2((galley.size().x + 28.0).max(52.0), 44.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let corner = egui::CornerRadius::same(theme::RADIUS_PILL);
    let fill = if response.is_pointer_button_down_on() {
        theme::pressed_fill()
    } else {
        theme::glass_fill()
    };
    ui.painter().rect_filled(rect, corner, fill);
    ui.painter()
        .rect_stroke(rect, corner, egui::Stroke::new(1.0, theme::glass_rim()), egui::StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, theme::accent());
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(code: &str, credits: &str, grade: &str) -> UiModuleResult {
        UiModuleResult {
            code: code.to_owned(),
            name: format!("{code} with a rather long module name that must not push the grade off the card"),
            grade: grade.to_owned(),
            credits: credits.to_owned(),
        }
    }

    #[test]
    fn tried_grades_replace_the_real_ones_and_a_blank_grade_can_be_tried() {
        let modules = vec![module("A1", "4", "B"), module("B2", "4", ""), module("C3", "2", "PX")];
        let none = Tried::default();
        assert!((gpa::semester_gpa(&entries(&modules, &none)).unwrap() - 3.0).abs() < 1e-5);
        let mut tried = Tried::default();
        tried.set(module_key(1, &modules[1]), "A".to_owned());
        // 4 credits of B (3.0) and 4 of A (4.0): 3.5.
        assert!((gpa::semester_gpa(&entries(&modules, &tried)).unwrap() - 3.5).abs() < 1e-5);
        tried.set(module_key(1, &modules[1]), "F".to_owned());
        assert!((gpa::semester_gpa(&entries(&modules, &tried)).unwrap() - 1.5).abs() < 1e-5);
        assert_eq!(tried.grades.len(), 1, "one entry per module");
    }

    #[test]
    fn the_plan_starts_from_the_results() {
        let plan = default_plan("3.31", "62", 21.0);
        assert_eq!(plan.credits_so_far, 62.0);
        assert!((plan.gpa_so_far - 3.31).abs() < 1e-5);
        assert_eq!(plan.next_credits, 21.0);
        assert!((plan.target - 3.4).abs() < 1e-5, "{}", plan.target);
        let blank = default_plan("", "", 0.0);
        assert_eq!((blank.credits_so_far, blank.next_credits), (0.0, 20.0));
        assert!(default_plan("4.00", "10", 5.0).target <= gpa::MAX_GPA);
    }

    /// The calculator draws inside a phone's width, with results and without.
    #[test]
    fn the_calculator_fits_a_phone_width() {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("apprewrite-gpa-tests-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(430.0, 1400.0));
        let modules = vec![module("EG1001", "4", "A"), module("EG1002", "5", "B+"), module("EG1003", "2", ""), module("EG1004", "3", "PX")];
        for (with_modules, tried_grade) in [(true, None), (true, Some("F")), (false, None)] {
            let mut tried = Tried { plan: Some(default_plan("3.2", "40", 14.0)), ..Tried::default() };
            if let Some(grade) = tried_grade {
                tried.set(module_key(0, &modules[0]), grade.to_owned());
            }
            let input = egui::RawInput { screen_rect: Some(screen), time: Some(0.1), ..Default::default() };
            let mut width = 0.0;
            let mut output = ctx.run_ui(input, |root| {
                root.set_width(screen.width());
                semester_part(root, if with_modules { &modules } else { &[] }, "3.40", &mut tried);
                plan_part(root, &mut tried);
                width = root.min_rect().width();
            });
            output.textures_delta.clear();
            assert!(width <= screen.width() + 0.5, "the calculator grew to {width} on a {} wide screen", screen.width());
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
