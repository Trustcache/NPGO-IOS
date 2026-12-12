//! Outstanding balance summary and the server-provided payment reference.

use egui::{Color32, Ui};

use crate::kit::{self, Glyph, Row, Trailing};
use crate::widgets::{self, HeaderAction, Icon};
use apprewrite_api::Screen;
use apprewrite_service::state::AppState;

pub fn ui(ui: &mut Ui, state: &mut AppState) -> Option<Screen> {
    if widgets::header(ui, "Balance", "Fees and payment", true, false) == HeaderAction::Back {
        state.back();
        return None;
    }
    state.auto_load_balance();
    super::banner(ui, state);
    widgets::error_banner(ui, state.last_error());

    if state.view().balance_total.is_empty() {
        widgets::empty(ui, &super::empty_hint(&state.view().source, "balance data"));
        ui.add_space(6.0);
    }
    let (total, note, url) = (
        state.view().balance_total.clone(),
        state.view().balance_note.clone(),
        state.view().payment_url.clone(),
    );
    let green = Color32::from_rgb(48, 209, 88);
    kit::hero_card(
        ui,
        Glyph {
            symbol: "creditcard.fill",
            fallback: Icon::Wallet,
            tint: green,
        },
        "Outstanding balance",
        "",
        if note.trim().is_empty() {
            "Fees and payment details from the school."
        } else {
            note.trim()
        },
    );

    kit::section_title(ui, "Balance");
    kit::group(ui, |ui| {
        kit::row(
            ui,
            &Row {
                glyph: Some(Glyph {
                    symbol: "dollarsign.circle.fill",
                    fallback: Icon::Wallet,
                    tint: green,
                }),
                title: "Total outstanding",
                subtitle: "",
                trailing: Trailing::Value(if total.trim().is_empty() {
                    "—"
                } else {
                    total.trim()
                }),
            },
        );
    });

    kit::section_title(ui, "Payment");
    kit::group(ui, |ui| {
        kit::row(
            ui,
            &Row {
                glyph: Some(Glyph {
                    symbol: "link",
                    fallback: Icon::Info,
                    tint: Color32::from_rgb(10, 132, 255),
                }),
                title: "Payment link",
                subtitle: if url.is_empty() {
                    "No payment link received."
                } else {
                    url.as_str()
                },
                trailing: Trailing::None,
            },
        );
        kit::separator(ui, kit::GLYPH_INSET);
        kit::row(
            ui,
            &Row {
                glyph: Some(Glyph {
                    symbol: "info.circle.fill",
                    fallback: Icon::Info,
                    tint: Color32::from_rgb(142, 142, 147),
                }),
                title: "About payments",
                subtitle: "This app does not open or process payments. Use the reference \
                           above with the school's official payment channel.",
                trailing: Trailing::None,
            },
        );
    });
    super::status(ui, state);
    None
}
