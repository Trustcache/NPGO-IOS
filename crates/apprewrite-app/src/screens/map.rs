//! Campus map.
//!
//! On iPhone the page is a UIKit screen (see `native_settings`): OneMap's map of Singapore,
//! kept inside the Ngee Ann campus, with a search over the places on the campus and the
//! student's own position. Everywhere else this page offers the same map in the browser.

use crate::widgets::{self, HeaderAction};
use apprewrite_api::Screen;
use apprewrite_service::state::AppState;

/// OneMap, opened on the Ngee Ann campus.
pub const ONEMAP_URL: &str = "https://www.onemap.gov.sg/?lat=1.33312541737433&lng=103.772690459158";

pub fn ui(ui: &mut egui::Ui, state: &mut AppState) -> Option<Screen> {
    if widgets::header(ui, "Campus Map", "Ngee Ann Polytechnic", false, false) == HeaderAction::Back {
        state.back();
        return None;
    }
    ui.add_space(12.0);
    widgets::body(
        ui,
        "The Campus Map with search and your location is part of the iPhone app. Here it opens OneMap in the browser.",
    );
    ui.add_space(12.0);
    if widgets::glass_button_labelled(ui, "Open OneMap", "", "Open OneMap") {
        if let Err(err) = apprewrite_platform::open_url(ONEMAP_URL) {
            state.note_settings_action(format!("Cannot open the browser: {err}"));
        }
    }
    None
}
