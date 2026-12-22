//! Deadlines from Brightspace (see `crate::deadlines`): the third tab of the Timetable page, the
//! rows the month view shows under a day, the filter in the tab's ⋯ menu and the card on Home.

use chrono::{Local, NaiveDate};
use egui::{Color32, CornerRadius, Stroke, Ui};

use crate::deadlines::{self, Deadline, Kind};
use crate::widgets::{self, MenuItem};
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;

/// How far back a deadline that has passed is still listed, so a missed one is not hidden at once.
const PAST_DAYS: i64 = 3;
/// The most rows the tab draws (a term's worth is far fewer).
const MAX_ROWS: usize = 120;
/// How many rows the Home card lists.
const HOME_ROWS: usize = 3;

/// The entries of the Deadlines tab's ⋯ menu (a pull down refreshes the list, so no entry for it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Kind(Kind),
    Opens,
    InMonth,
}

pub fn menu_entries(state: &AppState) -> Vec<(Entry, MenuItem<'static>)> {
    let hidden = state.deadlines_hidden();
    let is_hidden = |key: &str| hidden.iter().any(|entry| entry == key);
    let mut entries = Vec::new();
    for (index, kind) in Kind::ALL.into_iter().enumerate() {
        entries.push((
            Entry::Kind(kind),
            MenuItem {
                divider_before: index == 0,
                ..MenuItem::toggle(kind.label(), !is_hidden(&deadlines::kind_key(kind)))
            },
        ));
    }
    entries.push((
        Entry::Opens,
        MenuItem::toggle("Opening dates", !is_hidden(deadlines::OPENS_KEY)),
    ));
    entries.push((Entry::InMonth, MenuItem::toggle("Show in Monthly View", state.deadlines_in_month())));
    // A filter: on iPhone it stays open while kinds are ticked.
    for (_, item) in &mut entries {
        item.keeps_open = true;
    }
    entries
}

pub fn apply(state: &mut AppState, entry: Entry) {
    let hidden = |state: &AppState, key: &str| state.deadlines_hidden().iter().any(|entry| entry == key);
    match entry {
        Entry::Kind(kind) => {
            let key = deadlines::kind_key(kind);
            let now_hidden = hidden(state, &key);
            state.set_deadline_hidden(&key, !now_hidden);
        }
        Entry::Opens => {
            let now_hidden = hidden(state, deadlines::OPENS_KEY);
            state.set_deadline_hidden(deadlines::OPENS_KEY, !now_hidden);
        }
        Entry::InMonth => {
            let on = state.deadlines_in_month();
            state.set_deadlines_in_month(!on);
        }
    }
}

/// The Deadlines tab.
pub fn panel(ui: &mut Ui, state: &mut AppState) {
    deadlines::tick(ui.ctx(), state.deadlines_url());
    let snapshot = deadlines::snapshot();
    let today = Local::now().date_naive();
    if !snapshot.has_link {
        no_link(ui, state);
        return;
    }
    // The line under the tabs: how fresh the list is, or what went wrong (the last copy stays).
    if let Some(error) = &snapshot.error {
        widgets::notice(ui, error);
        ui.add_space(8.0);
    } else if snapshot.loading && snapshot.items.is_empty() {
        crate::loaders::loading(ui, "Reading your Brightspace calendar");
        return;
    }
    let hidden = state.deadlines_hidden().to_vec();
    let earliest = today - chrono::Duration::days(PAST_DAYS);
    let all: Vec<&Deadline> = snapshot.items.iter().filter(|item| item.date() >= earliest).collect();
    let shown: Vec<&Deadline> = all
        .iter()
        .copied()
        .filter(|item| deadlines::is_visible(item, &hidden))
        .take(MAX_ROWS)
        .collect();
    let filtered_out = all.len() - all.iter().filter(|item| deadlines::is_visible(item, &hidden)).count();
    if shown.is_empty() {
        let text = if snapshot.items.is_empty() {
            "Nothing on your Brightspace calendar yet."
        } else if filtered_out > 0 {
            "Everything coming up is hidden by the filter. Change it in the ⋯ menu."
        } else {
            "No deadlines coming up."
        };
        widgets::empty(ui, text);
    }
    let width = ui.available_width().max(1.0);
    let mut last_day: Option<NaiveDate> = None;
    for item in shown {
        let day = item.date();
        if last_day != Some(day) {
            if last_day.is_some() {
                ui.add_space(6.0);
            }
            let past = day < today;
            ui.label(
                egui::RichText::new(if past {
                    format!("Past due · {}", deadlines::day_heading(day, today))
                } else {
                    deadlines::day_heading(day, today)
                })
                .font(theme::font_bold(15.0))
                .color(if past { theme::danger() } else { theme::text_strong() }),
            );
            ui.add_space(4.0);
            last_day = Some(day);
        }
        row(ui, width, item, today);
        ui.add_space(6.0);
    }
    ui.add_space(6.0);
    let mut footer = String::new();
    if filtered_out > 0 {
        footer.push_str(&format!("{filtered_out} hidden by the filter (⋯ menu). "));
    }
    if snapshot.fetched_at > 0 {
        let minutes = ((chrono::Utc::now().timestamp() - snapshot.fetched_at) / 60).max(0);
        footer.push_str(&if minutes < 1 {
            "Updated just now.".to_owned()
        } else if minutes < 60 {
            format!("Updated {minutes} min ago.")
        } else {
            format!("Updated {} h ago.", minutes / 60)
        });
    }
    if !footer.is_empty() {
        ui.label(egui::RichText::new(footer).font(theme::font_body(12.5)).color(theme::muted()));
    }
}

fn no_link(ui: &mut Ui, state: &mut AppState) {
    widgets::card(ui, |ui| {
        ui.label(
            egui::RichText::new("Add your Brightspace calendar")
                .font(theme::font_bold(17.0))
                .color(theme::text_strong()),
        );
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "1. In Brightspace, open Calendar and tap Subscribe.\n2. Copy the link.\n3. Paste it in Settings, under Brightspace Deadlines.",
            )
            .font(theme::font_body(14.0))
            .color(theme::muted()),
        );
        ui.add_space(10.0);
        if theme::button(ui, "Open Settings", true) {
            state.navigate(apprewrite_api::Screen::Settings);
        }
    });
}

/// One deadline as a card.
pub fn row(ui: &mut Ui, width: f32, item: &Deadline, today: NaiveDate) {
    let past = item.date() < today;
    let tint = kind_color(item.kind);
    egui::Frame::new()
        .fill(theme::surface())
        .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
        .stroke(Stroke::new(1.0, theme::divider()))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width((width - 30.0).max(1.0));
            ui.label(
                egui::RichText::new(item.kind.short().to_uppercase())
                    .font(theme::font_semi(11.0))
                    .color(if past { theme::muted() } else { tint }),
            );
            ui.add_space(1.0);
            widgets::truncated_text(
                ui,
                &item.title,
                theme::font_bold(16.0),
                if past { theme::muted() } else { theme::text_strong() },
            );
            let mut line = Vec::new();
            if !item.phase_text().is_empty() {
                line.push(item.phase_text().to_owned());
            }
            let time = item.time_text();
            if !time.is_empty() {
                line.push(time);
            }
            line.push(deadlines::relative(item.date(), today));
            if !item.course.is_empty() {
                line.push(item.course.clone());
            }
            ui.add_space(2.0);
            widgets::truncated_text(ui, &line.join(" · "), theme::font_body(13.0), theme::muted());
        });
}

fn kind_color(kind: Kind) -> Color32 {
    match kind {
        Kind::Test => theme::danger(),
        Kind::ETest => theme::accent(),
        Kind::Quiz => theme::warning(),
        Kind::Assignment => theme::primary(),
        Kind::Discussion => theme::info(),
        Kind::Task => theme::success(),
        Kind::Other => theme::muted(),
    }
}

/// The Home card: the next few deadlines in the coming week. Returns whether it was tapped.
pub fn home_card(ui: &mut Ui, state: &mut AppState, today: NaiveDate) -> bool {
    deadlines::tick(ui.ctx(), state.deadlines_url());
    let snapshot = deadlines::snapshot();
    if !snapshot.has_link {
        return false;
    }
    let hidden = state.deadlines_hidden().to_vec();
    let until = deadlines::within_days(today, deadlines::HOME_WINDOW_DAYS);
    let list: Vec<Deadline> = deadlines::upcoming(&snapshot.items, &hidden, today, 40)
        .into_iter()
        .filter(|item| item.date() <= until)
        .take(HOME_ROWS)
        .collect();
    if list.is_empty() {
        return false;
    }
    let mut tapped = false;
    let response = theme::card()
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new("DUE SOON")
                    .font(theme::font_semi(12.5))
                    .color(theme::accent()),
            );
            ui.add_space(4.0);
            for (index, item) in list.iter().enumerate() {
                if index > 0 {
                    ui.add_space(6.0);
                }
                widgets::truncated_text(ui, &item.title, theme::font_bold(16.0), theme::text_strong());
                let mut line = vec![deadlines::day_heading(item.date(), today)];
                let time = item.time_text();
                if !time.is_empty() {
                    line.push(time);
                }
                line.push(item.kind.short().to_owned());
                widgets::truncated_text(ui, &line.join(" · "), theme::font_body(13.0), theme::muted());
            }
        })
        .response
        .interact(egui::Sense::click());
    if response.clicked() {
        tapped = true;
    }
    tapped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deadlines::Phase;

    fn item(title: &str, days: i64, kind: Kind, phase: Phase) -> Deadline {
        let day = Local::now().date_naive() + chrono::Duration::days(days);
        Deadline {
            uid: format!("{title}{days}"),
            title: title.to_owned(),
            course: "ABC1234 A very long module name that goes on and on".to_owned(),
            kind,
            phase,
            stamp: day.and_hms_opt(23, 59, 0).unwrap().and_utc().timestamp(),
            all_day: false,
        }
    }

    /// The Deadlines tab, the Home card and the day rows draw inside a phone's width, with a long
    /// title, the filter applied, and nothing at all.
    #[test]
    fn the_tab_and_the_home_card_fit_a_phone_width() {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("apprewrite-deadlines-tests-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = AppState::new(Some(dir.clone()));
        state.enter_live("Live Student");
        crate::deadlines::set_for_test(
            "https://school.brightspace.com/feed.ics?token=abc",
            vec![
                item("An overdue worksheet", -1, Kind::Assignment, Phase::Due),
                item("eTest 2 on a very long title that would run past the edge of the card for sure", 0, Kind::ETest, Phase::Closes),
                item("Week 5 discussion", 2, Kind::Discussion, Phase::Due),
                item("Quiz 3 opens", 2, Kind::Quiz, Phase::Opens),
            ],
        );
        state.set_deadlines_url("https://school.brightspace.com/feed.ics?token=abc");
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(430.0, 900.0));
        for hide_tests in [false, true] {
            state.set_deadline_hidden("kind:etest", hide_tests);
            let input = egui::RawInput { screen_rect: Some(screen), time: Some(0.1), ..Default::default() };
            let mut width = 0.0;
            let mut output = ctx.run_ui(input, |root| {
                root.set_width(screen.width());
                panel(root, &mut state);
                let today = Local::now().date_naive();
                home_card(root, &mut state, today);
                width = root.min_rect().width();
            });
            output.textures_delta.clear();
            assert!(width <= screen.width() + 0.5, "the Deadlines tab grew to {width} on a {} wide screen", screen.width());
        }
        // The menu lists every kind, the opening dates and the monthly view switch: no refresh entry
        // (pulling the page down does that).
        let titles: Vec<&str> = menu_entries(&state).iter().map(|(_, entry)| entry.title).collect();
        assert_eq!(titles.len(), Kind::ALL.len() + 2);
        assert!(titles.contains(&"Tests") && titles.contains(&"eTests") && titles.contains(&"Show in Monthly View"));
        assert!(!titles.iter().any(|title| title.contains("Refresh") || title.contains("Home")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
