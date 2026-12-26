//! Platform-specific helpers. Unsafe JNI lives in `android.rs` and `scan.rs`;
//! the host build is a no-op shim.

use std::sync::OnceLock;

use serde::Serialize;

/// The app's package id; also an external deep-link callback scheme.
pub const SSO_PACKAGE: &str = "com.apprewrite.npgo";
/// Original package callback scheme accepted by the existing SSO flow.
pub const SSO_CALLBACK_PACKAGE: &str = "sg.edu.np.npgo";

/// A concrete alarm plus the notification it should post. Kept here so the
/// platform has no dependency on the service's reminder planner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedReminder {
    pub dedupe_key: String,
    pub request_code: i32,
    pub title: String,
    pub body: String,
    pub trigger_at_millis: i64,
    pub lesson_at_millis: i64,
}

pub mod browser;
pub mod qr_guide;
pub mod scan;
pub mod symbols;

pub fn payload_json(reminders: &[PlannedReminder]) -> String {
    serde_json::to_string(reminders).unwrap_or_else(|_| "[]".to_owned())
}

/// One-shot startup phase timing for the `AppRewriteStartup` logcat tag. The
/// origin is the first call (`android_main`); phases log elapsed ms from
/// native startup. Phase names and durations only: never log paths beyond the
/// app data dir, session values, cookies or URLs.
pub mod startup {
    use std::sync::Once;
    use std::sync::OnceLock;
    use std::time::Instant;

    pub const TAG: &str = "AppRewriteStartup";

    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    static FIRST_UI_FRAME: Once = Once::new();

    /// The process-wide startup instant.
    pub fn origin() -> Instant {
        *ORIGIN.get_or_init(Instant::now)
    }

    /// Log a phase with elapsed time since the startup origin.
    pub fn mark(phase: &str) {
        log::info!(target: TAG, "{phase}: +{} ms", elapsed_ms());
    }

    /// Log a phase plus how long that phase itself took.
    pub fn mark_since(phase: &str, since: Instant) {
        log::info!(
            target: TAG,
            "{phase}: +{} ms (took {} ms)",
            elapsed_ms(),
            since.elapsed().as_millis()
        );
    }

    /// First `App::ui` pass; later passes stay silent.
    pub fn mark_first_ui_frame() {
        FIRST_UI_FRAME.call_once(|| mark("first App::ui frame"));
    }

    pub fn elapsed_ms() -> u128 {
        origin().elapsed().as_millis()
    }
}

/// UI wake-up handle registered by the app shell. Android callbacks run on the
/// Java/UI thread outside egui's frame loop, so they must request a repaint
/// explicitly or an idle app would ignore them until the next event.
static REPAINT_CONTEXT: OnceLock<egui::Context> = OnceLock::new();

pub fn register_repaint_context(ctx: &egui::Context) {
    // `App::ui` registers on every pass; the first marks the first frame handed to egui.
    startup::mark_first_ui_frame();
    let _ = REPAINT_CONTEXT.set(ctx.clone());
}

/// A widget asked for the attendance scanner (`com.apprewrite.npgo://scan`).
static SCAN_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Remember that the scanner was asked for from outside the app (a widget tap).
pub fn request_scan() {
    SCAN_REQUEST.store(true, std::sync::atomic::Ordering::Release);
    wake_ui();
}

/// Take the pending scanner request, if any.
pub fn take_scan_request() -> bool {
    SCAN_REQUEST.swap(false, std::sync::atomic::Ordering::AcqRel)
}

/// The Action Button (or a shortcut) asked for the student barcode
/// (`com.apprewrite.npgo://barcode`).
static BARCODE_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Remember that the student barcode was asked for from outside the app.
pub fn request_barcode() {
    BARCODE_REQUEST.store(true, std::sync::atomic::Ordering::Release);
    wake_ui();
}

/// Take the pending barcode request, if any.
pub fn take_barcode_request() -> bool {
    BARCODE_REQUEST.swap(false, std::sync::atomic::Ordering::AcqRel)
}

/// A "leave by" notification was tapped (`com.apprewrite.npgo://home`): the app should come up
/// on Home, where its countdown card is.
static HOME_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Remember that Home was asked for from outside the app.
pub fn request_home() {
    HOME_REQUEST.store(true, std::sync::atomic::Ordering::Release);
    wake_ui();
}

/// Take the pending Home request, if any.
pub fn take_home_request() -> bool {
    HOME_REQUEST.swap(false, std::sync::atomic::Ordering::AcqRel)
}

/// A page asked for from outside the app by a Siri shortcut (`com.apprewrite.npgo://deadlines`,
/// `://gpa`): its name, until the app takes it.
static DESTINATION_REQUEST: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

/// Remember that a page was asked for from outside the app.
pub fn request_destination(name: &'static str) {
    match DESTINATION_REQUEST.lock() {
        Ok(mut slot) => *slot = Some(name),
        Err(poisoned) => *poisoned.into_inner() = Some(name),
    }
    wake_ui();
}

/// Take the pending page request, if any.
pub fn take_destination() -> Option<&'static str> {
    match DESTINATION_REQUEST.lock() {
        Ok(mut slot) => slot.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

/// A module asked for by tapping it in iPhone search, until the app takes it.
static MODULE_REQUEST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Remember that a module was asked for from outside the app.
pub fn request_module(id: &str) {
    match MODULE_REQUEST.lock() {
        Ok(mut slot) => *slot = Some(id.to_owned()),
        Err(poisoned) => *poisoned.into_inner() = Some(id.to_owned()),
    }
    wake_ui();
}

/// Take the pending module request, if any.
pub fn take_module_request() -> Option<String> {
    match MODULE_REQUEST.lock() {
        Ok(mut slot) => slot.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

/// The leave-by plan Swift worked out (a JSON array), kept for Home's countdown card.
static LEAVE_PLAN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Keep the plan Swift reports and wake the UI to show it.
pub fn set_leave_plan(json: &str) {
    match LEAVE_PLAN.lock() {
        Ok(mut slot) => *slot = json.to_owned(),
        Err(poisoned) => *poisoned.into_inner() = json.to_owned(),
    }
    wake_ui();
}

/// The latest plan: a JSON array, or an empty string before there is one.
pub fn leave_plan_json() -> String {
    match LEAVE_PLAN.lock() {
        Ok(slot) => slot.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

/// Ask Swift to work out, schedule and report the "leave by" notifications for the classes in
/// `json` (see the app's `leave_by`). iOS only; elsewhere nothing plans them.
pub fn plan_leave_by(json: &str) {
    #[cfg(target_os = "ios")]
    ios::plan_leave_by(json);
    #[cfg(not(target_os = "ios"))]
    let _ = json;
}

/// Hand the home-screen widgets their data (a JSON snapshot). iOS only; elsewhere nothing
/// reads it.
pub fn publish_widget_snapshot(json: &str) {
    #[cfg(target_os = "ios")]
    ios::publish_widget_snapshot(json);
    #[cfg(not(target_os = "ios"))]
    let _ = json;
}

/// Share a picture of the week's timetable through the system share sheet. `json` describes the
/// week (see the app's `share_json`). iOS only.
pub fn share_timetable(json: &str) {
    #[cfg(target_os = "ios")]
    ios::share_timetable(json);
    #[cfg(not(target_os = "ios"))]
    let _ = json;
}

/// Show, update or end the iOS Live Activity counting down to a class. `json` is the countdown
/// (see the app's `class_countdown`), or an empty string for none. iOS only.
pub fn set_class_countdown(json: &str) {
    #[cfg(target_os = "ios")]
    ios::set_class_countdown(json);
    #[cfg(not(target_os = "ios"))]
    let _ = json;
}

pub fn wake_ui() {
    if let Some(ctx) = REPAINT_CONTEXT.get() {
        ctx.request_repaint();
    }
}

pub type McPick = Option<Result<(String, Vec<u8>), &'static str>>;

/// Result of the system save dialog for a downloaded MC attachment. Cancelled
/// is not an error and should not produce a notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McSaveResult {
    Cancelled,
    Saved,
    Failed,
}

#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub fn pick_mc_file() -> Result<i64, &'static str> {
    Err("The medical certificate picker is available on mobile.")
}

#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub fn take_mc_pick() -> Option<(i64, McPick)> {
    None
}

/// Hand attachment bytes to the system save dialog. The host has no document
/// provider, so it fails without keeping the bytes.
#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub fn save_mc_file(_name: &str, _mime: &str, _bytes: &[u8]) -> Result<i64, String> {
    Err("Saving medical certificate attachments is available on mobile.".to_owned())
}

#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub fn take_mc_saved() -> Option<(i64, McSaveResult)> {
    None
}

#[cfg(target_os = "android")]
pub use android::{pick_mc_file, save_mc_file, take_mc_pick, take_mc_saved};

#[cfg(target_os = "ios")]
pub use ios::{pick_mc_file, save_mc_file, take_mc_pick, take_mc_saved};

/// The only NPGo platform cookies cleared on an automatic session refresh.
/// Microsoft/IdP cookies and all unrelated hosts are never touched.
pub const NPGO_AUTH_COOKIES: &[&str] = &["nr1Users", "nr2Users", "ASP.NET_SessionId", "Users.sid"];
pub const NPGO_SESSION_COOKIE: &str = "nr2Users";

/// The URI delivered by the platform plus the cookie header captured with it.
/// The WebView keeps its own authenticated cookie jar, so the Rust `reqwest`
/// client cannot see those cookies unless they are handed off explicitly.
#[derive(Clone, PartialEq, Eq)]
pub struct SsoCallback {
    pub uri: String,
    pub cookies: String,
}

fn redacted(value: &str) -> &'static str {
    if value.is_empty() {
        "<empty>"
    } else {
        "<redacted>"
    }
}

/// The callback URI carries the authorization code and the header carries
/// the session: neither is printed.
impl std::fmt::Debug for SsoCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SsoCallback")
            .field("uri", &redacted(&self.uri))
            .field("cookies", &redacted(&self.cookies))
            .finish()
    }
}

impl std::fmt::Debug for WebSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebSession")
            .field("cookies", &redacted(&self.cookies))
            .field("url", &self.url)
            .field("name", &self.name)
            .finish()
    }
}

/// Web-session return leg, distinct from the callback-query path. The WebView
/// completed "Login with email" on the NPGo site; the URL and cookie header
/// are handed to Rust to be adopted as a session. The URL is empty when the
/// session was read straight from the cookie jar; it is diagnostic only and
/// never authorizes.
#[derive(Clone, PartialEq, Eq)]
pub struct WebSession {
    pub cookies: String,
    pub url: String,
    /// Display name from the authenticated dashboard; `None` when unavailable.
    /// Metadata only — never sent to the server.
    pub name: Option<String>,
}

/// Result of a direct read of the WebView cookie jar, kept distinct from a
/// usable session so the launch path can tell "not yet readable" from "no
/// session". Diagnostics are names/flags only; cookie values never appear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredWebSession {
    Found(WebSession),
    /// The process-wide Android app handle was not initialised.
    NoPlatformHandle,
    /// The JNI call failed; the detail never contains cookie values.
    JniError(String),
    /// The jar returned no NPGo cookie header at all.
    EmptyJar,
    /// The jar had cookies, but no `nr2Users` session; names are diagnostic.
    CookieNames(String),
}

impl StoredWebSession {
    pub fn session(self) -> Option<WebSession> {
        match self {
            Self::Found(session) => Some(session),
            _ => None,
        }
    }

    /// Name-only diagnostic used for the bounded launch warm-up log.
    pub fn diagnostic(&self) -> String {
        match self {
            Self::Found(_) => "session cookie present".to_owned(),
            Self::NoPlatformHandle => "platform handle missing".to_owned(),
            Self::JniError(err) => format!("JNI error: {err}"),
            Self::EmptyJar => "empty jar".to_owned(),
            Self::CookieNames(names) => format!("cookie names present: {names}"),
        }
    }
}

/// A WebView cookie-jar read running off the frame thread. The platform starts
/// the worker (JNI + Chromium cookie store can take seconds on a cold process)
/// and the caller polls it without blocking. `try_take` is `None` while the read
/// is still running, so a slow jar never delays a frame.
#[derive(Debug)]
pub struct WebSessionProbe {
    rx: std::sync::mpsc::Receiver<StoredWebSession>,
}

impl WebSessionProbe {
    pub(crate) fn from_receiver(rx: std::sync::mpsc::Receiver<StoredWebSession>) -> Self {
        Self { rx }
    }

    /// Non-blocking result. A stopped worker is reported as a JNI error so the
    /// caller retries inside its warm-up bound instead of waiting forever.
    pub fn try_take(&self) -> Option<StoredWebSession> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(StoredWebSession::JniError(
                "cookie probe thread stopped".to_owned(),
            )),
        }
    }
}

/// Bracketed cookie names from a `Cookie` header; values are never retained.
pub fn cookie_names(header: &str) -> String {
    let names: Vec<&str> = header
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .map(|(name, _)| name.trim())
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        "[]".to_owned()
    } else {
        format!("[{}]", names.join(", "))
    }
}

/// Whether the shell draws its bottom navigation natively (iOS Liquid Glass) instead of in egui.
pub const HAS_NATIVE_NAV: bool = cfg!(target_os = "ios");

/// `NativeNav::clip_y` when nothing covers the bar.
pub const NAV_NOT_COVERED: f32 = 100_000.0;

/// What the native bottom bar needs each frame. Coordinates are egui points, which are
/// UIKit points on iOS (origin top-left of the window).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeNav {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Selected tab index, if any tab matches the current screen.
    pub selected: Option<usize>,
    /// Screen y (points) of the top edge of a sheet covering the bottom of the screen; the bar is
    /// cut off below it, as if the sheet were lying on top of it. `NAV_NOT_COVERED` = no sheet.
    pub clip_y: f32,
    /// Unread badge for the last tab ("More").
    pub unread: usize,
    /// `[r, g, b, a]`
    pub accent: [u8; 4],
    pub muted: [u8; 4],
    pub dark: bool,
}

/// Icon of a native glass button (an SF Symbol on iOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassSymbol {
    Back,
    Refresh,
    Bell,
    More,
    Close,
    Scan,
}

/// A circular native glass button floated over the egui view for one frame. The rect is in
/// egui points (UIKit points on iOS).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassButton {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub symbol: GlassSymbol,
    /// 0 = none; otherwise the unread count shown on the button.
    pub badge: u32,
    /// 0.0..=1.0, lower while the header scrolls under an edge.
    pub alpha: f32,
}

/// A native glass segmented control floated over the egui view for one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct GlassSegments {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub alpha: f32,
    pub selected: usize,
    pub labels: Vec<String>,
}

/// A native on/off switch floated over the egui view for one frame. The rect is the slot the
/// switch sits in (egui points); the native control keeps its own size inside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassSwitch {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub alpha: f32,
    pub on: bool,
}

/// A native glass button with a text label and/or an SF Symbol, optionally opening a menu.
/// The rect is the button's frame in egui points.
#[derive(Debug, Clone, PartialEq)]
pub struct GlassPill {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub alpha: f32,
    /// Title; empty for a symbol-only button.
    pub label: String,
    /// SF Symbol name; empty for a text-only button.
    pub symbol: String,
    /// Menu entries, one per line: `A\ttitle` (action), `0\ttitle` / `1\ttitle` (a toggle that
    /// is off / on) and `-` (starts a new group). Empty = a plain tap button.
    pub menu: String,
    /// The accent-tinted glass variant (the primary action).
    pub prominent: bool,
}

/// A native slider floated over the egui view for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassSlider {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub alpha: f32,
    pub min: f32,
    pub max: f32,
    pub value: f32,
    /// 0 = continuous; otherwise the slider snaps (and ticks) at this step.
    pub step: f32,
}

/// Kinds of haptic feedback the app asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haptic {
    /// The soft tick of a selection changing (tabs, segments, slider steps).
    Selection,
    /// A light tap (buttons).
    Light,
}

/// An SF Symbol rendered by the system: white on transparent, premultiplied RGBA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolBitmap {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Where an interactive edge swipe (back gesture) is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwipePhase {
    Began,
    Moved,
    /// Released far enough, or fast enough, to go back.
    Committed,
    /// Released short of the threshold, or interrupted.
    Cancelled,
}

/// One step of the iOS edge-swipe back gesture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwipeBackEvent {
    pub phase: SwipePhase,
    /// Finger travel as a fraction of the screen width, 0.0..=1.0.
    pub progress: f32,
    /// Horizontal velocity in screen widths per second (positive = rightwards).
    pub velocity: f32,
}

#[cfg(target_os = "ios")]
pub use ios::{
    close_native_settings, open_native_settings, pop_native_settings, set_native_settings_preview, set_native_settings_style,
    take_native_settings_events, update_native_settings,
    close_native_sheet, open_native_sheet, update_native_sheet,
    render_symbol, set_glass_behind_clip, set_glass_buttons, set_glass_refraction, set_glass_segments,
    set_glass_switches, set_native_nav, set_swipe_back_enabled, set_sync_present, system_font,
    take_glass_segment_picks, take_glass_switch_changes, take_glass_taps, take_native_nav_tap,
    native_push_progress, take_swipe_back_events,
};
#[cfg(target_os = "ios")]
pub use ios::{
    haptic, pick_profile_picture, remove_profile_picture, set_face_id_lock, set_glass_backdrop,
    set_glass_pills, set_glass_sliders, set_haptics_enabled, set_haptics_strength, set_ui_prefs, show_native_library,
    take_glass_menu_picks, take_glass_slider_changes, take_profile_picture_changed,
};

/// A real blur of the page behind a dialog, with a hole for the dialog itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassBackdrop {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

/// No native blur off iOS: the dialog keeps its plain egui scrim.
#[cfg(not(target_os = "ios"))]
pub fn set_glass_backdrop(_backdrop: Option<GlassBackdrop>, _dark: bool) {}

/// No native clip off iOS.
#[cfg(not(target_os = "ios"))]
pub fn set_glass_behind_clip(_clip: Option<[f32; 4]>) {}

/// No native pills off iOS: the egui buttons are used.
#[cfg(not(target_os = "ios"))]
pub fn set_glass_pills(_pills: &[GlassPill], _accent: [u8; 4], _dark: bool) {}

/// `(pill id, picked menu index)` pairs from native menu buttons.
#[cfg(not(target_os = "ios"))]
pub fn take_glass_menu_picks() -> Vec<(u32, usize)> {
    Vec::new()
}

#[cfg(not(target_os = "ios"))]
pub fn set_glass_sliders(_sliders: &[GlassSlider], _accent: [u8; 4], _dark: bool) {}

/// `(slider id, new value)` pairs from native sliders.
#[cfg(not(target_os = "ios"))]
pub fn take_glass_slider_changes() -> Vec<(u32, f32)> {
    Vec::new()
}

/// Haptics exist only on iOS here.
#[cfg(not(target_os = "ios"))]
pub fn set_haptics_enabled(_enabled: bool) {}

#[cfg(not(target_os = "ios"))]
pub fn set_haptics_strength(_percent: u8) {}

#[cfg(not(target_os = "ios"))]
pub fn set_ui_prefs(_pair_gap_millis: u16, _map_default_mode: u8, _map_app: u8) {}

#[cfg(not(target_os = "ios"))]
pub fn haptic(_kind: Haptic) {}

/// Face ID, the profile picture picker and the native Library page exist only on iOS here.
#[cfg(not(target_os = "ios"))]
pub fn set_face_id_lock(_enabled: bool) {}

#[cfg(not(target_os = "ios"))]
pub fn pick_profile_picture() -> Result<(), String> {
    Err("Choosing a profile picture is only available on iPhone.".to_owned())
}

#[cfg(not(target_os = "ios"))]
pub fn remove_profile_picture() {}

#[cfg(not(target_os = "ios"))]
pub fn take_profile_picture_changed() -> bool {
    false
}

#[cfg(not(target_os = "ios"))]
pub fn show_native_library(_visible: bool, _dark: bool) {}

/// No native switches off iOS: the egui switch is used.
#[cfg(not(target_os = "ios"))]
pub fn set_glass_switches(_switches: &[GlassSwitch], _dark: bool) {}

/// `(switch id, new value)` pairs from native switches.
#[cfg(not(target_os = "ios"))]
pub fn take_glass_switch_changes() -> Vec<(u32, bool)> {
    Vec::new()
}

/// Only iOS can hand over its system font.
#[cfg(not(target_os = "ios"))]
pub fn system_font() -> Option<Vec<u8>> {
    None
}

/// Only iOS draws SF Symbols. Android draws the same names itself (see [`symbols`]); the host
/// build keeps none, so its tests see a screen without icons.
#[cfg(not(target_os = "ios"))]
pub fn render_symbol(
    name: &str,
    point_size: f32,
    weight: u8,
    scale: f32,
) -> Option<SymbolBitmap> {
    if cfg!(target_os = "android") {
        symbols::render(name, point_size, weight, scale)
    } else {
        None
    }
}

/// No native glass off iOS.
#[cfg(not(target_os = "ios"))]
pub fn set_glass_refraction(_percent: u8) {}

/// No edge-swipe gesture off iOS (Android has the system back gesture).
#[cfg(not(target_os = "ios"))]
pub fn set_swipe_back_enabled(_enabled: bool) {}

#[cfg(not(target_os = "ios"))]
pub fn take_swipe_back_events() -> Vec<SwipeBackEvent> {
    Vec::new()
}

/// No native Settings slide off iOS.
#[cfg(not(target_os = "ios"))]
pub fn native_push_progress() -> f32 {
    0.0
}

#[cfg(not(target_os = "ios"))]
pub fn set_glass_segments(_segments: &[GlassSegments], _accent: [u8; 4], _dark: bool) {}

/// `(control id, picked index)` pairs from native segmented controls.
#[cfg(not(target_os = "ios"))]
pub fn take_glass_segment_picks() -> Vec<(u32, usize)> {
    Vec::new()
}

/// No native glass off iOS: the egui buttons are used.
#[cfg(not(target_os = "ios"))]
pub fn set_glass_buttons(_buttons: &[GlassButton], _dark: bool) {}

#[cfg(not(target_os = "ios"))]
pub fn take_glass_taps() -> Vec<u32> {
    Vec::new()
}

/// No native bar off iOS: the egui navigation is used.
#[cfg(not(target_os = "ios"))]
pub fn set_native_nav(_state: Option<NativeNav>) {}

/// Colours of the app's current theme, as 0xRRGGBB, for the native Settings screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NativeSettingsStyle {
    pub dark: bool,
    pub primary: u32,
    pub background: u32,
    pub surface: u32,
    pub text: u32,
    pub muted: u32,
    pub divider: u32,
}

/// No native Settings screen off iOS: the egui one is used.
#[cfg(not(target_os = "ios"))]
pub fn open_native_settings(_json: &str) {}

#[cfg(not(target_os = "ios"))]
pub fn update_native_settings(_json: &str) {}

#[cfg(not(target_os = "ios"))]
pub fn close_native_settings() {}

/// The app's pop-up sheets are drawn by the app itself off iOS.
#[cfg(not(target_os = "ios"))]
pub fn open_native_sheet(_json: &str) {}

#[cfg(not(target_os = "ios"))]
pub fn update_native_sheet(_json: &str) {}

#[cfg(not(target_os = "ios"))]
pub fn close_native_sheet() {}

/// Slide the native Settings screens away to the page they were opened from, as tapping the
/// current tab does in any iPhone app. False when there is no native stack to slide (or it is
/// in the middle of a transition): the caller then switches pages the plain way.
#[cfg(not(target_os = "ios"))]
pub fn pop_native_settings() -> bool {
    false
}

#[cfg(not(target_os = "ios"))]
pub fn set_native_settings_preview(_bytes: &[u8], _key: u64) {}

#[cfg(not(target_os = "ios"))]
pub fn set_native_settings_style(_style: NativeSettingsStyle) {}

#[cfg(not(target_os = "ios"))]
pub fn take_native_settings_events() -> Vec<(String, String)> {
    Vec::new()
}

/// Nothing to synchronise off iOS.
#[cfg(not(target_os = "ios"))]
pub fn set_sync_present(_on: bool) {}

#[cfg(not(target_os = "ios"))]
pub fn take_native_nav_tap() -> Option<usize> {
    None
}

/// Mobile platforms can refresh a session in a hidden WebView.
pub const SUPPORTS_BACKGROUND_REFRESH: bool = cfg!(any(target_os = "android", target_os = "ios"));

#[cfg(target_os = "android")]
pub mod android;
#[cfg(target_os = "ios")]
pub mod ios;
#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub mod host;

#[cfg(target_os = "android")]
pub use android::{
    app_version_code, cache_dir, can_install_packages, cancel_background_refresh,
    clear_apprewrite_auth_cookies, clear_sso_callback, clear_web_session, copy_to_clipboard,
    export_identity_cookies, ime_inset, init, install_apk,
    open_install_permission_settings, open_sso, open_sso_auto, open_url, pick_splash_gif,
    reset_splash_gif, restore_apprewrite_auth_cookies, restore_identity_cookies,
    set_system_bars_dark, start_web_session_probe, stored_web_session_probe,
    system_animations_enabled, system_dark_mode, take_back_pressed, take_resumed,
    take_splash_gif_changed, take_sso_callback, take_sso_cancelled, take_web_session,
    window_insets,
};
#[cfg(target_os = "ios")]
pub use ios::{
    app_version_code, cache_dir, can_install_packages, cancel_background_refresh,
    clear_apprewrite_auth_cookies, clear_sso_callback, clear_web_session, copy_to_clipboard,
    export_identity_cookies, ime_inset, init, install_apk,
    open_install_permission_settings, open_sso, open_sso_auto, open_url, pick_splash_gif,
    reset_splash_gif, restore_apprewrite_auth_cookies, restore_identity_cookies,
    set_system_bars_dark, start_web_session_probe, stored_web_session_probe,
    system_animations_enabled, system_dark_mode, take_back_pressed, take_resumed,
    take_splash_gif_changed, take_sso_callback, take_sso_cancelled, take_web_session,
    window_insets,
};
#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub use host::{
    app_version_code, cache_dir, can_install_packages, cancel_background_refresh,
    clear_apprewrite_auth_cookies, clear_sso_callback, clear_web_session, copy_to_clipboard,
    export_identity_cookies, ime_inset, install_apk, open_install_permission_settings,
    open_sso, open_sso_auto, open_url, pick_splash_gif, reset_splash_gif,
    restore_apprewrite_auth_cookies, restore_identity_cookies, set_stored_web_session,
    set_system_bars_dark, start_web_session_probe, stored_web_session_probe, system_dark_mode,
    take_back_pressed, take_identity_restores, take_resumed, take_splash_gif_changed,
    take_sso_callback, take_sso_cancelled, take_web_session, window_insets,
};

#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub fn system_animations_enabled() -> bool {
    true
}

/// Convenience wrapper for callers that only need a usable session.
pub fn stored_web_session() -> Option<WebSession> {
    stored_web_session_probe().session()
}

/// Replace the pending IPL lesson alarms with `reminders`. Android/iOS cancel the
/// previous alarms/notifications before installing the new plan, so a refresh,
/// shortened schedule or empty reply cannot leave a duplicate or stale reminder.
#[cfg(target_os = "android")]
pub fn sync_ipl_reminders(reminders: &[PlannedReminder]) -> Result<(), String> {
    android::sync_ipl_reminders(reminders)
}

#[cfg(target_os = "ios")]
pub fn sync_ipl_reminders(reminders: &[PlannedReminder]) -> Result<(), String> {
    ios::sync_ipl_reminders(reminders)
}

#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub fn sync_ipl_reminders(_reminders: &[PlannedReminder]) -> Result<(), String> {
    Ok(())
}

/// Replace the pending Brightspace deadline reminders with `reminders` (an empty list removes
/// them all). iOS only; elsewhere nothing is scheduled.
#[cfg(target_os = "ios")]
pub fn sync_deadline_reminders(reminders: &[PlannedReminder]) -> Result<(), String> {
    ios::sync_deadline_reminders(reminders)
}

#[cfg(not(target_os = "ios"))]
pub fn sync_deadline_reminders(_reminders: &[PlannedReminder]) -> Result<(), String> {
    Ok(())
}

/// Cancel every IPL lesson alarm. Called on sign-out and before a new live
/// session so one student's schedule is never shown to another.
#[cfg(target_os = "android")]
pub fn clear_ipl_reminders() -> Result<(), String> {
    android::clear_ipl_reminders()
}

#[cfg(target_os = "ios")]
pub fn clear_ipl_reminders() -> Result<(), String> {
    ios::clear_ipl_reminders()
}

#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub fn clear_ipl_reminders() -> Result<(), String> {
    Ok(())
}

/// Ask for notification runtime permission once per install.
#[cfg(target_os = "android")]
pub fn request_notification_permission() -> Result<(), String> {
    android::request_notification_permission()
}

#[cfg(target_os = "ios")]
pub fn request_notification_permission() -> Result<(), String> {
    ios::request_notification_permission()
}

#[cfg(all(not(target_os = "android"), not(target_os = "ios")))]
pub fn request_notification_permission() -> Result<(), String> {
    Ok(())
}

/// System-bar and display-cutout insets in **device pixels**, one value per
/// side. Android reads them from the live window, the host shim reports zero,
/// and egui consumes them after conversion to points.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Insets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Insets {
    pub const ZERO: Self = Self {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    /// Convert device pixels to whole egui points. Rounding up keeps content
    /// out of the system bars even when the conversion leaves a fraction of a
    /// point; negative/unusable values collapse to zero. `Margin` stores `i8`
    /// points, so the result saturates at that limit.
    pub fn to_points(self, pixels_per_point: f32) -> egui::Margin {
        if !pixels_per_point.is_finite() || pixels_per_point <= 0.0 {
            return egui::Margin::ZERO;
        }
        let point = |px: i32| -> i8 {
            if px <= 0 {
                return 0;
            }
            (px as f32 / pixels_per_point)
                .ceil()
                .clamp(0.0, i8::MAX as f32) as i8
        };
        egui::Margin {
            left: point(self.left),
            right: point(self.right),
            top: point(self.top),
            bottom: point(self.bottom),
        }
    }
}

/// A stable, non-identifying device label used in local settings only.
pub fn device_label() -> &'static str {
    if cfg!(target_os = "android") {
        "android-native-activity"
    } else if cfg!(target_os = "ios") {
        "ios-uikit"
    } else {
        "linux-desktop"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insets_convert_pixels_to_points_rounding_up() {
        // Device evidence: 1216x2688 at 3.25 ppp, status bar inset 107 px.
        let margin = Insets {
            left: 0,
            top: 107,
            right: 0,
            bottom: 0,
        }
        .to_points(3.25);
        assert_eq!(margin.top, 33);
        assert_eq!(margin.left, 0);
        assert_eq!(margin.right, 0);
        assert_eq!(margin.bottom, 0);
    }

    #[test]
    fn insets_apply_every_side_and_clamp() {
        let margin = Insets {
            left: 1,
            top: 33,
            right: 65,
            bottom: 98,
        }
        .to_points(3.25);
        assert_eq!(
            margin,
            egui::Margin {
                left: 1,
                top: 11,
                right: 20,
                bottom: 31,
            }
        );
        // egui::Margin stores i8 points; a huge pixel inset saturates.
        assert_eq!(
            Insets {
                top: 10_000,
                ..Insets::ZERO
            }
            .to_points(1.0)
            .top,
            i8::MAX
        );
    }

    #[test]
    fn zero_and_invalid_inputs_are_safe() {
        assert_eq!(Insets::ZERO.to_points(3.25), egui::Margin::ZERO);
        assert_eq!(Insets::ZERO.to_points(0.0), egui::Margin::ZERO);
        assert_eq!(Insets::ZERO.to_points(f32::NAN), egui::Margin::ZERO);
        let negative = Insets {
            left: -12,
            top: -8,
            right: -4,
            bottom: -1,
        };
        assert_eq!(negative.to_points(3.25), egui::Margin::ZERO);
    }
}

#[cfg(test)]
mod scan_request_tests {
    use super::*;

    #[test]
    fn a_widget_scan_request_is_taken_exactly_once() {
        let _ = take_scan_request();
        request_scan();
        assert!(take_scan_request());
        assert!(!take_scan_request());
    }

    #[test]
    fn a_page_request_is_taken_exactly_once() {
        let _ = take_destination();
        request_destination("gpa");
        assert_eq!(take_destination(), Some("gpa"));
        assert_eq!(take_destination(), None);
    }

    #[test]
    fn a_barcode_request_is_taken_exactly_once_and_is_not_a_scan_request() {
        let _ = take_barcode_request();
        let _ = take_scan_request();
        request_barcode();
        assert!(!take_scan_request(), "the two requests are separate");
        assert!(take_barcode_request());
        assert!(!take_barcode_request());
    }
}
