//! The content of the native Notifications sheet.
//!
//! On iPhone Notifications is a real UIKit sheet (`UISheetPresentationController`), so the
//! slide, the spring, the rounded top, the dimmed page behind and the swipe down to close are
//! the system's own. This module turns the app's notifications into a JSON description that
//! Swift draws, and applies the few things the sheet can do (open one, go back, load more,
//! acknowledge, pick and send a poll answer). Rust stays the owner of all state.
//!
//! Off iOS the egui pages in `screens::notifications` are used and none of this is active.

use apprewrite_api::Screen;
use apprewrite_api::model::NotifKind;
use apprewrite_service::state::AppState;
use serde_json::{Value, json};

/// The screens the sheet covers.
pub fn is_sheet_screen(screen: &Screen) -> bool {
    matches!(screen, Screen::Notifications | Screen::NotificationDetail(_))
}

fn first_line(body: &str) -> String {
    let line = body.lines().next().unwrap_or("");
    if line.chars().count() > 96 {
        format!("{}…", line.chars().take(96).collect::<String>())
    } else {
        line.to_owned()
    }
}

/// What the sheet shows now, plus which page of it is open.
pub fn snapshot(state: &AppState) -> String {
    let (screen, detail_id) = match state.screen() {
        Screen::NotificationDetail(id) => ("notification_detail", *id),
        _ => ("notifications", 0),
    };
    json!({
        "screen": screen,
        "detail_id": detail_id,
        "notifications": page(state),
    })
    .to_string()
}

fn page(state: &AppState) -> Value {
    let view = state.view();
    let total = view.notifications.len();
    let shown = state.notification_page_size().min(total);
    let items: Vec<Value> = view
        .notifications
        .iter()
        .take(shown)
        .map(|notification| {
            let acknowledged =
                notification.acknowledged || state.is_notification_acknowledged(notification.id);
            let questions: Vec<Value> = notification
                .poll
                .as_ref()
                .map(|poll| {
                    poll.questions
                        .iter()
                        .map(|question| {
                            json!({
                                "id": question.question_id,
                                "question": question.question,
                                "options": question
                                    .options
                                    .iter()
                                    .map(|option| option.value.clone())
                                    .collect::<Vec<_>>(),
                                "choice": state.poll_choice(notification.id, question.question_id),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "id": notification.id,
                "kind": notification.kind.label(),
                "is_poll": notification.kind == NotifKind::QuickPoll,
                "title": notification.title,
                "date": notification.date,
                "body": notification.body,
                "preview": first_line(&notification.body),
                "unread": !notification.opened,
                "opened": notification.opened,
                "mandatory": notification.mandatory,
                "acknowledged": acknowledged,
                "questions": questions,
            })
        })
        .collect();
    json!({
        "blocked": view.notifications_blocked,
        "error": state.last_error().map(|error| error.message.clone()).unwrap_or_default(),
        "empty_hint": crate::screens::empty_hint(&view.source, "notifications"),
        "total": total,
        "shown": shown,
        "items": items,
        "poll_status": if state.show_diagnostics() { state.poll_status().to_owned() } else { String::new() },
        "status": crate::screens::visible_status(state).unwrap_or_default(),
    })
}

/// The loads the egui pages started while they were drawn.
pub fn load(state: &mut AppState) {
    match state.screen().clone() {
        Screen::Notifications => {
            state.auto_load_notifications();
        }
        Screen::NotificationDetail(id) => {
            // The list response carries the full title and body; a quick poll still needs its
            // questions from the dedicated data action.
            let is_poll = state
                .view()
                .notifications
                .iter()
                .any(|notification| notification.id == id && notification.kind == NotifKind::QuickPoll);
            if state.is_live() && is_poll {
                state.ensure_notification_detail(id);
            }
        }
        _ => {}
    }
}

/// Apply one thing done on the sheet. False for a key that is not the sheet's.
pub fn apply_event(state: &mut AppState, key: &str, value: &str) -> bool {
    match key {
        // A row was tapped: the sheet already pushed its page, the app follows.
        "notif_open" => {
            if let Ok(id) = value.parse::<i64>() {
                state.navigate(Screen::NotificationDetail(id));
            }
        }
        // Back out of a notification (the button or the swipe), to the list.
        "notif_back" => {
            if matches!(state.screen(), Screen::NotificationDetail(_)) {
                state.back();
            }
        }
        "notif_more" => {
            let total = state.view().notifications.len();
            state.load_more_notifications(total);
        }
        "notif_ack" => {
            if let Ok(id) = value.parse::<i64>() {
                state.acknowledge_notification(id);
            }
        }
        // "notification:question:option"
        "notif_poll" => {
            let mut parts = value.split(':').map(|part| part.parse::<i64>());
            if let (Some(Ok(id)), Some(Ok(question)), Some(Ok(option))) =
                (parts.next(), parts.next(), parts.next())
                && option >= 0
            {
                state.set_poll_choice(id, question, option as usize);
            }
        }
        "notif_submit" => {
            if let Ok(id) = value.parse::<i64>() {
                state.submit_live_poll(id);
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use apprewrite_api::model::UiNotification;

    fn state() -> AppState {
        AppState::new(None)
    }

    fn notification(id: i64, body: &str) -> UiNotification {
        UiNotification {
            id,
            title: format!("Title {id}"),
            body: body.to_owned(),
            kind: NotifKind::Notification,
            date: "1 Jan".into(),
            mandatory: false,
            opened: false,
            acknowledged: false,
            poll: None,
        }
    }

    #[test]
    fn the_sheet_covers_the_list_and_a_notification_only() {
        assert!(is_sheet_screen(&Screen::Notifications));
        assert!(is_sheet_screen(&Screen::NotificationDetail(3)));
        assert!(!is_sheet_screen(&Screen::Home));
    }

    #[test]
    fn an_empty_list_says_so_and_names_the_open_page() {
        let state = state();
        let snapshot: Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(snapshot["screen"], "notifications");
        assert_eq!(snapshot["notifications"]["total"], 0);
        assert!(snapshot["notifications"]["empty_hint"].as_str().unwrap().contains("notifications"));
    }

    #[test]
    fn a_tap_opens_the_notification_and_back_returns_to_the_list() {
        let mut state = state();
        state.navigate(Screen::Notifications);
        assert!(apply_event(&mut state, "notif_open", "42"));
        assert_eq!(state.screen(), &Screen::NotificationDetail(42));
        let snapshot: Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(snapshot["screen"], "notification_detail");
        assert_eq!(snapshot["detail_id"], 42);
        assert!(apply_event(&mut state, "notif_back", ""));
        assert_eq!(state.screen(), &Screen::Notifications);
        // Back on the list does nothing more.
        assert!(apply_event(&mut state, "notif_back", ""));
        assert_eq!(state.screen(), &Screen::Notifications);
    }

    #[test]
    fn a_poll_answer_is_remembered_for_that_question() {
        let mut state = state();
        assert!(apply_event(&mut state, "notif_poll", "7:11:2"));
        assert_eq!(state.poll_choice(7, 11), 2);
        assert_eq!(state.poll_choice(7, 12), 0);
        assert!(apply_event(&mut state, "notif_poll", "7:11:-1"));
        assert_eq!(state.poll_choice(7, 11), 2, "a negative option is ignored");
        assert!(apply_event(&mut state, "notif_poll", "garbage"));
    }

    #[test]
    fn other_keys_are_not_the_sheets() {
        let mut state = state();
        assert!(!apply_event(&mut state, "haptics", "1"));
    }

    #[test]
    fn a_long_first_line_is_cut() {
        let long = "x".repeat(200);
        let cut = first_line(&long);
        assert!(cut.ends_with('…'));
        assert_eq!(cut.chars().count(), 97);
        assert_eq!(first_line("one\ntwo"), "one");
    }

    #[test]
    fn the_list_carries_everything_the_detail_page_needs() {
        let mut state = state();
        let mut first = notification(1, "First line\nSecond line");
        first.mandatory = true;
        state.seed_notifications(vec![first, notification(2, "Other")]);
        let snapshot: Value = serde_json::from_str(&snapshot(&state)).unwrap();
        let items = snapshot["notifications"]["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["preview"], "First line");
        assert_eq!(items[0]["body"], "First line\nSecond line");
        assert_eq!(items[0]["mandatory"], true);
        assert_eq!(items[0]["unread"], true);
        assert_eq!(items[0]["kind"], "Notice");
        assert_eq!(items[0]["is_poll"], false);
    }
}
