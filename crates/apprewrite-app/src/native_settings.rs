//! The native iPhone Settings, Themes, Campus Map, Exam results and Balance screens.
//!
//! On iOS these pages are real UIKit screens (a navigation controller with a large title,
//! grouped table rows, system switches, segmented controls and sliders) so every control is the
//! system's own Liquid Glass, not an egui look-alike. Rust stays the owner of all state: this
//! module sends Swift a JSON snapshot whenever something changes and applies the changes Swift
//! reports back through the same setters the egui page used.
//!
//! Off iOS the egui pages in `screens::settings` are used and none of this is active.

use apprewrite_api::Screen;
use apprewrite_api::model::{ThemeChoice, WebViewRendering};
use apprewrite_platform::NativeSettingsStyle;
use apprewrite_service::state::AppState;
use apprewrite_theme as theme;
use serde_json::json;

/// NP Stop! for Android is its own app with its own version line (the manifest's versionName is
/// 2.0.0); the Cargo version belongs to the iOS app.
pub const ANDROID_DISPLAY_VERSION: &str = "2.0";

/// Where the Campus Map should take the student when it opens ("BLK 68 # 01-01", from a class's
/// Location row). The native map reads it from the snapshot, routes there from the student's own
/// position, and reports it taken (`apply_event("map_destination", "")`) so opening the map
/// later starts clean.
static MAP_DESTINATION: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn set_map_destination(location: &str) {
    if let Ok(mut slot) = MAP_DESTINATION.lock() {
        *slot = location.trim().to_owned();
    }
}

pub fn map_destination() -> String {
    MAP_DESTINATION.lock().map(|slot| slot.clone()).unwrap_or_default()
}

/// The app version as people read it: `3.9.0` is shown as `3.9` and `3.9.5` as `3.95`. A patch on
/// a `.0` minor keeps its dots (`4.0.16`), since `4.01` would read as a different release. From 4.x
/// on every patch keeps its dots (`4.2.1`, not `4.21`).
pub fn display_version() -> &'static str {
    if cfg!(target_os = "android") {
        return ANDROID_DISPLAY_VERSION;
    }
    static SHOWN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SHOWN.get_or_init(|| readable_version(env!("CARGO_PKG_VERSION")))
}

fn readable_version(version: &str) -> String {
    let mut parts = version.split('.');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(major), Some("0"), Some(patch)) if patch != "0" => format!("{major}.0.{patch}"),
        (Some(major), Some(minor), Some(patch)) if patch != "0" && major != "3" && major != "2" && major != "1" => {
            format!("{major}.{minor}.{patch}")
        }
        (Some(major), Some(minor), Some(patch)) if patch != "0" => format!("{major}.{minor}{patch}"),
        (Some(major), Some(minor), _) => format!("{major}.{minor}"),
        _ => version.to_owned(),
    }
}

/// True for the pages Swift draws.
pub fn is_native_screen(screen: &Screen) -> bool {
    apprewrite_platform::HAS_NATIVE_NAV && is_native_kind(screen)
}

/// The screens UIKit draws when the native stack is there.
fn is_native_kind(screen: &Screen) -> bool {
    matches!(screen, Screen::Settings | Screen::Colors | Screen::Map | Screen::Cca)
        || crate::native_info::is_info_screen(screen)
        || crate::native_notifications::is_sheet_screen(screen)
}

fn rgb(color: egui::Color32) -> u32 {
    (u32::from(color.r()) << 16) | (u32::from(color.g()) << 8) | u32::from(color.b())
}

/// `color` laid over `under`, as an opaque colour (the theme's divider is translucent).
fn over(color: egui::Color32, under: egui::Color32) -> egui::Color32 {
    let alpha = u16::from(color.a());
    let mix = |top: u8, below: u8| ((u16::from(top) * alpha + u16::from(below) * (255 - alpha)) / 255) as u8;
    egui::Color32::from_rgb(
        mix(color.r(), under.r()),
        mix(color.g(), under.g()),
        mix(color.b(), under.b()),
    )
}

pub(crate) fn style_now() -> NativeSettingsStyle {
    let background = theme::background();
    NativeSettingsStyle {
        dark: theme::is_dark(),
        primary: rgb(theme::primary()),
        background: rgb(background),
        surface: rgb(over(theme::surface(), background)),
        text: rgb(theme::text_strong()),
        muted: rgb(theme::muted()),
        divider: rgb(over(theme::divider(), background)),
    }
}

/// The page whose scroll position the egui page drawn now uses. While Settings or Themes are
/// open that is the page they were opened from (drawn underneath them), so swiping back out of
/// them shows that page exactly where it was left, not scrolled back to the top.
pub fn page_under(state: &AppState) -> Screen {
    let screen = state.screen().clone();
    if !is_native_screen(&screen) {
        return screen;
    }
    state
        .history()
        .iter()
        .rev()
        .find(|earlier| !is_native_kind(earlier))
        .cloned()
        .unwrap_or(Screen::More)
}

/// Everything the native screens show, as JSON. Swift never invents state: it renders this.
pub fn snapshot(state: &AppState) -> String {
    // Notifications is a system sheet, not a page of the Settings stack: it has its own content.
    if crate::native_notifications::is_sheet_screen(state.screen()) {
        return crate::native_notifications::snapshot(state);
    }
    let current = state.color_theme();
    let themes: Vec<_> = crate::color_themes::THEMES
        .iter()
        .map(|candidate| {
            let (light, dark) = match (candidate.light, candidate.dark) {
                (Some(light), Some(dark)) => (light.primary, dark.primary),
                _ => (theme::Palette::LIGHT.primary, theme::Palette::DARK.primary),
            };
            json!({
                "id": candidate.id,
                "name": candidate.name,
                "light": rgb(light),
                "dark": rgb(dark),
            })
        })
        .chain(std::iter::once({
            // The student's own theme: its tile shows the two chosen colours.
            let (main, second) = state.custom_theme();
            json!({
                "id": crate::color_themes::CUSTOM_ID,
                "name": "Custom",
                "light": main,
                "dark": second,
            })
        }))
        .collect();
    let (custom_main, custom_second) = state.custom_theme();
    let diagnostics = state.show_diagnostics();
    json!({
        "screen": match state.screen() {
            Screen::Colors => "colors",
            Screen::Map => "map",
            Screen::Cca => "cca",
            other => crate::native_info::screen_name(other).unwrap_or("settings"),
        },
        "page": crate::native_info::page(state, state.screen()),
        "version": display_version(),
        "theme_choice": state.theme_choice().index(),
        "color_theme": current,
        "color_theme_name": crate::color_themes::display_name(current),
        "themes": themes,
        "custom_theme_primary": custom_main,
        "custom_theme_secondary": custom_second,
        // The CT card colour: the student's own, or (not set) the theme's red as it is now.
        "ct_color": state.ct_color().unwrap_or_else(|| rgb(theme::danger())),
        "ct_color_custom": state.ct_color().is_some(),
        "barcode_home": state.show_barcode_home(),
        "barcode_more": state.show_barcode_more(),
        "haptics": state.haptics(),
        "haptic_strength": state.haptic_strength(),
        "nickname": state.nickname(),
        "map_destination": map_destination(),
        "has_profile_picture": state.profile_picture().is_some(),
        "nickname_max": apprewrite_service::state::NICKNAME_MAX_CHARS,
        "haptic_pair_gap": state.haptic_pair_gap_ms(),
        "haptic_pair_gap_min": apprewrite_service::state::HAPTIC_PAIR_GAP_RANGE.0,
        "haptic_pair_gap_max": apprewrite_service::state::HAPTIC_PAIR_GAP_RANGE.1,
        "ct_home_lead": state.ct_home_lead_days(),
        "ct_home_lead_min": apprewrite_service::state::CT_HOME_LEAD_RANGE.0,
        "ct_home_lead_max": apprewrite_service::state::CT_HOME_LEAD_RANGE.1,
        "map_default_mode": state.map_default_mode(),
        "map_app": state.map_app(),
        "leave_by": state.leave_by_enabled(),
        "deadlines_url": state.deadlines_url(),
        "deadlines_home": state.deadlines_on_home(),
        "notify_lessons": state.notification_prefs().lessons,
        "notify_scan": state.notification_prefs().scan_countdown,
        "notify_deadlines": state.notification_prefs().deadlines,
        "notify_dl_day": state.notification_prefs().deadline_day,
        "notify_dl_hour": state.notification_prefs().deadline_hour,
        "notify_dl_assignments": state.notification_prefs().deadline_assignments,
        "notify_dl_quizzes": state.notification_prefs().deadline_quizzes,
        "notify_dl_tests": state.notification_prefs().deadline_tests,
        "notify_dl_etests": state.notification_prefs().deadline_etests,
        "notify_dl_discussions": state.notification_prefs().deadline_discussions,
        // 0, 5 and 10 minutes are the segments 0, 1 and 2.
        "leave_by_extra": match state.leave_by_extra_min() { 0 => 0, 5 => 1, _ => 2 },
        "haptic_strength_min": apprewrite_service::state::HAPTIC_STRENGTH_RANGE.0,
        "haptic_strength_max": apprewrite_service::state::HAPTIC_STRENGTH_RANGE.1,
        "face_id": state.face_id_lock(),
        "rendering": state.webview_rendering().index(),
        "direct_saml": state.direct_saml_refresh(),
        "enhanced_qr": state.qr_enhanced_detection(),
        "speedup_cam": state.experimental_speedup_cam(),
        "scan_zoom": state.scan_zoom_level() - 2,
        "decode_speedup": state.experimental_camera_decode_speedup(),
        "diagnostics": diagnostics,
        "storage_dir": if diagnostics { state.storage_info().directory } else { String::new() },
    })
    .to_string()
}

fn flag(value: &str) -> bool {
    value == "1" || value == "true"
}

/// "RRGGBB" or "#RRGGBB" to 0xRRGGBB.
fn parse_hex_rgb(value: &str) -> Option<u32> {
    let digits = value.trim().trim_start_matches('#');
    if digits.len() != 6 {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

/// Apply one change reported by the native screens. Unknown keys and unparsable values are
/// ignored, so a newer Swift side can never wedge an older Rust side.
pub fn apply_event(state: &mut AppState, key: &str, value: &str) {
    if crate::native_sheets::apply_event(state, key, value) {
        return;
    }
    if crate::native_notifications::apply_event(state, key, value) {
        return;
    }
    match key {
        "map_destination" => {
            // Only ever a clear: the destination was handed to the map.
            if value.is_empty() {
                set_map_destination("");
            }
        }
        "theme_choice" => {
            if let Ok(index) = value.parse::<usize>() {
                state.set_theme(ThemeChoice::from_index(index));
            }
        }
        "custom_theme_primary" | "custom_theme_secondary" => {
            if let Some(rgb) = parse_hex_rgb(value) {
                if key == "custom_theme_primary" {
                    state.set_custom_theme(Some(rgb), None);
                } else {
                    state.set_custom_theme(None, Some(rgb));
                }
            }
        }
        "color_theme" if value == crate::color_themes::CUSTOM_ID => {
            let (main, second) = state.custom_theme();
            state.set_custom_theme(Some(main), Some(second));
        }
        "color_theme" => {
            if let Some(candidate) = crate::color_themes::THEMES
                .iter()
                .find(|candidate| candidate.id == value)
            {
                state.set_color_theme(candidate.id, candidate.name);
            }
        }
        "ct_color" => {
            if let Some(rgb) = parse_hex_rgb(value) {
                state.set_ct_color(Some(rgb));
            }
        }
        "ct_color_reset" => state.set_ct_color(None),
        // Settings → Developer → Diagnostics & RE facts: an app page, so the native screens
        // make way for it (and Back comes home to Settings).
        "open_diagnostics" => {
            if *state.screen() == Screen::Settings {
                state.navigate(Screen::Diagnostics);
            }
        }
        "barcode_home" => state.set_show_barcode_home(flag(value)),
        "barcode_more" => state.set_show_barcode_more(flag(value)),
        "haptics" => state.set_haptics(flag(value)),
        "nickname" => state.set_nickname(value),
        "haptic_strength" => {
            if let Ok(percent) = value.parse::<u8>() {
                state.set_haptic_strength(percent);
            }
        }
        "haptic_pair_gap" => {
            if let Ok(millis) = value.parse::<u16>() {
                state.set_haptic_pair_gap_ms(millis);
            }
        }
        "ct_home_lead" => {
            // Whole days only; a number out of range is held to the nearest end of the range.
            if let Ok(days) = value.trim().parse::<u32>() {
                state.set_ct_home_lead_days(u16::try_from(days).unwrap_or(u16::MAX));
            }
        }
        "map_app" => {
            if let Ok(app) = value.trim().parse::<u8>() {
                state.set_map_app(app);
            }
        }
        "leave_by" => state.set_leave_by_enabled(flag(value)),
        "deadlines_url" => state.set_deadlines_url(value),
        "deadlines_home" => state.set_deadlines_on_home(flag(value)),
        key if key.starts_with("notify_") => {
            state.set_notification_pref(key, flag(value));
        }
        "leave_by_extra" => {
            if let Ok(index) = value.parse::<u8>() {
                state.set_leave_by_extra_min(match index { 0 => 0, 1 => 5, _ => 10 });
            }
        }
        "map_default_mode" => {
            if let Ok(mode) = value.parse::<u8>() {
                state.set_map_default_mode(mode);
            }
        }
        "face_id" => state.set_face_id_lock(flag(value)),
        "direct_saml" => state.set_direct_saml_refresh(flag(value)),
        "enhanced_qr" => state.set_qr_enhanced_detection(flag(value)),
        "speedup_cam" => state.set_experimental_speedup_cam(flag(value)),
        "scan_zoom" => {
            if let Ok(index) = value.parse::<u8>() {
                state.set_scan_zoom_level(index.saturating_add(2));
            }
        }
        "decode_speedup" => state.set_experimental_camera_decode_speedup(flag(value)),
        "diagnostics" => state.set_show_diagnostics(flag(value)),
        "rendering" => {
            if let Ok(index) = value.parse::<usize>() {
                state.set_webview_rendering(WebViewRendering::from_index(index));
            }
        }
        // The user pushed or popped inside the native navigation stack.
        "screen" => match value {
            "colors" => state.navigate(Screen::Colors),
            "settings" => {
                if *state.screen() == Screen::Colors {
                    state.back();
                }
            }
            // Exam results and Balance are single pages: Rust opened them, nothing to follow.
            _ => {}
        },
        // Pulled down to refresh on Exam results or Balance.
        "refresh" => state.refresh_current_screen(),
        // The user swiped or tapped back out of Settings: the egui page under it shows again.
        "closed" => {
            while is_native_kind(state.screen()) {
                let depth = state.history().len();
                state.back();
                if state.history().len() == depth {
                    break;
                }
            }
        }
        _ => {}
    }
}

/// How long a native page may take to appear before it is handed to Swift again.
const REOPEN_AFTER: std::time::Duration = std::time::Duration::from_millis(900);
/// How many times in a row a missing page is handed over again.
const MAX_REOPENS: u8 = 4;

/// Whether a page that was handed to Swift `waited` ago and is still unconfirmed should be
/// handed over again.
fn needs_reopen(waited: Option<std::time::Duration>, reopens: u8) -> bool {
    reopens < MAX_REOPENS && waited.is_some_and(|waited| waited >= REOPEN_AFTER)
}

/// Keeps the native screens in step with the app's state, once per frame.
#[derive(Default)]
pub struct NativeSettings {
    open: bool,
    /// When the current native page was handed to Swift, and whether Swift has said it is on
    /// screen. A page that is not confirmed in time is handed over again.
    opened_at: Option<std::time::Instant>,
    confirmed: bool,
    reopens: u8,
    last_json: String,
    last_style: Option<NativeSettingsStyle>,
    library_shown: bool,
}

impl NativeSettings {
    /// Show the native Library page while the Library tab is selected, and hide it otherwise.
    pub fn sync_library(&mut self, state: &AppState) {
        if !apprewrite_platform::HAS_NATIVE_NAV {
            return;
        }
        let visible = *state.screen() == Screen::Library;
        if !visible && !self.library_shown {
            return;
        }
        let style = style_now();
        if visible && self.last_style != Some(style) {
            apprewrite_platform::set_native_settings_style(style);
            self.last_style = Some(style);
        }
        if visible != self.library_shown || visible {
            self.library_shown = visible;
            apprewrite_platform::show_native_library(visible, style.dark);
        }
    }

    pub fn sync(&mut self, state: &mut AppState, ctx: &egui::Context) {
        if !apprewrite_platform::HAS_NATIVE_NAV {
            return;
        }
        let events = apprewrite_platform::take_native_settings_events();
        let changed = !events.is_empty();
        for (key, value) in events {
            match key.as_str() {
                "shown" => self.confirmed = true,
                "closed" => {
                    self.confirmed = false;
                    self.opened_at = None;
                }
                _ => {}
            }
            apply_event(state, &key, &value);
        }
        if changed {
            // A new theme or a changed setting reaches the palette at the start of a frame.
            ctx.request_repaint();
        }
        if !is_native_screen(state.screen()) {
            if self.open {
                apprewrite_platform::close_native_settings();
                self.open = false;
                self.last_json.clear();
            }
            self.confirmed = false;
            self.opened_at = None;
            self.reopens = 0;
            return;
        }
        let style = style_now();
        if self.last_style != Some(style) {
            apprewrite_platform::set_native_settings_style(style);
            self.last_style = Some(style);
        }
        // These pages load their data themselves (as the egui pages did while they were drawn).
        match state.screen() {
            Screen::Exams => {
                state.auto_load_exams();
            }
            Screen::Balance => {
                state.auto_load_balance();
            }
            _ => {}
        }
        crate::native_notifications::load(state);
        let json = snapshot(state);
        if !self.open {
            apprewrite_platform::open_native_settings(&json);
            self.open = true;
            self.confirmed = false;
            self.opened_at = Some(std::time::Instant::now());
            self.reopens = 0;
            self.last_json = json;
        } else if json != self.last_json {
            apprewrite_platform::update_native_settings(&json);
            self.last_json = json;
        }
        // Watchdog: Swift confirms every page it shows. If this one was handed over and nothing
        // showed up (an open that raced a close, a push UIKit dropped), hand it over again so a
        // tap on a row never ends in a page that does not come.
        if self.open && !self.confirmed {
            let waited = self.opened_at.map(|at| at.elapsed());
            if needs_reopen(waited, self.reopens) {
                self.reopens += 1;
                self.opened_at = Some(std::time::Instant::now());
                apprewrite_platform::open_native_settings(&self.last_json);
            }
            ctx.request_repaint_after(REOPEN_AFTER);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        AppState::new(None)
    }

    #[test]
    fn the_snapshot_carries_every_value_the_native_screens_show() {
        let mut state = state();
        state.set_show_barcode_home(false);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["screen"], "settings");
        assert_eq!(value["version"], display_version());
        assert_eq!(display_version(), "4.10.1");
        assert_eq!(readable_version("4.0.0"), "4.0");
        assert_eq!(readable_version("3.9.0"), "3.9");
        assert_eq!(readable_version("3.9.5"), "3.95");
        assert_eq!(readable_version("4.12.0"), "4.12");
        assert_eq!(readable_version("4.2.1"), "4.2.1");
        assert_eq!(value["barcode_home"], false);
        assert!(value["themes"].as_array().is_some_and(|list| list.len() > 3));
        for key in [
            "theme_choice", "color_theme", "color_theme_name", "barcode_more", "haptics", "face_id",
            "rendering", "direct_saml", "enhanced_qr", "speedup_cam", "scan_zoom", "decode_speedup",
            "diagnostics",
        ] {
            assert!(value.get(key).is_some(), "missing {key}");
        }
    }

    #[test]
    fn changes_from_the_native_screens_reach_the_app_state() {
        let mut state = state();
        apply_event(&mut state, "theme_choice", "2");
        assert_eq!(state.theme_choice(), ThemeChoice::Dark);
        apply_event(&mut state, "barcode_more", "0");
        assert!(!state.show_barcode_more());
        apply_event(&mut state, "barcode_more", "1");
        assert!(state.show_barcode_more());
        apply_event(&mut state, "rendering", "2");
        assert_eq!(state.webview_rendering(), WebViewRendering::Software);
        apply_event(&mut state, "face_id", "1");
        assert!(state.face_id_lock());
        apply_event(&mut state, "diagnostics", "1");
        assert!(state.show_diagnostics());
        let theme = crate::color_themes::THEMES.last().unwrap();
        apply_event(&mut state, "color_theme", theme.id);
        assert_eq!(state.color_theme(), theme.id);
    }

    #[test]
    fn the_page_under_native_settings_keeps_its_own_scroll_position() {
        let mut state = state();
        state.set_screen_fixture(Screen::More);
        assert_eq!(page_under(&state), Screen::More);
        state.navigate(Screen::Settings);
        state.navigate(Screen::Colors);
        // Off iOS the egui pages are used and own their scroll positions.
        let expected = if apprewrite_platform::HAS_NATIVE_NAV { Screen::More } else { Screen::Colors };
        assert_eq!(page_under(&state), expected);
    }

    #[test]
    fn the_map_opened_from_home_keeps_home_underneath_not_more() {
        let mut state = state();
        state.set_screen_fixture(Screen::Home);
        state.navigate(Screen::Map);
        let expected = if apprewrite_platform::HAS_NATIVE_NAV { Screen::Home } else { Screen::Map };
        assert_eq!(page_under(&state), expected);
        apply_event(&mut state, "closed", "");
        assert_eq!(state.screen(), &Screen::Home, "closing the map returns to Home");
    }

    #[test]
    fn the_map_opened_from_the_timetable_keeps_the_timetable_underneath() {
        let mut state = state();
        state.set_screen_fixture(Screen::Timetable);
        state.navigate(Screen::Map);
        let expected = if apprewrite_platform::HAS_NATIVE_NAV { Screen::Timetable } else { Screen::Map };
        assert_eq!(page_under(&state), expected);
    }

    #[test]
    fn the_ct_colour_is_its_own_setting_beside_any_colour_theme() {
        let mut state = state();
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["ct_color_custom"], false);
        assert_eq!(value["ct_color"], rgb(theme::danger()));
        let theme_before = state.color_theme().to_owned();
        apply_event(&mut state, "ct_color", "#336699");
        assert_eq!(state.ct_color(), Some(0x336699));
        assert_eq!(state.color_theme(), theme_before, "a preset stays selected");
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["ct_color"], 0x336699);
        assert_eq!(value["ct_color_custom"], true);
        apply_event(&mut state, "ct_color", "nonsense");
        assert_eq!(state.ct_color(), Some(0x336699));
        apply_event(&mut state, "ct_color_reset", "");
        assert_eq!(state.ct_color(), None);
    }

    #[test]
    fn developer_diagnostics_open_the_diagnostics_page_from_settings() {
        let mut state = state();
        state.set_screen_fixture(Screen::More);
        state.navigate(Screen::Settings);
        apply_event(&mut state, "open_diagnostics", "");
        assert_eq!(state.screen(), &Screen::Diagnostics);
        state.back();
        assert_eq!(state.screen(), &Screen::Settings, "Back comes home to Settings");
        // Anywhere else the event does nothing.
        state.set_screen_fixture(Screen::Home);
        apply_event(&mut state, "open_diagnostics", "");
        assert_eq!(state.screen(), &Screen::Home);
    }

    #[test]
    fn the_scanner_zoom_choice_and_the_map_page_reach_the_native_screens() {
        let mut state = state();
        // (Settings persist between tests, so start from the lowest choice explicitly.)
        state.set_scan_zoom_level(2);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["scan_zoom"], 0, "2x is the first choice");
        apply_event(&mut state, "scan_zoom", "2");
        assert_eq!(state.scan_zoom_level(), 4);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["scan_zoom"], 2);
        // Nonsense never leaves the 2 to 4 range.
        apply_event(&mut state, "scan_zoom", "250");
        assert_eq!(state.scan_zoom_level(), 4);
        state.set_screen_fixture(Screen::More);
        state.navigate(Screen::Map);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["screen"], "map");
        assert_eq!(is_native_screen(state.screen()), apprewrite_platform::HAS_NATIVE_NAV);
        apply_event(&mut state, "closed", "");
        assert_eq!(state.screen(), &Screen::More, "leaving the map goes back to More");
    }

    #[test]
    fn cca_points_is_a_native_page_opened_from_more() {
        let mut state = state();
        state.set_screen_fixture(Screen::More);
        state.navigate(Screen::Cca);
        assert_eq!(is_native_screen(&Screen::Cca), apprewrite_platform::HAS_NATIVE_NAV);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["screen"], "cca");
        assert_eq!(Screen::Cca.title(), "CCA Points");
        // Swiping back out of it goes to More again.
        apply_event(&mut state, "closed", "");
        if apprewrite_platform::HAS_NATIVE_NAV {
            assert_eq!(state.screen(), &Screen::More);
        }
    }

    #[test]
    fn exam_results_and_balance_are_native_pages_like_settings() {
        let mut state = state();
        for (screen, name) in [(Screen::Exams, "exams"), (Screen::Balance, "balance")] {
            state.set_screen_fixture(Screen::More);
            state.navigate(screen.clone());
            assert_eq!(is_native_screen(&screen), apprewrite_platform::HAS_NATIVE_NAV);
            let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
            assert_eq!(value["screen"], name);
            assert!(value["page"]["sections"].is_array(), "{name} sends a page to draw");
            // Settings do not carry a page.
            if apprewrite_platform::HAS_NATIVE_NAV {
                assert_eq!(page_under(&state), Screen::More);
            }
            // Swiping or tapping back out of it shows More again.
            apply_event(&mut state, "screen", name);
            assert_eq!(state.screen(), &screen);
            apply_event(&mut state, "closed", "");
            assert_eq!(state.screen(), &Screen::More);
        }
        state.set_screen_fixture(Screen::More);
        state.navigate(Screen::Settings);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert!(value["page"].is_null());
    }

    #[test]
    fn every_notification_has_a_switch_that_reaches_the_app() {
        let mut state = state();
        let keys = [
            "notify_lessons",
            "notify_scan",
            "notify_deadlines",
            "notify_dl_day",
            "notify_dl_hour",
            "notify_dl_assignments",
            "notify_dl_quizzes",
            "notify_dl_tests",
            "notify_dl_etests",
            "notify_dl_discussions",
        ];
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        for key in keys {
            // Everything is on at first except discussions.
            assert_eq!(value[key], key != "notify_dl_discussions", "{key} at first");
        }
        for key in keys {
            let on = key == "notify_dl_discussions";
            apply_event(&mut state, key, if on { "0" } else { "1" });
            apply_event(&mut state, key, if on { "1" } else { "0" });
            let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
            assert_eq!(value[key], on, "{key} after switching");
        }
        assert!(!state.notification_prefs().lessons);
        assert!(!state.notification_prefs().scan_countdown);
        assert!(state.notification_prefs().deadline_discussions);
        // A key that is not a notification is ignored.
        assert!(!state.set_notification_pref("notify_nothing", true));
    }

    #[test]
    fn the_brightspace_link_and_the_filter_reach_the_app() {
        let mut state = state();
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["deadlines_url"], "");
        assert_eq!(value["deadlines_home"], true);
        apply_event(&mut state, "deadlines_url", "  https://school.brightspace.com/feed.ics?token=abc ");
        assert_eq!(state.deadlines_url(), "https://school.brightspace.com/feed.ics?token=abc");
        apply_event(&mut state, "deadlines_home", "0");
        assert!(!state.deadlines_on_home());
        apply_event(&mut state, "deadlines_home", "1");
        assert!(state.deadlines_on_home());
        // The monthly view switch is not in Settings: it lives in the Deadlines tab's menu.
        assert!(state.deadlines_in_month());
        // The opening dates are hidden until the student turns them on; kinds toggle one by one.
        assert_eq!(state.deadlines_hidden(), ["phase:opens"]);
        state.set_deadline_hidden("kind:test", true);
        state.set_deadline_hidden("kind:test", true);
        assert_eq!(state.deadlines_hidden(), ["phase:opens", "kind:test"]);
        state.set_deadline_hidden("phase:opens", false);
        assert_eq!(state.deadlines_hidden(), ["kind:test"]);
    }

    #[test]
    fn the_nickname_is_saved_cleaned_and_shortened() {
        let mut state = state();
        apply_event(&mut state, "nickname", "  Sheng   Jie ");
        assert_eq!(state.nickname(), "Sheng Jie");
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["nickname"], "Sheng Jie");
        apply_event(&mut state, "nickname", &"x".repeat(80));
        assert_eq!(state.nickname().chars().count(), 24);
        apply_event(&mut state, "nickname", "   ");
        assert_eq!(state.nickname(), "");
    }

    #[test]
    fn a_page_that_never_showed_is_handed_over_again_a_few_times() {
        let ms = std::time::Duration::from_millis;
        assert!(!needs_reopen(None, 0));
        assert!(!needs_reopen(Some(ms(300)), 0));
        assert!(needs_reopen(Some(ms(900)), 0));
        assert!(needs_reopen(Some(ms(2000)), MAX_REOPENS - 1));
        assert!(!needs_reopen(Some(ms(2000)), MAX_REOPENS));
    }

    #[test]
    fn the_two_custom_theme_colours_reach_the_app_and_select_the_custom_theme() {
        let mut state = AppState::new(Some(std::env::temp_dir().join("npgo-custom-theme-test")));
        apply_event(&mut state, "custom_theme_primary", "#112233");
        assert_eq!(state.color_theme(), "custom");
        assert_eq!(state.custom_theme().0, 0x112233);
        apply_event(&mut state, "custom_theme_secondary", "ff8800");
        assert_eq!(state.custom_theme(), (0x112233, 0xFF8800));
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["color_theme"], "custom");
        assert_eq!(value["color_theme_name"], "Custom");
        assert_eq!(value["custom_theme_primary"], 0x112233);
        let themes = value["themes"].as_array().unwrap();
        assert_eq!(themes.last().unwrap()["id"], "custom");
        assert_eq!(themes.last().unwrap()["dark"], 0xFF8800);
        // Rubbish is ignored.
        apply_event(&mut state, "custom_theme_primary", "banana");
        apply_event(&mut state, "custom_theme_primary", "12345");
        assert_eq!(state.custom_theme(), (0x112233, 0xFF8800));
        // Picking another theme and coming back keeps the colours.
        apply_event(&mut state, "color_theme", "classic");
        assert_eq!(state.color_theme(), "classic");
        apply_event(&mut state, "color_theme", "custom");
        assert_eq!(state.color_theme(), "custom");
        assert_eq!(state.custom_theme(), (0x112233, 0xFF8800));
    }

    #[test]
    fn the_hold_gap_ct_lead_and_map_default_reach_the_app_and_back() {
        let mut state = state();
        // This state shares the machine's settings file with the other tests, so the starting
        // values are set here rather than assumed.
        state.set_haptic_pair_gap_ms(55);
        state.set_ct_home_lead_days(7);
        state.set_map_default_mode(0);
        state.set_map_app(0);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["haptic_pair_gap"], 55);
        assert_eq!(value["haptic_pair_gap_min"], 10);
        assert_eq!(value["haptic_pair_gap_max"], 300);
        assert_eq!(value["ct_home_lead"], 7);
        assert_eq!(value["ct_home_lead_min"], 1);
        assert_eq!(value["ct_home_lead_max"], 365);
        assert_eq!(value["map_default_mode"], 0);
        assert_eq!(value["map_app"], 0);
        apply_event(&mut state, "haptic_pair_gap", "32");
        apply_event(&mut state, "ct_home_lead", "10");
        apply_event(&mut state, "map_default_mode", "1");
        apply_event(&mut state, "map_app", "2");
        assert_eq!(state.haptic_pair_gap_ms(), 32);
        assert_eq!(state.ct_home_lead_days(), 10, "any whole number of days");
        assert_eq!(state.map_default_mode(), 1);
        assert_eq!(state.map_app(), 2);
        apply_event(&mut state, "map_app", "maps");
        assert_eq!(state.map_app(), 2, "rubbish is ignored");
        // Rubbish is ignored; numbers out of range are held to the range.
        apply_event(&mut state, "ct_home_lead", "soon");
        apply_event(&mut state, "haptic_pair_gap", "fast");
        assert_eq!(state.ct_home_lead_days(), 10);
        assert_eq!(state.haptic_pair_gap_ms(), 32);
        apply_event(&mut state, "ct_home_lead", "0");
        assert_eq!(state.ct_home_lead_days(), 1);
        apply_event(&mut state, "ct_home_lead", "99999");
        assert_eq!(state.ct_home_lead_days(), 365);
        apply_event(&mut state, "ct_home_lead", "10");
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["ct_home_lead"], 10);
        assert_eq!(value["map_default_mode"], 1);
        assert_eq!(value["map_app"], 2);
        // Leave the shared file as found.
        state.set_haptic_pair_gap_ms(55);
        state.set_ct_home_lead_days(7);
        state.set_map_default_mode(0);
        state.set_map_app(0);
    }

    #[test]
    fn the_leave_by_switch_and_spare_time_reach_the_app_and_back() {
        let mut state = state();
        state.set_leave_by_enabled(true);
        state.set_leave_by_extra_min(5);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["leave_by"], true);
        assert_eq!(value["leave_by_extra"], 1, "5 minutes is the middle segment");
        apply_event(&mut state, "leave_by_extra", "2");
        assert_eq!(state.leave_by_extra_min(), 10);
        apply_event(&mut state, "leave_by_extra", "0");
        assert_eq!(state.leave_by_extra_min(), 0);
        apply_event(&mut state, "leave_by_extra", "later");
        assert_eq!(state.leave_by_extra_min(), 0, "rubbish is ignored");
        apply_event(&mut state, "leave_by", "0");
        assert!(!state.leave_by_enabled());
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["leave_by"], false);
        assert_eq!(value["leave_by_extra"], 0);
        // Leave the shared file as found.
        state.set_leave_by_enabled(true);
        state.set_leave_by_extra_min(5);
    }

    #[test]
    fn a_custom_palette_uses_the_students_main_colour_in_light_and_dark() {
        let palette = crate::color_themes::custom_palette(0x2F6BFF, 0xFF8A3D);
        assert_eq!(palette.light.primary, Some(egui::Color32::from_rgb(0x2F, 0x6B, 0xFF)));
        assert!(palette.dark.primary.is_some());
        assert_ne!(palette.light.primary, palette.dark.primary, "dark mode lightens it");
        assert_eq!(
            crate::color_themes::resolve("custom", (0x2F6BFF, 0xFF8A3D)).light.primary,
            palette.light.primary
        );
        assert_eq!(
            crate::color_themes::resolve("classic", (1, 2)).light.primary,
            None
        );
    }

    #[test]
    fn the_haptic_strength_slider_reaches_the_app_and_stays_in_range() {
        let mut state = state();
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["haptic_strength_min"], 10);
        assert_eq!(value["haptic_strength_max"], 100);
        apply_event(&mut state, "haptic_strength", "85");
        assert_eq!(state.haptic_strength(), 85);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["haptic_strength"], 85);
        // Never below the weakest tap (a slider at zero would look like a broken button).
        apply_event(&mut state, "haptic_strength", "0");
        assert_eq!(state.haptic_strength(), 10);
        apply_event(&mut state, "haptic_strength", "250");
        assert_eq!(state.haptic_strength(), 100);
        apply_event(&mut state, "haptic_strength", "banana");
        assert_eq!(state.haptic_strength(), 100);
    }

    #[test]
    fn junk_from_swift_changes_nothing() {
        let mut state = state();
        let before = snapshot(&state);
        apply_event(&mut state, "theme_choice", "-1");
        apply_event(&mut state, "color_theme", "no-such-theme");
        apply_event(&mut state, "no_such_key", "1");
        assert_eq!(snapshot(&state), before);
    }

    #[test]
    fn navigating_inside_the_native_stack_moves_the_app_screen_with_it() {
        let mut state = state();
        state.set_screen_fixture(Screen::More);
        state.navigate(Screen::Settings);
        apply_event(&mut state, "screen", "colors");
        assert_eq!(state.screen(), &Screen::Colors);
        apply_event(&mut state, "screen", "settings");
        assert_eq!(state.screen(), &Screen::Settings);
        apply_event(&mut state, "closed", "");
        assert_eq!(state.screen(), &Screen::More);
    }

    #[test]
    fn closing_from_the_themes_page_unwinds_to_the_page_that_opened_settings() {
        let mut state = state();
        state.set_screen_fixture(Screen::More);
        state.navigate(Screen::Settings);
        state.navigate(Screen::Colors);
        apply_event(&mut state, "closed", "");
        assert_eq!(state.screen(), &Screen::More);
    }

    #[test]
    fn off_ios_the_egui_pages_stay_in_charge() {
        assert!(!is_native_screen(&Screen::Settings) || apprewrite_platform::HAS_NATIVE_NAV);
        let mut state = state();
        let mut native = NativeSettings::default();
        state.set_screen_fixture(Screen::More);
        state.navigate(Screen::Settings);
        native.sync(&mut state, &egui::Context::default());
        assert_eq!(state.screen(), &Screen::Settings);
    }

    #[test]
    fn a_class_location_reaches_the_map_once() {
        let mut state = AppState::new(None);
        set_map_destination("  BLK 68 # 01-01 ");
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["map_destination"], "BLK 68 # 01-01");
        // The native map reports it taken; the next snapshot starts clean.
        apply_event(&mut state, "map_destination", "");
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state)).unwrap();
        assert_eq!(value["map_destination"], "");
        // A non-empty event is never a way to set one from outside.
        apply_event(&mut state, "map_destination", "BLK 1");
        assert_eq!(map_destination(), "");
    }

}
