//! Library space booking.
//!
//! On iPhone the page is a web view drawn by UIKit above the app (see `native_library`): the
//! library's own booking site (LibCal) with the student's Microsoft sign-in, kept between
//! launches. Everywhere else this page offers the same site in the browser.

use crate::widgets::{self, HeaderAction};
use apprewrite_api::Screen;
use apprewrite_service::state::AppState;

/// The library's room and seat booking site.
pub const BOOKING_URL: &str = "https://np-sg.libcal.com/reserve/discussion";

pub fn ui(ui: &mut egui::Ui, state: &mut AppState) -> Option<Screen> {
    if widgets::header(ui, "Library", "Book a space", false, false) == HeaderAction::Back {
        state.back();
        return None;
    }
    ui.add_space(12.0);
    widgets::body(
        ui,
        "Book discussion rooms, study spaces and recording pods at the Lien Ying Chow Library.",
    );
    ui.add_space(12.0);
    if widgets::glass_button_labelled(ui, "Open booking", "", "Open booking") {
        if let Err(err) = apprewrite_platform::open_url(BOOKING_URL) {
            state.note_settings_action(format!("Cannot open the browser: {err}"));
        }
    }
    None
}
