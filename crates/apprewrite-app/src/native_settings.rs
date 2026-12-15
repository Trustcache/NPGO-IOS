//! The native iPhone Settings and Themes screens.
//!
//! On iOS these two pages are real UIKit screens (a navigation controller with a large title,
//! grouped table rows, system switches, segmented controls and sliders) so every control is the
//! system's own Liquid Glass, not an egui look-alike. Rust stays the owner of all state: this
//! module sends Swift a JSON snapshot whenever something changes and applies the changes Swift
//! reports back through the same setters the egui page used.
//!
//! Off iOS the egui pages in `screens::settings` are used and none of this is active.

use apprewrite_api::Screen;
use apprewrite_api::model::{ThemeChoice, WebViewRendering};
use apprewrite_platform::NativeSettingsStyle;
use apprewrite_service::state::{
    AppState, SPLASH_SCALE_MAX, SPLASH_SCALE_MIN, SPLASH_ZOOM_MAX, SPLASH_ZOOM_MIN,
};
use apprewrite_theme as theme;
use serde_json::json;

/// The app version as people read it: `3.0.0` is shown as `3.0`.
pub fn display_version() -> &'static str {
    let version = env!("CARGO_PKG_VERSION");
    version.strip_suffix(".0").unwrap_or(version)
}

/// True for the pages Swift draws.
pub fn is_native_screen(screen: &Screen) -> bool {
    apprewrite_platform::HAS_NATIVE_NAV && matches!(screen, Screen::Settings | Screen::Colors)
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

fn style_now() -> NativeSettingsStyle {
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
        .find(|earlier| !matches!(earlier, Screen::Settings | Screen::Colors))
        .cloned()
        .unwrap_or(Screen::More)
}

/// Everything the native screens show, as JSON. Swift never invents state: it renders this.
pub fn snapshot(state: &AppState, stage: (f32, f32)) -> String {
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
        .collect();
    let pan = state.splash_pan_percent();
    let diagnostics = state.show_diagnostics();
    json!({
        "screen": if *state.screen() == Screen::Colors { "colors" } else { "settings" },
        "version": display_version(),
        "theme_choice": state.theme_choice().index(),
        "color_theme": current,
        "color_theme_name": crate::color_themes::display_name(current),
        "themes": themes,
        "barcode_home": state.show_barcode_home(),
        "barcode_more": state.show_barcode_more(),
        "haptics": state.haptics(),
        "scale": state.splash_scale_percent(),
        "scale_min": SPLASH_SCALE_MIN,
        "scale_max": SPLASH_SCALE_MAX,
        "zoom": state.splash_zoom_percent(),
        "zoom_min": SPLASH_ZOOM_MIN,
        "zoom_max": SPLASH_ZOOM_MAX,
        "has_gif": state.splash_gif().is_some(),
        "show_preview": state.show_splash_preview(),
        "stage_w": stage.0,
        "stage_h": stage.1,
        "pan_x": pan.0,
        "pan_y": pan.1,
        "picture_edited": state.splash_zoom_percent() != 100 || pan != (0, 0),
        "rendering": state.webview_rendering().index(),
        "direct_saml": state.direct_saml_refresh(),
        "enhanced_qr": state.qr_enhanced_detection(),
        "speedup_cam": state.experimental_speedup_cam(),
        "decode_speedup": state.experimental_camera_decode_speedup(),
        "diagnostics": diagnostics,
        "storage_dir": if diagnostics { state.storage_info().directory } else { String::new() },
    })
    .to_string()
}

fn flag(value: &str) -> bool {
    value == "1" || value == "true"
}

/// Apply one change reported by the native screens. Unknown keys and unparsable values are
/// ignored, so a newer Swift side can never wedge an older Rust side.
pub fn apply_event(state: &mut AppState, key: &str, value: &str) {
    match key {
        "theme_choice" => {
            if let Ok(index) = value.parse::<usize>() {
                state.set_theme(ThemeChoice::from_index(index));
            }
        }
        "color_theme" => {
            if let Some(candidate) = crate::color_themes::THEMES
                .iter()
                .find(|candidate| candidate.id == value)
            {
                state.set_color_theme(candidate.id, candidate.name);
            }
        }
        "barcode_home" => state.set_show_barcode_home(flag(value)),
        "barcode_more" => state.set_show_barcode_more(flag(value)),
        "haptics" => state.set_haptics(flag(value)),
        "direct_saml" => state.set_direct_saml_refresh(flag(value)),
        "enhanced_qr" => state.set_qr_enhanced_detection(flag(value)),
        "speedup_cam" => state.set_experimental_speedup_cam(flag(value)),
        "decode_speedup" => state.set_experimental_camera_decode_speedup(flag(value)),
        "diagnostics" => state.set_show_diagnostics(flag(value)),
        "rendering" => {
            if let Ok(index) = value.parse::<usize>() {
                state.set_webview_rendering(WebViewRendering::from_index(index));
            }
        }
        "scale" => {
            if let Ok(percent) = value.parse::<u8>() {
                state.set_splash_scale(percent.clamp(SPLASH_SCALE_MIN, SPLASH_SCALE_MAX));
            }
        }
        "zoom" => {
            if let Ok(percent) = value.parse::<u8>() {
                state.set_splash_zoom(percent.clamp(SPLASH_ZOOM_MIN, SPLASH_ZOOM_MAX));
            }
        }
        "show_preview" => state.set_show_splash_preview(flag(value)),
        "pan" => {
            if let Some((x, y)) = value.split_once(',')
                && let (Ok(x), Ok(y)) = (x.parse::<i16>(), y.parse::<i16>())
            {
                state.set_splash_pan(x, y);
            }
        }
        "splash_reset_size" => state.set_splash_scale(100),
        "splash_reset_picture" => {
            state.set_splash_zoom(100);
            state.set_splash_pan(0, 0);
        }
        "splash_replace" => {
            if let Err(err) = apprewrite_platform::pick_splash_gif() {
                state.note_settings_action(format!("Cannot open the picker: {err}"));
            }
        }
        "splash_default" => {
            state.clear_splash_gif();
            let _ = apprewrite_platform::reset_splash_gif();
        }
        // The user pushed or popped inside the native navigation stack.
        "screen" => match value {
            "colors" => state.navigate(Screen::Colors),
            "settings" => {
                if *state.screen() == Screen::Colors {
                    state.back();
                }
            }
            _ => {}
        },
        // The user swiped or tapped back out of Settings: the egui page under it shows again.
        "closed" => {
            while matches!(state.screen(), Screen::Settings | Screen::Colors) {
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

/// Keeps the native screens in step with the app's state, once per frame.
#[derive(Default)]
pub struct NativeSettings {
    open: bool,
    last_json: String,
    last_style: Option<NativeSettingsStyle>,
    /// Which picture Swift was last given for the preview: the custom one's buffer, or the
    /// bundled animation (`None`).
    preview_sent: Option<Option<(usize, usize)>>,
}

/// Content key of a picture, so Swift decodes a replaced one once and only once.
fn preview_key(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish() | 1
}

impl NativeSettings {
    pub fn sync(&mut self, state: &mut AppState, ctx: &egui::Context) {
        if !apprewrite_platform::HAS_NATIVE_NAV {
            return;
        }
        let events = apprewrite_platform::take_native_settings_events();
        let changed = !events.is_empty();
        for (key, value) in events {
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
            return;
        }
        let style = style_now();
        if self.last_style != Some(style) {
            apprewrite_platform::set_native_settings_style(style);
            self.last_style = Some(style);
        }
        let source = state.splash_gif().cloned();
        let identity = source.as_ref().map(|bytes| (std::sync::Arc::as_ptr(bytes) as usize, bytes.len()));
        if self.preview_sent != Some(identity) {
            match &source {
                Some(bytes) => {
                    apprewrite_platform::set_native_settings_preview(bytes, preview_key(bytes));
                }
                None => apprewrite_platform::set_native_settings_preview(
                    crate::screens::dance::bundled_gif(),
                    0,
                ),
            }
            self.preview_sent = Some(identity);
        }
        let stage = crate::screens::dance::stage_size(ctx);
        let json = snapshot(state, (stage.x, stage.y));
        if !self.open {
            apprewrite_platform::open_native_settings(&json);
            self.open = true;
            self.last_json = json;
        } else if json != self.last_json {
            apprewrite_platform::update_native_settings(&json);
            self.last_json = json;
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
        state.set_splash_scale(135);
        let value: serde_json::Value = serde_json::from_str(&snapshot(&state, (390.0, 700.0))).unwrap();
        assert_eq!(value["screen"], "settings");
        assert_eq!(value["version"], display_version());
        assert_eq!(display_version(), "3.0");
        assert_eq!(value["barcode_home"], false);
        assert_eq!(value["scale"], 135);
        assert_eq!(value["has_gif"], false);
        assert!(value["themes"].as_array().is_some_and(|list| list.len() > 3));
        for key in [
            "theme_choice", "color_theme", "color_theme_name", "barcode_more", "haptics", "zoom",
            "rendering", "direct_saml", "enhanced_qr", "speedup_cam", "decode_speedup",
            "diagnostics", "show_preview", "stage_w", "stage_h", "pan_x", "pan_y", "scale_min", "scale_max", "zoom_min", "zoom_max", "picture_edited",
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
        apply_event(&mut state, "scale", "145");
        assert_eq!(state.splash_scale_percent(), 145);
        apply_event(&mut state, "splash_reset_size", "");
        assert_eq!(state.splash_scale_percent(), 100);
        apply_event(&mut state, "pan", "12,-30");
        assert_eq!(state.splash_pan_percent(), (12, -30));
        apply_event(&mut state, "pan", "x,y");
        assert_eq!(state.splash_pan_percent(), (12, -30));
        apply_event(&mut state, "show_preview", "1");
        assert!(state.show_splash_preview());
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
    fn junk_from_swift_changes_nothing() {
        let mut state = state();
        let before = snapshot(&state, (390.0, 700.0));
        apply_event(&mut state, "scale", "banana");
        apply_event(&mut state, "theme_choice", "-1");
        apply_event(&mut state, "color_theme", "no-such-theme");
        apply_event(&mut state, "no_such_key", "1");
        assert_eq!(snapshot(&state, (390.0, 700.0)), before);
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
}
