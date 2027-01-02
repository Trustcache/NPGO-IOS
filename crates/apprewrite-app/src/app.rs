//! Application shell: routing, header, navigation and the frame loop.

use std::path::PathBuf;
use std::time::Duration;

use egui::{Align, Layout, Vec2};

use crate::{color_themes, screens, updater, widgets};

/// Seconds between a frame and the settle frame that follows it.
const SETTLE_AFTER: f64 = 0.25;
use apprewrite_api::Barcode;
use apprewrite_api::model::ThemeChoice;
use apprewrite_platform::{Insets, window_insets};
use apprewrite_service::state::AppState;
use apprewrite_theme::{self as theme, ThemePreference};
use apprewrite_ui_contract::{OverrideRegistry, UiContext};

/// Native (Liquid Glass) bottom bar geometry, in points.
const NATIVE_NAV_HEIGHT: f32 = 64.0;
/// The tab bar never gets wider than this (landscape), so it looks as it does in portrait.
const NATIVE_NAV_MAX_WIDTH: f32 = 520.0;
/// Gap above the bar before scrolled content may rest (so the last row clears it).
const NATIVE_NAV_CONTENT_GAP: f32 = 16.0;
/// An iPad held sideways: a sidebar takes the place of the bottom bar and the main pages use two
/// columns. No iPhone is this tall in landscape.
const PAD_LANDSCAPE_MIN: Vec2 = Vec2::new(900.0, 600.0);
/// The iPad sidebar (its width is also `GlassRail.width`): size, and its gap from the edge.
const RAIL_WIDTH: f32 = 84.0;
const RAIL_HEIGHT: f32 = 362.0;
const RAIL_EDGE: f32 = 12.0;
/// The widest the two columns get.
const PAD_COLUMN_WIDTH: f32 = 1120.0;

fn is_pad_landscape(size: Vec2) -> bool {
    size.x >= PAD_LANDSCAPE_MIN.x && size.y >= PAD_LANDSCAPE_MIN.y && size.x > size.y
}

/// The native navigation (bottom bar, or sidebar when `rect` is tall) for this frame.
fn native_nav_at(
    rect: egui::Rect,
    selected: Option<usize>,
    clip_y: f32,
    unread: usize,
) -> apprewrite_platform::NativeNav {
    let accent = theme::accent();
    let muted = theme::muted();
    apprewrite_platform::NativeNav {
        x: rect.left(),
        y: rect.top(),
        width: rect.width(),
        height: rect.height(),
        selected,
        clip_y,
        unread,
        accent: [accent.r(), accent.g(), accent.b(), accent.a()],
        muted: [muted.r(), muted.g(), muted.b(), muted.a()],
        dark: theme::is_dark(),
    }
}

/// How wide the column of `screen` may be. Only the pages laid out in two columns on a sideways
/// iPad go past the usual reading width.
fn column_width(screen: &apprewrite_api::Screen, pad: bool) -> f32 {
    use apprewrite_api::Screen;
    let two_columns = matches!(
        screen,
        Screen::Home | Screen::Timetable | Screen::Modules | Screen::More
    );
    if pad && two_columns {
        PAD_COLUMN_WIDTH
    } else {
        theme::MAX_CONTENT_WIDTH
    }
}

/// App-owned mapping from the persisted API choice onto the theme boundary.
fn theme_preference(choice: ThemeChoice) -> ThemePreference {
    match choice {
        ThemeChoice::System => ThemePreference::System,
        ThemeChoice::Light => ThemePreference::Light,
        ThemeChoice::Dark => ThemePreference::Dark,
    }
}

enum PromptAction {
    None,
    Update(updater::UpdateInfo),
    OpenSettings,
    RetryInstall,
    Retry,
    Close,
}

#[cfg(feature = "custom-ui")]
fn override_registry() -> OverrideRegistry {
    let mut registry = OverrideRegistry::new();
    apprewrite_ui_custom::register(&mut registry);
    registry
}

#[cfg(not(feature = "custom-ui"))]
fn override_registry() -> OverrideRegistry {
    OverrideRegistry::new()
}

pub struct NpgoApp {
    state: AppState,
    /// Screen-body overrides, in deterministic registration order; empty unless
    /// the `custom-ui` feature registered an implementation at startup.
    overrides: OverrideRegistry,
    styled: bool,
    /// Effective theme last applied. Tracked (not just the preference) so an
    /// OS light/dark switch reapplies while `System` is active.
    applied_theme: Option<egui::Theme>,
    /// Host-supplied custom palette; wins over the named theme in Settings.
    /// `applied_custom` holds the values last applied.
    host_palette: Option<theme::CustomPalette>,
    applied_custom: theme::CustomPalette,
    applied_palette: u64,
    /// Insets are re-read from the platform every frame; only the derived
    /// point margin is cached, keyed by the raw pixel values and ppp.
    last_insets: Insets,
    last_ppp: f32,
    safe_area: egui::Margin,
    /// This frame is an iPad held sideways (see `is_pad_landscape`).
    pad_landscape: bool,
    /// Bar icon appearance last accepted by the platform; `None` retries.
    system_bars_dark: Option<bool>,
    barcode: widgets::BarcodeCache,
    barcode_source: Option<Barcode>,
    /// Pull-to-refresh gesture over the current screen's scroll body.
    pull: widgets::PullRefresh,
    scroll_at_top: bool,
    /// Screen the scroll/pull state belongs to, so a route change starts fresh.
    scroll_screen: Option<apprewrite_api::Screen>,
    /// In-app update check. The daily check runs once per process; a manual
    /// request from Settings always runs.
    updater: updater::Updater,
    update_modal_open: bool,
    update_checked_this_run: bool,
    /// Bottom space the scroll body leaves free for the native bar (0 = egui nav).
    nav_clearance: f32,
    /// iOS-style page transitions and the interactive edge-swipe back.
    motion: PageMotion,
    /// Last haptics preference sent to the platform.
    haptics_sent: Option<bool>,
    /// Last haptic strength sent to the platform.
    haptic_strength_sent: Option<u8>,
    ui_prefs_sent: Option<(u16, u8, u8)>,
    /// Last Face ID lock preference sent to the platform.
    face_id_sent: Option<bool>,
    /// When the extra "settle" frame after the last real one is due (see `settle_frame`).
    settle_at: Option<f64>,
    /// The background read of the academic calendar has been started.
    calendar_started: bool,
    /// The native iPhone Settings and Themes screens (iOS only).
    native_settings: crate::native_settings::NativeSettings,
    native_sheets: crate::native_sheets::NativeSheets,
    /// The widgets' data last handed to the platform, and when it was last compared.
    widget_sent: String,
    widget_checked: Option<std::time::Instant>,
    /// A widget's Scan button was tapped and the scanner opens once the session is live.
    scan_wanted_since: Option<std::time::Instant>,
    /// When the Action Button asked for the student barcode and the app has not yet shown it
    /// (not signed in yet).
    barcode_wanted_since: Option<std::time::Instant>,
    /// Bumped to bring the More page back to its top, where the barcode is.
    more_scroll_epoch: u32,
    /// The class countdown last handed to the system, and when the classes were last looked at.
    countdown_sent: Option<String>,
    /// The deadline reminders last handed to the platform (as JSON), and when they were last checked.
    deadline_reminders_sent: Option<String>,
    deadline_reminders_checked: Option<std::time::Instant>,
    countdown_checked: Option<std::time::Instant>,
    /// The last "leave by" request sent to Swift, and when.
    leave_by_sent: Option<(String, std::time::Instant)>,
    leave_by_checked: Option<std::time::Instant>,
    /// When a "leave by" notification asked for Home and the app has not yet gone there.
    home_wanted_since: Option<std::time::Instant>,
    /// A page a Siri shortcut asked for, and since when (kept until the student is signed in).
    destination_wanted: Option<(&'static str, std::time::Instant)>,
    /// A module tapped in iPhone search, held until the module list has it.
    module_wanted: Option<(String, std::time::Instant, bool)>,
}

/// What kind of change brought the current screen in. Switching between the tab-bar pages
/// has no motion at all: the page simply appears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MotionKind {
    /// Opened from a page: slides in from the right.
    Push,
    /// Went back by a button: the earlier screen eases in from the left.
    Pop,
    /// The notifications popup: rises from the bottom like a sheet.
    Sheet,
}

/// A finished or cancelled edge swipe finding its resting place.
#[derive(Debug, Clone, Copy)]
struct Settle {
    from: f32,
    to: f32,
    started: f64,
    duration: f64,
    commit: bool,
}

#[derive(Debug, Default)]
struct PageMotion {
    seen: Option<(apprewrite_api::Screen, usize)>,
    kind: Option<MotionKind>,
    started: f64,
    /// Finger progress (fraction of the width) while an edge swipe is in progress.
    drag: Option<f32>,
    /// The finger's speed (fraction of the width per second) and when the newest edge-swipe
    /// event arrived: between events the page keeps moving at that speed, so a frame that
    /// lands between two touch samples is not a repeat of the one before it.
    drag_velocity: f32,
    drag_stamp: f64,
    /// The clock every transition runs on: real time, except that one frame can only advance it
    /// by `MAX_MOTION_STEP`. A page's first frame is its most expensive (text layout, new
    /// controls); on the real clock that one slow frame ate the start of the animation and the
    /// page lurched ahead.
    clock: f64,
    last_real: Option<f64>,
    settle: Option<Settle>,
    /// Last state sent to the native edge-swipe recogniser.
    swipe_armed: Option<bool>,
    /// Points the notifications sheet has been pulled down by a finger.
    sheet_drag: Option<f32>,
    /// The sheet finding its resting place (or leaving) after a pull.
    sheet_settle: Option<Settle>,
}

/// The most one frame may advance a page transition (about two frames at 60 Hz).
const MAX_MOTION_STEP: f64 = 1.0 / 30.0;
const PUSH_SECONDS: f64 = 0.38;
const POP_SECONDS: f64 = 0.34;
const SHEET_SECONDS: f64 = 0.46;

/// Distance the notifications sheet travels to go from fully on-screen to fully off it.
fn sheet_reach(ctx: &egui::Context, page: egui::Vec2) -> f32 {
    ctx.viewport_rect().height().max(page.y).max(1.0)
}

fn ease_out(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

impl NpgoApp {
    pub fn new(android_data_dir: Option<PathBuf>) -> Self {
        // San Francisco, where the platform can hand it over (iOS); must precede the first frame.
        if let Some(bytes) = apprewrite_platform::system_font() {
            theme::set_system_font(bytes);
        }
        Self {
            state: AppState::new(android_data_dir),
            overrides: override_registry(),
            styled: false,
            applied_theme: None,
            host_palette: None,
            applied_custom: theme::CustomPalette::default(),
            applied_palette: 0,
            last_insets: Insets::ZERO,
            last_ppp: 0.0,
            safe_area: egui::Margin::ZERO,
            pad_landscape: false,
            system_bars_dark: None,
            barcode: widgets::BarcodeCache::default(),
            barcode_source: None,
            pull: widgets::PullRefresh::default(),
            scroll_at_top: true,
            scroll_screen: None,
            updater: updater::Updater::default(),
            update_modal_open: false,
            update_checked_this_run: false,
            nav_clearance: 0.0,
            motion: PageMotion::default(),
            haptics_sent: None,
            haptic_strength_sent: None,
            ui_prefs_sent: None,
            face_id_sent: None,
            settle_at: None,
            calendar_started: false,
            native_settings: crate::native_settings::NativeSettings::default(),
            native_sheets: crate::native_sheets::NativeSheets::default(),
            widget_sent: String::new(),
            widget_checked: None,
            scan_wanted_since: None,
            barcode_wanted_since: None,
            more_scroll_epoch: 0,
            countdown_sent: None,
            deadline_reminders_sent: None,
            deadline_reminders_checked: None,
            countdown_checked: None,
            leave_by_sent: None,
            leave_by_checked: None,
            home_wanted_since: None,
            destination_wanted: None,
            module_wanted: None,
        }
    }

    /// Keep the Brightspace deadline reminders in step with the deadlines and the switches in
    /// Settings → Notifications. The deadlines are read here too (not only when a page that shows
    /// them is open), so the reminders and the widget are right after the app is merely launched.
    fn deadline_reminders(&mut self, ctx: &egui::Context) {
        use std::time::Duration;
        if !cfg!(target_os = "ios") {
            return;
        }
        crate::deadlines::tick(ctx, self.state.deadlines_url());
        let looked = self.deadline_reminders_checked.is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        if looked {
            return;
        }
        self.deadline_reminders_checked = Some(std::time::Instant::now());
        let snapshot = crate::deadlines::snapshot();
        // A link whose saved copy is not loaded yet: wait, so nothing is cleared for a moment.
        if snapshot.has_link && snapshot.fetched_at == 0 && snapshot.error.is_none() {
            return;
        }
        let items = if snapshot.has_link { snapshot.items.as_slice() } else { &[] };
        let now_ms = chrono::Utc::now().timestamp_millis();
        let planned = crate::deadline_reminders::plan(items, self.state.notification_prefs(), now_ms);
        let json = apprewrite_platform::payload_json(&planned);
        if self.deadline_reminders_sent.as_deref() == Some(json.as_str()) {
            return;
        }
        if apprewrite_platform::sync_deadline_reminders(&planned).is_ok() && !planned.is_empty() {
            let _ = apprewrite_platform::request_notification_permission();
        }
        self.deadline_reminders_sent = Some(json);
    }

    /// The Lock Screen / Dynamic Island countdown for the 4:59 after a class starts, the time
    /// there is to scan in. It is looked at once a second while it runs, and the app is woken for
    /// the moment a class starts. It is dropped as soon as the class is marked (the QR was
    /// scanned) or the window closes.
    fn class_countdown(&mut self, ctx: &egui::Context) {
        use std::time::Duration;
        // Only iOS draws it; the check costs a copy of the week's classes, so off iOS (and with
        // nobody signed in) it is skipped altogether.
        if !cfg!(target_os = "ios") {
            return;
        }
        let looked = self.countdown_checked.is_some_and(|at| at.elapsed() < Duration::from_millis(900));
        if looked {
            return;
        }
        self.countdown_checked = Some(std::time::Instant::now());
        let now = chrono::Local::now();
        // Off in Settings → Notifications: no classes, so no countdown (and a running one ends).
        let wanted = self.state.is_logged_in() && self.state.notification_prefs().scan_countdown;
        let classes = if wanted { screens::held_classes(&self.state) } else { Vec::new() };
        let state = &self.state;
        let marked = |class: &apprewrite_api::model::UiClass| state.home_mark(class).is_some();
        let due = crate::class_countdown::due(&classes, now, marked);
        let json = due.as_ref().map(crate::class_countdown::Countdown::to_json).unwrap_or_default();
        // The first look always tells Swift, so a countdown left over from a run that was
        // killed is ended rather than lingering.
        if self.countdown_sent.as_deref() != Some(json.as_str()) {
            apprewrite_platform::set_class_countdown(&json);
            self.countdown_sent = Some(json);
        }
        let wake = if let Some(open) = &due {
            // Swift counts the seconds itself; this only has to notice the window closing.
            Some(Duration::from_secs((open.deadline - now.timestamp()).clamp(1, 5) as u64))
        } else {
            crate::class_countdown::seconds_until_window(&classes, now, marked)
                // Look again a little early, never less than a second and never later than five
                // minutes from now (a clock change or a long sleep must not strand the check).
                .map(|wait| Duration::from_secs(wait.clamp(1, 300) as u64))
        };
        if let Some(wake) = wake {
            ctx.request_repaint_after(wake);
        }
    }

    /// Tell Swift which classes to work out a "leave by" notification for. It is sent when the
    /// classes (or the settings) change, and again every five minutes the app is open so the
    /// journey times (traffic, the next bus) and where the phone is are looked at afresh.
    fn leave_by(&mut self, ctx: &egui::Context) {
        use std::time::Duration;
        if !cfg!(target_os = "ios") {
            return;
        }
        // The classes of the week are copied to look at them, so this is not done every frame.
        if self.leave_by_checked.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
            return;
        }
        self.leave_by_checked = Some(std::time::Instant::now());
        let enabled = self.state.is_logged_in() && self.state.leave_by_enabled();
        if enabled {
            ctx.request_repaint_after(Duration::from_secs(30));
        }
        let legs = if enabled {
            crate::leave_by::legs(&screens::held_classes(&self.state), chrono::Local::now())
        } else {
            Vec::new()
        };
        let json = crate::leave_by::payload(
            enabled,
            self.state.leave_by_extra_min(),
            self.state.map_default_mode(),
            &legs,
        );
        let stale = self
            .leave_by_sent
            .as_ref()
            .is_none_or(|(sent, at)| *sent != json || at.elapsed() > Duration::from_secs(5 * 60));
        if stale {
            apprewrite_platform::plan_leave_by(&json);
            self.leave_by_sent = Some((json, std::time::Instant::now()));
        }
    }

    /// Keep the widgets' data current and open the scanner when a widget asked for it.
    fn widgets_and_deep_links(&mut self) {
        if apprewrite_platform::take_scan_request() {
            self.scan_wanted_since = Some(std::time::Instant::now());
        }
        if let Some(since) = self.scan_wanted_since {
            if self.state.is_logged_in() {
                self.scan_wanted_since = None;
                self.state.start_attendance_scan();
            } else if since.elapsed() > std::time::Duration::from_secs(20) {
                self.scan_wanted_since = None;
            }
        }
        // A "leave by" notification was tapped: Home, where its countdown card is.
        if apprewrite_platform::take_home_request() {
            self.home_wanted_since = Some(std::time::Instant::now());
        }
        if let Some(since) = self.home_wanted_since {
            if self.state.is_logged_in() {
                self.home_wanted_since = None;
                self.state.switch_tab(apprewrite_api::Screen::Home);
            } else if since.elapsed() > std::time::Duration::from_secs(20) {
                self.home_wanted_since = None;
            }
        }
        // A Siri shortcut that opens the Deadlines tab or the GPA calculator.
        if let Some(name) = apprewrite_platform::take_destination() {
            self.destination_wanted = Some((name, std::time::Instant::now()));
        }
        if let Some((name, since)) = self.destination_wanted {
            if self.state.is_logged_in() {
                self.destination_wanted = None;
                match name {
                    "deadlines" => {
                        self.state.switch_tab(apprewrite_api::Screen::Timetable);
                        self.state.show_timetable_deadlines();
                    }
                    "gpa" => {
                        self.state.switch_tab(apprewrite_api::Screen::More);
                        self.state.navigate(apprewrite_api::Screen::Gpa);
                    }
                    _ => {}
                }
            } else if since.elapsed() > std::time::Duration::from_secs(20) {
                self.destination_wanted = None;
            }
        }
        // A module tapped in iPhone search: the Modules tab, which reads the list if it has
        // not yet, then that module's page. Going somewhere else in the meantime cancels it.
        if let Some(id) = apprewrite_platform::take_module_request() {
            self.module_wanted = Some((id, std::time::Instant::now(), false));
        }
        if let Some((id, since, shown)) = self.module_wanted.take() {
            let waiting = since.elapsed() <= std::time::Duration::from_secs(20);
            let moved_on = shown && *self.state.screen() != apprewrite_api::Screen::Modules;
            if self.state.is_logged_in() && !moved_on {
                if !shown {
                    self.state.switch_tab(apprewrite_api::Screen::Modules);
                }
                if self.state.view().modules.iter().any(|module| module.id == id) {
                    self.state.navigate(apprewrite_api::Screen::ModuleClasses(id));
                } else if waiting {
                    self.module_wanted = Some((id, since, true));
                }
            } else if waiting && !moved_on {
                self.module_wanted = Some((id, since, shown));
            }
        }
        // The Action Button's "Show Student Barcode": Home, with the student barcode popped out
        // over it (the same popup the name at the top of Home opens).
        if apprewrite_platform::take_barcode_request() {
            self.barcode_wanted_since = Some(std::time::Instant::now());
        }
        if let Some(since) = self.barcode_wanted_since {
            if self.state.is_logged_in() {
                self.barcode_wanted_since = None;
                self.state.switch_tab(apprewrite_api::Screen::Home);
                self.barcode.popout = true;
            } else if since.elapsed() > std::time::Duration::from_secs(20) {
                self.barcode_wanted_since = None;
            }
        }
        // The barcode is only forced on while the More page is the page.
        if self.barcode.popout && *self.state.screen() != apprewrite_api::Screen::Home {
            self.barcode.popout = false;
        }
        if self.barcode.spotlight && *self.state.screen() != apprewrite_api::Screen::More {
            self.barcode.spotlight = false;
        }
        if !cfg!(target_os = "ios") {
            return;
        }
        let due = self
            .widget_checked
            .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(4));
        // While a remembered account is still being signed back in, "signed out" is not news:
        // publishing it would blank the widgets, Siri and iPhone search for a moment (or until
        // the next open, if the app is closed just then). Signing out clears the memory, so a
        // real sign-out is still published.
        let signing_in = !self.state.is_logged_in() && self.state.remembers_sign_in();
        if due && !signing_in {
            self.widget_checked = Some(std::time::Instant::now());
            let json = crate::widget_snapshot::build(&self.state, chrono::Local::now().date_naive());
            if json != self.widget_sent {
                apprewrite_platform::publish_widget_snapshot(&json);
                self.widget_sent = json;
            }
        }
    }

    /// Advance the page transition and the edge-swipe gesture. Returns the page's horizontal
    /// offset in points and its opacity for this frame.
    fn drive_page_motion(
        &mut self,
        ctx: &egui::Context,
        size: egui::Vec2,
        sheet_grab_bottom: Option<f32>,
    ) -> (egui::Vec2, f32) {
        let real = ctx.input(|input| input.time);
        let step = self.motion.last_real.map_or(0.0, |last| (real - last).clamp(0.0, MAX_MOTION_STEP));
        self.motion.last_real = Some(real);
        self.motion.clock += step;
        let now = self.motion.clock;
        let width = size.x.max(1.0);
        // How far the notifications sheet has to travel to be completely off the screen. The
        // page's own height falls short (the sheet sits below the status bar), which left a
        // strip of it showing at the bottom that then popped away at the end of the animation.
        let reach = sheet_reach(ctx, size);
        self.drive_sheet_pull(ctx, size, sheet_grab_bottom, now);

        for event in apprewrite_platform::take_swipe_back_events() {
            match event.phase {
                apprewrite_platform::SwipePhase::Began => {
                    self.motion.settle = None;
                    self.motion.kind = None;
                    self.motion.drag = Some(0.0);
                    self.motion.drag_velocity = 0.0;
                    self.motion.drag_stamp = now;
                }
                apprewrite_platform::SwipePhase::Moved => {
                    if self.motion.drag.is_some() {
                        self.motion.drag = Some(event.progress);
                        self.motion.drag_velocity = event.velocity;
                        self.motion.drag_stamp = now;
                    }
                }
                apprewrite_platform::SwipePhase::Committed => {
                    if self.motion.drag.take().is_some() {
                        let from = event.progress;
                        self.motion.settle = Some(Settle {
                            from,
                            to: 1.0,
                            started: now,
                            duration: (0.34 * f64::from(1.0 - from)).clamp(0.14, 0.34),
                            commit: true,
                        });
                    }
                }
                apprewrite_platform::SwipePhase::Cancelled => {
                    if let Some(from) = self.motion.drag.take() {
                        self.motion.settle = Some(Settle {
                            from,
                            to: 0.0,
                            started: now,
                            duration: (0.3 * f64::from(from)).clamp(0.1, 0.3),
                            commit: false,
                        });
                    }
                }
            }
        }

        // A swipe whose end never arrived (UIKit ended the gesture some other way) must not
        // leave the page held at the finger forever.
        if self.motion.drag.is_some() && now - self.motion.drag_stamp > 4.0 {
            self.motion.drag = None;
        }

        let mut offset = 0.0_f32;
        let mut offset_y = 0.0_f32;
        let mut opacity = 1.0_f32;
        let mut animating = false;

        if let Some(progress) = self.motion.drag {
            let ahead = (now - self.motion.drag_stamp).clamp(0.0, 1.0 / 30.0) as f32;
            offset = (progress + self.motion.drag_velocity.clamp(-4.0, 4.0) * ahead).clamp(0.0, 1.0) * width;
            animating = true;
        } else if let Some(settle) = self.motion.settle {
            let t = ((now - settle.started) / settle.duration).clamp(0.0, 1.0);
            let eased = ease_out(t) as f32;
            let progress = settle.from + (settle.to - settle.from) * eased;
            if t >= 1.0 {
                self.motion.settle = None;
                if settle.commit {
                    self.state.handle_back();
                    // The screen the swipe revealed appears in place; no entrance of its own.
                    self.motion.seen = Some((self.state.screen().clone(), self.state.history().len()));
                    self.motion.kind = None;
                }
            } else {
                offset = progress * width;
                animating = true;
            }
        }

        // Pulling the notifications sheet down moves it with the finger.
        if let Some(pull) = self.motion.sheet_drag {
            offset_y = pull.clamp(0.0, reach);
            animating = true;
        } else if let Some(settle) = self.motion.sheet_settle {
            let t = ((now - settle.started) / settle.duration).clamp(0.0, 1.0);
            let eased = ease_out(t) as f32;
            offset_y = (settle.from + (settle.to - settle.from) * eased).clamp(0.0, reach);
            animating = true;
        }

        // A change of screen that did not come from the swipe starts its own transition.
        let screen = self.state.screen().clone();
        let depth = self.state.history().len();
        if let Some((seen_screen, seen_depth)) = &self.motion.seen
            && *seen_screen != screen
            && self.motion.drag.is_none()
            && self.motion.settle.is_none()
        {
            let from_top = widgets::is_top_level(seen_screen);
            let to_top = widgets::is_top_level(&screen);
            self.motion.kind = if from_top && to_top {
                // Tab-bar pages are peers: no motion.
                None
            } else if crate::native_settings::is_native_screen(&screen)
                || crate::native_settings::is_native_screen(seen_screen)
            {
                // UIKit slides its own Settings screens in and out.
                None
            } else if screen == apprewrite_api::Screen::Notifications && depth > *seen_depth {
                Some(MotionKind::Sheet)
            } else if *seen_screen == apprewrite_api::Screen::Notifications {
                None
            } else if depth > *seen_depth {
                Some(MotionKind::Push)
            } else if depth < *seen_depth {
                Some(MotionKind::Pop)
            } else {
                None
            };
            self.motion.started = now;
        }
        self.motion.seen = Some((screen, depth));

        if !animating && let Some(kind) = self.motion.kind {
            let seconds = match kind {
                MotionKind::Push => PUSH_SECONDS,
                MotionKind::Pop => POP_SECONDS,
                MotionKind::Sheet => SHEET_SECONDS,
            };
            let t = (now - self.motion.started) / seconds;
            if t >= 1.0 {
                self.motion.kind = None;
            } else {
                let eased = ease_out(t) as f32;
                match kind {
                    MotionKind::Push => offset = (1.0 - eased) * width,
                    MotionKind::Pop => {
                        offset = -(1.0 - eased) * width * 0.25;
                        opacity = 0.5 + 0.5 * eased;
                    }
                    MotionKind::Sheet => offset_y = (1.0 - eased) * reach,
                }
                animating = true;
            }
        }

        // Arm the native edge swipe only when there is a screen to go back to.
        let current = self.state.screen();
        let armed = !self.state.history().is_empty()
            && !widgets::is_top_level(current)
            && *current != apprewrite_api::Screen::Notifications
            && !crate::native_settings::is_native_screen(current);
        if self.motion.swipe_armed != Some(armed) {
            self.motion.swipe_armed = Some(armed);
            apprewrite_platform::set_swipe_back_enabled(armed);
        }

        if animating {
            ctx.request_repaint();
        }
        (egui::vec2(offset, offset_y), opacity)
    }

    /// Pull-down-to-dismiss for the notifications sheet. A downward drag that starts anywhere
    /// follows the finger (as long as the list is scrolled to its top); letting go far enough,
    /// or fast enough, sends the sheet away, otherwise it springs back.
    fn drive_sheet_pull(
        &mut self,
        ctx: &egui::Context,
        size: egui::Vec2,
        grab_bottom: Option<f32>,
        now: f64,
    ) {
        let Some(grab_bottom) = grab_bottom else {
            self.motion.sheet_drag = None;
            self.motion.sheet_settle = None;
            return;
        };
        let height = size.y.max(1.0);
        let reach = sheet_reach(ctx, size);
        // The X button and the system back gesture close the sheet the way a pull-down does.
        if widgets::take_sheet_dismiss(ctx)
            && self.motion.sheet_drag.is_none()
            && self.motion.sheet_settle.is_none()
        {
            self.motion.sheet_settle = Some(Settle {
                from: 0.0,
                to: reach,
                started: now,
                duration: 0.38,
                commit: true,
            });
            self.pull.reset();
            ctx.request_repaint();
        }
        if let Some(settle) = self.motion.sheet_settle {
            if now - settle.started >= settle.duration {
                self.motion.sheet_settle = None;
                if settle.commit {
                    self.state.handle_back();
                    // Whatever the sheet revealed appears in place, with no entrance of its own.
                    self.motion.seen =
                        Some((self.state.screen().clone(), self.state.history().len()));
                    self.motion.kind = None;
                }
            }
            return;
        }
        let (down, origin, latest, velocity) = ctx.input(|input| {
            (
                input.pointer.primary_down(),
                input.pointer.press_origin(),
                input.pointer.latest_pos(),
                input.pointer.velocity(),
            )
        });
        match self.motion.sheet_drag {
            None => {
                if let (true, Some(origin), Some(latest)) = (down, origin, latest) {
                    let dy = latest.y - origin.y;
                    let dx = latest.x - origin.x;
                    // Anywhere on the sheet works when the list is at its top (the title strip
                    // always works), so nobody has to reach for the top of the screen.
                    let allowed = origin.y <= grab_bottom || self.scroll_at_top;
                    if allowed && dy > 10.0 && dy > dx.abs() * 1.4 {
                        self.motion.sheet_drag = Some(dy);
                        self.pull.reset();
                    }
                }
            }
            Some(_) => {
                if down {
                    if let (Some(origin), Some(latest)) = (origin, latest) {
                        self.motion.sheet_drag = Some((latest.y - origin.y).max(0.0));
                    }
                    self.pull.reset();
                } else {
                    let pulled = self.motion.sheet_drag.take().unwrap_or(0.0);
                    let commit = pulled > height * 0.2 || velocity.y > 700.0;
                    let to = if commit { reach } else { 0.0 };
                    let distance = (to - pulled).abs();
                    self.motion.sheet_settle = Some(Settle {
                        from: pulled,
                        to,
                        started: now,
                        duration: f64::from((distance / height * 0.45).clamp(0.12, 0.4)),
                        commit,
                    });
                }
            }
        }
    }

    /// The page that shows behind the front page right now, where it sits (an offset in screen
    /// points) and how dark it is (0..=1 of black). `None` when nothing is behind.
    fn backdrop_plan(
        &self,
        sheet: bool,
        page_offset: egui::Vec2,
        size: egui::Vec2,
    ) -> Option<(apprewrite_api::Screen, egui::Vec2, f32)> {
        let behind = self.state.history().last()?.clone();
        if behind == *self.state.screen() {
            return None;
        }
        if sheet {
            // The page under the sheet stays put and darkens as the sheet rises.
            let rise = 1.0 - (page_offset.y / size.y.max(1.0)).clamp(0.0, 1.0);
            return Some((behind, egui::Vec2::ZERO, 0.34 * rise));
        }
        if page_offset.x > 0.5 && !widgets::is_top_level(self.state.screen()) {
            // iOS parallax: the page underneath trails the sliding page at a third of its
            // speed and lightens as it is uncovered.
            let covered = (page_offset.x / size.x.max(1.0)).clamp(0.0, 1.0);
            return Some((
                behind,
                egui::vec2(-(1.0 - covered) * 0.3 * size.x, 0.0),
                0.18 * (1.0 - covered),
            ));
        }
        None
    }

    /// Paint `screen` as an inert backdrop into `child` (a sibling drawn before the front
    /// page): same layout and scroll position as when it was left, no native glass controls,
    /// no interaction, optionally darkened.
    fn paint_backdrop(
        &mut self,
        child: &mut egui::Ui,
        screen: apprewrite_api::Screen,
        frame: egui::Frame,
        darkness: f32,
        cover: egui::Rect,
    ) {
        let rect = child.max_rect();
        child.set_clip_rect(rect);
        let nav_clearance = self.nav_clearance;
        let widest = column_width(&screen, self.pad_landscape);
        widgets::glass_behind(Some((cover, darkness)));
        let Self { state, barcode, .. } = self;
        frame.show(child, |ui| {
            ui.set_max_width(ui.available_width().min(widest));
            let mut pull = widgets::PullRefresh::default();
            let mut at_top = true;
            let salt = screen.clone();
            state.with_screen_shown(screen, |state| {
                screens::pinned_ui(ui, state);
                widgets::PullRefresh::body_with(
                    ui,
                    ("screen_scroll", &salt),
                    &mut pull,
                    &mut at_top,
                    None,
                    false,
                    nav_clearance,
                    salt != apprewrite_api::Screen::Timetable,
                    |ui| {
                        let _ = screens::default_ui(ui, state, barcode);
                    },
                );
            });
        });
        widgets::glass_behind(None);
        if darkness > 0.003 {
            child
                .painter()
                .rect_filled(rect, 0.0, egui::Color32::from_black_alpha((darkness * 255.0) as u8));
        }
        // Nothing behind the front page reacts to touches.
        child.interact(
            rect,
            child.scope_id().with("page_backdrop_blocker"),
            egui::Sense::click_and_drag(),
        );
    }

    /// The soft edge a page casts on what is behind it while it slides.
    #[allow(deprecated)]
    fn paint_page_edge(ctx: &egui::Context, screen: egui::Rect, offset: f32) {
        if offset <= 0.5 {
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("page_edge_shadow"),
        ));
        let dark = theme::is_dark();
        let strips = 8;
        let reach = 26.0;
        for step in 0..strips {
            let t = step as f32 / strips as f32;
            let alpha = ((1.0 - t) * (1.0 - t) * if dark { 110.0 } else { 46.0 }) as u8;
            let right = offset - reach * t;
            let rect = egui::Rect::from_min_max(
                egui::pos2(right - reach / strips as f32, screen.top()),
                egui::pos2(right, screen.bottom()),
            );
            painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(alpha));
        }
    }

    /// Replace the host-supplied custom palette. The next `apply_theme` pass
    /// picks it up; `System` resolution is unaffected.
    pub fn set_custom_palette(&mut self, custom: theme::CustomPalette) {
        self.host_palette = Some(custom);
    }

    /// Apply the persisted theme choice. `System` resolves through the
    /// platform/context, so an OS theme change reapplies the palette too.
    /// Callers apply this before the first pass (from the eframe creation
    /// context) so the frame does not inherit egui's dark fallback style.
    pub(crate) fn apply_theme(&mut self, ctx: &egui::Context) {
        let preference = theme_preference(self.state.theme_choice());
        let platform_dark = apprewrite_platform::system_dark_mode();
        let effective = theme::effective_theme(ctx, preference, platform_dark);
        let desired = self
            .host_palette
            .unwrap_or_else(|| color_themes::resolve(self.state.color_theme(), self.state.custom_theme()));
        if !self.styled
            || self.applied_theme != Some(effective)
            || self.applied_custom != desired
            || self.applied_palette != theme::palette_version()
        {
            theme::apply_custom(ctx, preference, platform_dark, desired);
            self.styled = true;
            self.applied_theme = Some(effective);
            self.applied_custom = desired;
            self.applied_palette = theme::palette_version();
            // The root `Ui` style was captured before this point; request
            // another pass so the new global style is painted, else an idle
            // app stays on egui's default dark style.
            ctx.request_repaint();
        }
    }

    /// Android back arrives via several paths (Java fallback flag, or
    /// android-activity/winit delivering `BrowserBack` to egui). Hardware,
    /// browser back and Escape share one order: dismiss the top overlay,
    /// navigate back, or stay put. The 3-dot popup owns its own Escape.
    fn handle_back(&mut self, ctx: &egui::Context) {
        let hardware = apprewrite_platform::take_back_pressed();
        let browser_back = ctx.input(|input| input.key_pressed(egui::Key::BrowserBack));
        let back = hardware || browser_back;
        if back && egui::Popup::is_any_open(ctx) {
            // The kebab/saved-menu popup (if any) is the topmost surface.
            egui::Popup::close_all(ctx);
            ctx.request_repaint();
            return;
        }
        let escape = !back
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if (back || escape) && *self.state.screen() == apprewrite_api::Screen::Notifications {
            widgets::request_sheet_dismiss(ctx);
        } else if back || escape {
            self.state.handle_back();
            ctx.request_repaint();
        }
    }

    /// Live system-bar/cutout padding for the whole UI. Read every frame so
    /// rotation and cutout changes take effect; cache only the conversion.
    fn safe_area_margin(&mut self, pixels_per_point: f32) -> egui::Margin {
        let insets = window_insets();
        if insets != self.last_insets || pixels_per_point != self.last_ppp {
            self.last_insets = insets;
            self.last_ppp = pixels_per_point;
            self.safe_area = insets.to_points(pixels_per_point);
        }
        self.safe_area
    }

    /// Keep the status/navigation bar icons legible over the app background.
    /// Only a changed palette (or a failed earlier attempt) reaches the JNI.
    fn sync_system_bars(&mut self) {
        let dark = theme::is_dark();
        if self.system_bars_dark == Some(dark) {
            return;
        }
        if apprewrite_platform::set_system_bars_dark(dark).is_ok() {
            self.system_bars_dark = Some(dark);
        }
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    fn sync_barcode(&mut self) {
        let source = self.state.barcode();
        if source != self.barcode_source.as_ref() {
            self.barcode
                .set_png(source.map(|barcode| barcode.png.clone()));
            self.barcode_source = source.cloned();
        }
    }

    /// Kick off a manifest check. A manual check opens the prompt immediately
    /// so the user sees the spinner; an automatic check stays silent until a
    /// newer version is found.
    fn start_update_check(&mut self, manual: bool) {
        if self.updater.phase().is_busy() {
            return;
        }
        let installed = apprewrite_platform::app_version_code();
        if installed == 0 {
            if manual {
                self.updater
                    .fail("This build cannot read its installed version.");
                self.update_modal_open = true;
            }
            return;
        }
        self.update_modal_open = manual;
        self.updater.start_check(installed, manual);
    }

    /// Daily check plus queued manual requests. The daily attempt is recorded
    /// before the network call, so an offline launch does not retry on every
    /// frame or every relaunch the same day.
    fn poll_update(&mut self) {
        // See `updater::IN_APP_UPDATES`: no check and no prompt on the phone builds.
        if !updater::IN_APP_UPDATES {
            return;
        }
        if self.updater.poll() {
            match self.updater.phase() {
                updater::Phase::Available(_)
                | updater::Phase::NeedsPermission(_)
                | updater::Phase::Ready(_) => {
                    self.update_modal_open = true;
                }
                updater::Phase::UpToDate | updater::Phase::Failed(_) if self.updater.manual() => {
                    self.update_modal_open = true;
                }
                _ => {}
            }
        }
        if !self.update_checked_this_run {
            let installed = apprewrite_platform::app_version_code();
            // The version read is off-thread; treat "not yet known" as a retry
            // on the next frame rather than skipping the daily check entirely.
            if installed > 0 {
                self.update_checked_this_run = true;
                let now = chrono::Utc::now().timestamp();
                if updater::Updater::should_auto_check(self.state.last_update_check(), now) {
                    self.state.set_last_update_check(now);
                    self.updater.start_check(installed, false);
                }
            }
        }
        if self.state.take_update_check_request() {
            self.start_update_check(true);
        }
    }

    /// One more frame shortly after the last real one. Native glass controls are registered by
    /// the frame that draws them; a frame drawn while something was still on its way (a page
    /// sliding off, a layer closing, a list that has just arrived) can leave them missing or
    /// clipped, and an idle app draws nothing more until the next touch, which is how the
    /// Timetable's header could vanish until it was tapped. The extra frame sees the settled
    /// state. It never asks for another, so an idle app still goes quiet.
    fn settle_frame(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|input| input.time);
        let (due, ask) = next_settle(self.settle_at, now);
        self.settle_at = due;
        if ask {
            ctx.request_repaint_after(Duration::from_secs_f64(SETTLE_AFTER + 0.03));
        }
    }

    fn update_prompt(&mut self, ctx: &egui::Context) {
        if !self.update_modal_open {
            return;
        }
        let phase = self.updater.phase().clone();
        let progress = self.updater.progress();
        if matches!(phase, updater::Phase::Idle) {
            self.update_modal_open = false;
            return;
        }
        let mut action = PromptAction::None;
        let modal_id = egui::Id::unique("npgo_update_prompt");
        let modal = egui::Modal::new(modal_id)
            .area(
                egui::Modal::default_area(modal_id)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO),
            )
            .frame(theme::card())
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 56.0).clamp(240.0, 388.0));
            ui.label(
                egui::RichText::new("Software update")
                    .font(theme::font_bold(20.0))
                    .color(theme::text_strong()),
            );
            ui.add_space(6.0);
            match &phase {
                updater::Phase::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new("Checking for updates…")
                                .font(theme::font_body(13.5))
                                .color(theme::text()),
                        );
                    });
                }
                updater::Phase::UpToDate => {
                    ui.label(
                        egui::RichText::new("You're up to date.")
                            .font(theme::font_semi(14.0))
                            .color(theme::text_strong()),
                    );
                    ui.add_space(3.0);
                    widgets::caption(
                        ui,
                        &format!("NP Stop! {} is the newest version.", env!("CARGO_PKG_VERSION")),
                    );
                }
                updater::Phase::Available(info) => {
                    ui.label(
                        egui::RichText::new(format!("Version {} is available.", info.version_name))
                            .font(theme::font_semi(14.0))
                            .color(theme::text_strong()),
                    );
                    if !info.summary.is_empty() {
                        ui.add_space(8.0);
                        for line in info.summary.lines() {
                            ui.label(
                                egui::RichText::new(format!("• {line}"))
                                    .font(theme::font_body(12.5))
                                    .color(theme::text()),
                            );
                        }
                    }
                }
                updater::Phase::NeedsPermission(info) => {
                    ui.label(
                        egui::RichText::new("Permission needed")
                            .font(theme::font_semi(14.0))
                            .color(theme::text_strong()),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Android needs permission before it can install version {}. Allow NP Stop! on the next screen, then come back and tap Try again.",
                            info.version_name
                        ))
                        .font(theme::font_body(12.5))
                        .color(theme::text()),
                    );
                }
                updater::Phase::Downloading(info) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new(format!(
                                "Downloading version {}…",
                                info.version_name
                            ))
                            .font(theme::font_body(13.5))
                            .color(theme::text()),
                        );
                    });
                    ui.add_space(8.0);
                    if let Some(percent) = progress {
                        widgets::progress(
                            ui,
                            "Downloaded",
                            f32::from(percent) / 100.0,
                            theme::primary(),
                        );
                        ui.add_space(6.0);
                    }
                    widgets::caption(
                        ui,
                        "The package is checked against its published SHA-256 before it is opened.",
                    );
                }
                updater::Phase::Ready(info) => {
                    ui.label(
                        egui::RichText::new("Ready to install")
                            .font(theme::font_semi(14.0))
                            .color(theme::text_strong()),
                    );
                    ui.add_space(3.0);
                    widgets::caption(
                        ui,
                        &format!(
                            "Confirm version {} in Android's installer. Your data stays on this device.",
                            info.version_name
                        ),
                    );
                }
                updater::Phase::Failed(reason) => {
                    ui.label(
                        egui::RichText::new("Update check failed")
                            .font(theme::font_semi(14.0))
                            .color(theme::danger()),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        egui::RichText::new(reason)
                            .font(theme::font_body(12.5))
                            .color(theme::text()),
                    );
                }
                updater::Phase::Idle => {}
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| match &phase {
                updater::Phase::Checking | updater::Phase::Downloading(_) => {}
                updater::Phase::Available(info) => {
                    let label = if cfg!(target_os = "ios") {
                        "Download IPA"
                    } else {
                        "Update now"
                    };
                    if theme::button(ui, label, true) {
                        action = PromptAction::Update(info.clone());
                    }
                    ui.add_space(6.0);
                    if theme::button(ui, "Later", false) {
                        action = PromptAction::Close;
                    }
                }
                updater::Phase::NeedsPermission(_) => {
                    if theme::button(ui, "Open settings", true) {
                        action = PromptAction::OpenSettings;
                    }
                    ui.add_space(6.0);
                    if theme::button(ui, "Try again", false) {
                        action = PromptAction::RetryInstall;
                    }
                }
                updater::Phase::Failed(_) => {
                    if theme::button(ui, "Try again", true) {
                        action = PromptAction::Retry;
                    }
                    ui.add_space(6.0);
                    if theme::button(ui, "Close", false) {
                        action = PromptAction::Close;
                    }
                }
                _ => {
                    if theme::button(ui, "Close", true) {
                        action = PromptAction::Close;
                    }
                }
            });
            });
        let dismiss = modal.should_close();

        if dismiss || matches!(action, PromptAction::Close) {
            self.update_modal_open = false;
            self.updater.dismiss();
            return;
        }
        match action {
            PromptAction::Update(info) => {
                self.updater.start_update(info);
                if matches!(self.updater.phase(), updater::Phase::NeedsPermission(_)) {
                    apprewrite_platform::open_install_permission_settings();
                }
                self.update_modal_open = true;
            }
            PromptAction::RetryInstall => self.updater.retry_install(),
            PromptAction::OpenSettings => apprewrite_platform::open_install_permission_settings(),
            PromptAction::Retry => self.start_update_check(true),
            PromptAction::None | PromptAction::Close => {}
        }
    }

    /// Scroll body shared by phone and tablet layouts. Renders the current
    /// screen through the override registry; the screen is cloned before
    /// `UiContext` borrows the service mutably.
    /// Whether the iOS Liquid Glass style is active (native tab bar and header buttons).
    fn glass_on(&self) -> bool {
        // Host tests drive the glass path too (taps are injected through the registry).
        cfg!(test) || apprewrite_platform::HAS_NATIVE_NAV
    }

    fn show_scroll_body(
        &mut self,
        ui: &mut egui::Ui,
        scroll_id: &apprewrite_api::Screen,
        max_height: Option<f32>,
    ) -> bool {
        let screen = self.state.screen().clone();
        let busy = self.state.has_pending_work();
        let nav_clearance = self.nav_clearance;
        // Only the More page's scroll position is ever reset this way.
        let more_scroll_epoch = if *scroll_id == apprewrite_api::Screen::More { self.more_scroll_epoch } else { 0 };
        let Self {
            state,
            overrides,
            barcode,
            pull,
            scroll_at_top,
            ..
        } = self;
        let mut cx = UiContext {
            service: state,
            palette: theme::palette(),
        };
        screens::pinned_ui(ui, cx.service);
        if *cx.service.screen() != screen {
            ui.ctx().request_discard("the page changed");
        }
        let (_, triggered) = widgets::PullRefresh::body_with(
            ui,
            ("screen_scroll", scroll_id, more_scroll_epoch),
            pull,
            scroll_at_top,
            max_height,
            busy,
            nav_clearance,
            *scroll_id != apprewrite_api::Screen::Timetable,
            |ui| {
                overrides.dispatch(&screen, ui, &mut cx, |_screen, ui, cx| {
                    screens::default_ui(ui, cx.service, barcode)
                });
                // A tap that changed the page (bell, a row, Back) cut this frame's drawing short,
                // because screens return as soon as they navigate. Showing that half-drawn frame
                // is the flash before a page opens; drawing it again from the top is not.
                if *cx.service.screen() != screen {
                    ui.ctx().request_discard("the page changed");
                }
            },
        );
        triggered
    }

    /// Per-frame poll. Deliberately idempotent: at most one `FinishSso` is
    /// dispatched per browser round-trip.
    pub fn update(&mut self) {
        self.poll_update();
        // Lifecycle resume is app-wide: Android reports it even while the QR
        // scanner (a separate activity) is on top, so data refresh must not
        // wait for the user to open Home.
        if apprewrite_platform::take_resumed() {
            self.state.on_app_resume();
        }
        // Haptics follow the preference (sent only when it changes).
        let haptics = self.state.haptics();
        if self.haptics_sent != Some(haptics) {
            self.haptics_sent = Some(haptics);
            apprewrite_platform::set_haptics_enabled(haptics);
        }
        let strength = self.state.haptic_strength();
        if self.haptic_strength_sent != Some(strength) {
            self.haptic_strength_sent = Some(strength);
            apprewrite_platform::set_haptics_strength(strength);
        }
        let prefs = (
            self.state.haptic_pair_gap_ms(),
            self.state.map_default_mode(),
            self.state.map_app(),
        );
        if self.ui_prefs_sent != Some(prefs) {
            self.ui_prefs_sent = Some(prefs);
            apprewrite_platform::set_ui_prefs(prefs.0, prefs.1, prefs.2);
        }
        // The Face ID lock follows its setting (sent only when it changes).
        let face_id = self.state.face_id_lock();
        if self.face_id_sent != Some(face_id) {
            self.face_id_sent = Some(face_id);
            apprewrite_platform::set_face_id_lock(face_id);
        }
        // Glass controls and the glass skin follow the Style setting.
        widgets::glass_begin_frame(self.glass_on());
        // Taps on the native bottom bar arrive as a tab index.
        if let Some(index) = apprewrite_platform::take_native_nav_tap() {
            match widgets::nav_action_for_index(index) {
                Some(widgets::NavAction::Screen(screen)) => {
                    // The tab you are on, tapped again from one of its native pages (Settings,
                    // the map...): the page slides away to the tab's own page, like in any iPhone
                    // app. UIKit reports "closed" when it lands and the state follows.
                    let sliding = crate::native_settings::is_native_screen(self.state.screen())
                        && crate::native_settings::page_under(&self.state) == screen
                        && apprewrite_platform::pop_native_settings();
                    if !sliding {
                        self.state.switch_tab(screen);
                    }
                }
                None => {}
            }
        }
        self.state.poll_web_session();
        self.state.poll_sign_in_watchdog();
        self.state.poll_sso_callback();
        // Launch/resume: adopt a stored WebView session without a tap. The
        // state machine attempts this only once per process.
        self.state.poll_auto_login();
        self.state.poll_session_health();
        // Shared dashboard refresh on a resume or timer, whichever screen is
        // showing. Home's own render autoload remains as a cheap no-op guard.
        self.state.poll_app_refresh();
        // Home attendance pills are re-read app-wide so an admin change
        // reaches Home whichever screen is open.
        self.state.poll_home_status();
        // A QR scanned by either the in-app camera or an external VIEW intent
        // may arrive on any screen, including the login gate.
        self.state.poll_attendance_scan();
        self.state.poll_pending_scan();
        self.widgets_and_deep_links();
        if let Some((ticket, picked)) = apprewrite_platform::take_mc_pick() {
            self.state.apply_mc_pick(ticket, picked);
        }
        // A downloaded attachment is handed straight to the system save dialog;
        // the bytes are dropped from the shell as soon as the ticket exists.
        if let Some(download) = self.state.mc_mut().take_download() {
            match apprewrite_platform::save_mc_file(&download.name, &download.mime, &download.bytes)
            {
                Ok(ticket) => self.state.mc_mut().begin_save(ticket),
                Err(error) => self.state.mc_mut().fail_save(error),
            }
        }
        if let Some((ticket, result)) = apprewrite_platform::take_mc_saved() {
            self.state.mc_mut().finish_save(ticket, result);
        }
        // The Android document picker writes the chosen splash file itself;
        // all the UI needs is a reload once the picker reports back.
        if apprewrite_platform::take_splash_gif_changed() {
            self.state.reload_splash_gif();
        }
        if apprewrite_platform::take_profile_picture_changed() {
            self.state.reload_profile_picture();
        }
    }
}

impl eframe::App for NpgoApp {
    /// What shows behind a sliding page: the app background, never the default gray.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::background().to_normalized_gamma_f32()
    }

    /// eframe 0.37's pre-UI logic hook (the `update` point for this version).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.update();
        // Keep rendering while a worker call, sign-in round-trip or platform
        // read is in flight; the launch warm-up also needs frames to retry the
        // WebView jar.
        if self.state.has_pending_work() || self.state.is_warming() {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else if self.updater.phase().is_busy() {
            ctx.request_repaint_after(Duration::from_millis(200));
        } else if let Some(delay) = [
            self.state.session_health_repaint_after(),
            self.state.home_status_repaint_after(),
        ]
        .into_iter()
        .flatten()
        .min()
        {
            ctx.request_repaint_after(delay);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.update();
        apprewrite_platform::register_repaint_context(ui.ctx());
        self.apply_theme(ui.ctx());
        self.sync_system_bars();
        self.state.drain_replies();
        self.sync_barcode();
        self.handle_back(ui.ctx());
        // The native Settings screens report their changes and are opened or closed to match
        // the app's screen, before anything below reads it.
        self.native_settings.sync(&mut self.state, ui.ctx());
        self.native_sheets.sync(&mut self.state, ui.ctx());
        self.class_countdown(ui.ctx());
        self.deadline_reminders(ui.ctx());
        self.leave_by(ui.ctx());
        self.native_settings.sync_library(&self.state);

        // The side-by-side tablet layout is for hosts without the native glass bar: on iOS the
        // phone layout (and its Liquid Glass tab bar) is used in landscape too.
        let wide = ui.available_width() >= 760.0 && !self.glass_on();
        let pad = self.glass_on() && is_pad_landscape(ui.max_rect().size());
        self.pad_landscape = pad;
        // iOS-style page motion: the whole page slides or fades as one layer. It runs before
        // anything below reads the current screen, because finishing a swipe or a sheet pull
        // changes the screen: reading it first drew the revealed page for one frame with the
        // old page's scroll position and sheet frame (the flash seen when a swipe ended).
        let sheet_grab_bottom = (!wide
            && *self.state.screen() == apprewrite_api::Screen::Notifications
            && !crate::native_settings::is_native_screen(self.state.screen()))
            .then(|| f32::from(self.safe_area.top) + 4.0 + 140.0);
        let (mut page_offset, page_opacity) =
            self.drive_page_motion(ui.ctx(), ui.max_rect().size(), sheet_grab_bottom);
        // UIKit slides the native Settings screens over the page they were opened from; that
        // page trails at 30% of the speed and darkens a little, exactly as in an iOS push.
        let native_dim = {
            // Swift reports 0 again once the screens are gone, so this also covers the moment
            // after a close: the app already knows Settings is leaving (a tap on the page under
            // it opens the next page at once) while the slide out is still finishing.
            let progress = apprewrite_platform::native_push_progress();
            if progress > 0.001 && progress < 0.999 {
                page_offset.x -= 0.3 * ui.max_rect().width() * progress;
                0.1 * progress
            } else {
                0.0
            }
        };
        widgets::set_page_moving(page_offset.x.abs() > 0.5 || page_offset.y.abs() > 0.5);
        let unread = screens::unread_count(&self.state);
        // Each screen owns its scroll position; without this salt, opening
        // Settings from a scrolled More list would hide the heading.
        // On iOS, Settings and Themes are UIKit screens over the page they were opened from;
        // that page keeps its own scroll position underneath.
        let scroll_id = crate::native_settings::page_under(&self.state);
        if self.scroll_screen.as_ref() != Some(&scroll_id) {
            self.scroll_screen = Some(scroll_id.clone());
            self.scroll_at_top = true;
            self.pull.reset();
        }
        let mut nav_action: Option<widgets::NavAction> = None;
        let mut pull_refresh = false;

        let mut panel_frame = egui::Frame::central_panel(ui.style())
            .fill(theme::background())
            .inner_margin(egui::Margin {
                left: 20,
                right: 20,
                top: 16,
                bottom: 0,
            });
        panel_frame.inner_margin =
            panel_frame.inner_margin + self.safe_area_margin(ui.ctx().pixels_per_point());
        if pad {
            // Room for the sidebar.
            let rail = (RAIL_EDGE + RAIL_WIDTH) as i8;
            panel_frame.inner_margin.left = panel_frame.inner_margin.left.saturating_add(rail);
        } else if self.glass_on() {
            // Landscape: keep the page a readable column in the middle instead of stretching it.
            let spare = ((ui.max_rect().width() - theme::MAX_CONTENT_WIDTH) / 2.0).clamp(0.0, 100.0) as i8;
            panel_frame.inner_margin.left = panel_frame.inner_margin.left.saturating_add(spare);
            panel_frame.inner_margin.right = panel_frame.inner_margin.right.saturating_add(spare);
        }
        widgets::set_safe_area(f32::from(self.safe_area.top), f32::from(self.safe_area.bottom));
        // With the native glass bar the scroll area runs to the bottom edge (under the bar
        // and the home indicator) instead of stopping at the safe area.
        let native_nav = self.glass_on() && !wide;
        // The page behind a sliding page or a sheet is drawn with the plain frame.
        let mut backdrop_frame = panel_frame;
        // Notifications open as a sheet: rounded top corners just under the status bar, with
        // the page they came from still showing behind.
        let sheet = !wide
            && *self.state.screen() == apprewrite_api::Screen::Notifications
            && !crate::native_settings::is_native_screen(self.state.screen());
        if sheet {
            panel_frame.outer_margin.top = self.safe_area.top.saturating_add(4);
            panel_frame.inner_margin.top = 20;
            panel_frame.corner_radius = egui::CornerRadius {
                nw: 36,
                ne: 36,
                sw: 0,
                se: 0,
            };
            panel_frame.stroke = egui::Stroke::new(1.0, theme::glass_rim());
        }
        let safe_bottom = f32::from(self.safe_area.bottom);
        // The Material bar below the page already clears the gesture area itself.
        let material_bar = theme::material() && !wide && !native_nav;
        if native_nav || material_bar {
            panel_frame.inner_margin.bottom = 0;
            backdrop_frame.inner_margin.bottom = 0;
        }
        let mut native_nav_state: Option<apprewrite_platform::NativeNav> = None;
        // Under the notifications sheet the tab bar keeps the page it came from selected and
        // slides away with the sheet's rise (and back with its fall), instead of fading late.
        let nav_selected = if sheet {
            self.state.history().iter().rev().find_map(widgets::nav_selected_index)
        } else {
            widgets::nav_selected_for(self.state.screen(), self.state.history())
        };
        // The notifications sheet lies on top of the tab bar: the bar is cut off below the
        // sheet's top edge, so it is covered as the sheet rises and uncovered, bit by bit, as the
        // sheet falls (nothing slides or fades).
        let nav_clip = if sheet {
            ui.max_rect().top() + page_offset.y + f32::from(self.safe_area.top) + 4.0
        } else {
            apprewrite_platform::NAV_NOT_COVERED
        };
        if !native_nav {
            self.nav_clearance = 0.0;
        }
        let page_dx = page_offset.x;
        ui.ctx().set_transform_layer(
            ui.layer_id(),
            egui::emath::TSTransform::from_translation(page_offset),
        );
        Self::paint_page_edge(ui.ctx(), ui.max_rect(), page_dx);
        // The page behind: a sibling drawn first (it is always created, so the ids of the
        // front page never change when one appears). The front layer carries `page_offset`,
        // so the backdrop is placed relative to it.
        let screen_rect = ui.max_rect();
        let backdrop = if wide {
            None
        } else {
            self.backdrop_plan(sheet, page_offset, screen_rect.size())
        };
        let backdrop_rect = match &backdrop {
            Some((_, at, _)) => screen_rect.translate(*at - page_offset),
            None => egui::Rect::from_min_size(screen_rect.min, egui::Vec2::ZERO),
        };
        let mut backdrop_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(backdrop_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        if let Some((behind, _, darkness)) = backdrop {
            // Where the page in front sits on screen: its controls hide anything of the page
            // behind that it covers.
            let sheet_top = if sheet { f32::from(self.safe_area.top) + 4.0 } else { 0.0 };
            let cover = egui::Rect::from_min_max(
                egui::pos2(
                    screen_rect.min.x + page_offset.x,
                    screen_rect.min.y + page_offset.y + sheet_top,
                ),
                screen_rect.max + page_offset,
            );
            self.paint_backdrop(&mut backdrop_ui, behind, backdrop_frame, darkness, cover);
        }
        // Material 3 (Android): the navigation bar is a flat panel across the whole screen, down to
        // the bottom edge, with the gesture area kept clear below the tabs. The page takes the rest.
        if material_bar {
            let pad = safe_bottom.round().clamp(0.0, 80.0) as i8;
            egui::Panel::bottom("apprewrite_material_nav")
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme::surface())
                        .inner_margin(egui::Margin { left: 0, right: 0, top: 0, bottom: pad.saturating_add(6) }),
                )
                .show(ui, |ui| {
                    if let Some(action) = widgets::nav(ui, self.state.screen(), unread) {
                        nav_action = Some(action);
                    }
                });
        }
        egui::CentralPanel::default()
            .frame(panel_frame)
            .show(ui, |ui| {
                if page_opacity < 0.999 {
                    ui.set_opacity(page_opacity);
                }
                let full_width = ui.available_width();
                let full_height = ui.available_height();
                let content_width =
                    full_width.min(column_width(self.state.screen(), pad));
                let side = ((full_width - content_width) / 2.0).max(0.0);

                if native_nav && pad {
                    // The column sits in the middle of the room beside the sidebar.
                    let area = ui.max_rect();
                    let column = egui::Rect::from_min_size(
                        egui::pos2(area.left() + side, area.top()),
                        egui::vec2(content_width, area.height()),
                    );
                    let rail = egui::Rect::from_min_size(
                        egui::pos2(
                            f32::from(self.safe_area.left) + RAIL_EDGE,
                            screen_rect.center().y - RAIL_HEIGHT / 2.0,
                        ),
                        egui::vec2(RAIL_WIDTH, RAIL_HEIGHT),
                    );
                    native_nav_state = Some(native_nav_at(rail, nav_selected, nav_clip, unread));
                    self.nav_clearance = safe_bottom + NATIVE_NAV_CONTENT_GAP;
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(column)
                            .layout(Layout::top_down(Align::Min)),
                        |ui| {
                            ui.set_max_width(content_width);
                            pull_refresh = self.show_scroll_body(ui, &scroll_id, None);
                        },
                    );
                } else if native_nav {
                    ui.set_max_width(content_width);
                    let area = ui.max_rect();
                    // Rest on the home-indicator line, or a little above the edge on
                    // devices without one.
                    let lift = (safe_bottom - 6.0).max(10.0);
                    // The bar keeps its portrait look in landscape: a capsule in the middle.
                    let bar_width = area.width().min(NATIVE_NAV_MAX_WIDTH);
                    let bar = egui::Rect::from_min_size(
                        egui::pos2(
                            area.center().x - bar_width / 2.0,
                            area.bottom() - lift - NATIVE_NAV_HEIGHT,
                        ),
                        egui::vec2(bar_width, NATIVE_NAV_HEIGHT),
                    );
                    native_nav_state = Some(native_nav_at(bar, nav_selected, nav_clip, unread));
                    self.nav_clearance = lift + NATIVE_NAV_HEIGHT + NATIVE_NAV_CONTENT_GAP;
                    pull_refresh = self.show_scroll_body(ui, &scroll_id, None);
                } else if !wide && theme::material() {
                    // The Material bar is a bottom panel of the whole screen (see above).
                    ui.set_max_width(content_width);
                    pull_refresh = self.show_scroll_body(ui, &scroll_id, None);
                } else if !wide {
                    ui.set_max_width(content_width);
                    // A real bottom panel owns the split: the scroll area
                    // receives exactly the remaining height and the navigation
                    // keeps its own full-width interaction surface.
                    egui::Panel::bottom("apprewrite_mobile_nav")
                        .show_separator_line(false)
                        .frame(egui::Frame::new().fill(theme::background()).inner_margin(
                            egui::Margin {
                                left: 0,
                                right: 0,
                                top: 8,
                                bottom: 16,
                            },
                        ))
                        .show(ui, |ui| {
                            if let Some(action) = widgets::nav(ui, self.state.screen(), unread) {
                                nav_action = Some(action);
                            }
                        });
                    pull_refresh = self.show_scroll_body(ui, &scroll_id, None);
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if side > 0.5 {
                            ui.add_space(side);
                        }
                        ui.allocate_ui_with_layout(
                            Vec2::new(content_width, full_height),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(content_width);
                                ui.set_max_width(content_width);
                                if let Some(action) = widgets::nav(ui, self.state.screen(), unread)
                                {
                                    nav_action = Some(action);
                                }
                                ui.add_space(10.0);
                                let body_height = (ui.available_height()).max(160.0);
                                pull_refresh =
                                    self.show_scroll_body(ui, &scroll_id, Some(body_height));
                            },
                        );
                    });
                }
            });

        if native_dim > 0.003 {
            // The page's own layer moved as one, so the darkening moves with it.
            ui.painter().rect_filled(
                screen_rect,
                0.0,
                egui::Color32::from_black_alpha((native_dim * 255.0) as u8),
            );
        }
        // Publish this frame's glass controls (none when the style is off) before the tab
        // bar, so the bar is always the topmost native view.
        // (A discarded pass is drawn again at once; its half-finished controls never go native.)
        if !ui.ctx().will_discard() {
            widgets::glass_end_frame(theme::is_dark(), self.state.glass_refraction());
        }
        // Show (or hide, e.g. on a wide layout) the native bottom bar for this frame.
        // A dialog covers the whole app, tab bar included: the native bar steps aside.
        let native_nav_state = if widgets::modal_open(ui.ctx()) {
            None
        } else {
            // A sheet drawn this frame (Add class, Export, ...) covers the bar the same way.
            native_nav_state.map(|mut nav| {
                if let Some(top) = widgets::sheet_top() {
                    nav.clip_y = nav.clip_y.min(top);
                }
                nav
            })
        };
        if !ui.ctx().will_discard() {
            apprewrite_platform::set_native_nav(native_nav_state);
            apprewrite_platform::set_sync_present(widgets::wants_synced_present(ui.ctx()));
        }

        if pull_refresh && !self.state.has_pending_work() && self.motion.sheet_drag.is_none() {
            // Pulling Home or the Timetable also reads the Brightspace calendar again.
            if matches!(self.state.screen(), apprewrite_api::Screen::Home | apprewrite_api::Screen::Timetable) {
                crate::deadlines::refresh_now();
            }
            self.state.refresh_current_screen();
            if self.state.has_pending_work() {
                self.pull.refresh_started(ui.ctx());
            }
        }
        if let Some(action) = nav_action {
            match action {
                widgets::NavAction::Screen(screen) => self.state.navigate(screen),
            }
        }
        self.update_prompt(ui.ctx());
        self.settle_frame(ui.ctx());
        if !self.calendar_started {
            // Once per launch: the saved calendar at once, a fresh read if it is stale.
            self.calendar_started = true;
            crate::calendar_sync::start(ui.ctx().clone());
        }
        widgets::keep_ime_while_clipped(ui.ctx());
        // A screen can start a request while it draws (autoloads, a tap), after `logic`
        // already decided whether to keep painting. Re-check so that result lands without
        // waiting for the next touch.
        if self.state.has_pending_work() || self.state.is_warming() {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(250));
        }
    }
}

/// What the settle frame does at time `now`: (when the next one is due, whether to ask for it).
/// A real frame arms it; the settle frame itself (at or after the due time) ends the chain.
fn next_settle(settle_at: Option<f64>, now: f64) -> (Option<f64>, bool) {
    match settle_at {
        Some(due) if now >= due => (None, false),
        _ => (Some(now + SETTLE_AFTER), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apprewrite_api::Screen;

    #[test]
    fn only_a_sideways_ipad_gets_the_sidebar_and_two_columns() {
        assert!(is_pad_landscape(Vec2::new(1210.0, 834.0)));
        assert!(is_pad_landscape(Vec2::new(1024.0, 768.0)));
        // An iPad upright, and iPhones either way up, keep the phone layout.
        assert!(!is_pad_landscape(Vec2::new(834.0, 1210.0)));
        assert!(!is_pad_landscape(Vec2::new(1032.0, 1376.0)));
        assert!(!is_pad_landscape(Vec2::new(956.0, 440.0)));
        assert!(!is_pad_landscape(Vec2::new(440.0, 956.0)));

        assert_eq!(column_width(&Screen::Home, true), PAD_COLUMN_WIDTH);
        assert_eq!(column_width(&Screen::Gpa, true), theme::MAX_CONTENT_WIDTH);
        assert_eq!(column_width(&Screen::Home, false), theme::MAX_CONTENT_WIDTH);
    }

    #[test]
    fn a_real_frame_is_followed_by_one_settle_frame_and_then_quiet() {
        // A touch at t=10 draws a frame: a settle frame is asked for.
        let (due, ask) = next_settle(None, 10.0);
        assert!(ask);
        assert_eq!(due, Some(10.0 + SETTLE_AFTER));
        // Frames before it is due (an animation) keep pushing it back.
        let (due, ask) = next_settle(due, 10.1);
        assert!(ask);
        assert_eq!(due, Some(10.1 + SETTLE_AFTER));
        // The settle frame itself ends the chain: nothing more is asked, so an idle app is quiet.
        let (due, ask) = next_settle(due, 10.1 + SETTLE_AFTER + 0.03);
        assert!(!ask);
        assert_eq!(due, None);
        // The next touch starts it again.
        assert!(next_settle(due, 30.0).1);
    }

    #[test]
    fn pull_refresh() {
        // The helper mirrors the event-loop inputs explicitly so each test case
        // reads as one gesture; grouping them would hide what is being varied.
        #[allow(clippy::too_many_arguments)]
        fn frame(
            ctx: &egui::Context,
            pull: &mut widgets::PullRefresh,
            at_top: &mut bool,
            triggered: &mut bool,
            screen_rect: egui::Rect,
            time: f64,
            events: Vec<egui::Event>,
            busy: bool,
        ) {
            let input = egui::RawInput {
                screen_rect: Some(screen_rect),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let (_, did) =
                    widgets::PullRefresh::body(ui, "pull-test", pull, at_top, None, busy, |ui| {
                        ui.label("short page");
                    });
                *triggered |= did;
            });
            output.textures_delta.clear();
        }

        fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }
        }

        let long = Vec2::new(0.0, 520.0);
        let short = Vec2::new(0.0, 18.0);
        let sideways = Vec2::new(280.0, 85.0);
        for (drag, release, cancelled, busy, expected) in [
            (long, long, false, false, true),
            (long, short, false, false, false),
            (short, short, false, false, false),
            (sideways, sideways, false, false, false),
            (long, long, true, false, false),
            (long, long, false, true, false),
        ] {
            let ctx = egui::Context::default();
            let mut pull = widgets::PullRefresh::default();
            let mut at_top = true;
            let mut triggered = false;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(430.0, 900.0));
            // Register a touch screen so egui enables drag-to-scroll (its default
            // is touch-only), then let the first frame lay out the body and its
            // one-point slack.
            let touch = |phase| egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(0),
                phase,
                pos: egui::pos2(1.0, 1.0),
                force: None,
            };
            frame(
                &ctx,
                &mut pull,
                &mut at_top,
                &mut triggered,
                screen,
                0.0,
                vec![touch(egui::TouchPhase::Start), touch(egui::TouchPhase::End)],
                busy,
            );
            // One more idle frame registers the scroll body's drag widget before
            // the press, exactly as a user opening a page and then pulling does.
            frame(
                &ctx,
                &mut pull,
                &mut at_top,
                &mut triggered,
                screen,
                0.05,
                vec![],
                busy,
            );
            let start = egui::pos2(2.0, 300.0);
            frame(
                &ctx,
                &mut pull,
                &mut at_top,
                &mut triggered,
                screen,
                0.1,
                vec![egui::Event::PointerMoved(start), pointer(start, true)],
                busy,
            );
            frame(
                &ctx,
                &mut pull,
                &mut at_top,
                &mut triggered,
                screen,
                0.2,
                vec![egui::Event::PointerMoved(start + drag)],
                busy,
            );
            let mut events = vec![pointer(start + release, false)];
            if cancelled {
                events.push(touch(egui::TouchPhase::Cancel));
            }
            frame(
                &ctx,
                &mut pull,
                &mut at_top,
                &mut triggered,
                screen,
                0.3,
                events,
                busy,
            );

            assert_eq!(
                triggered, expected,
                "drag {drag:?}, release {release:?}, cancelled {cancelled}, busy {busy}"
            );
        }
    }

    #[test]
    fn api_theme_choices_map_onto_theme_preferences() {
        assert_eq!(
            theme_preference(ThemeChoice::System),
            ThemePreference::System
        );
        assert_eq!(theme_preference(ThemeChoice::Light), ThemePreference::Light);
        assert_eq!(theme_preference(ThemeChoice::Dark), ThemePreference::Dark);
    }

    #[test]
    fn platform_dark_hint_only_overrides_the_system_preference() {
        let ctx = egui::Context::default();
        assert_eq!(
            theme::effective_theme(&ctx, ThemePreference::System, Some(true)),
            egui::Theme::Dark
        );
        assert_eq!(
            theme::effective_theme(&ctx, ThemePreference::System, Some(false)),
            egui::Theme::Light
        );
        assert_eq!(
            theme::effective_theme(&ctx, ThemePreference::Light, Some(true)),
            egui::Theme::Light
        );
        assert_eq!(
            theme::effective_theme(&ctx, ThemePreference::Dark, Some(false)),
            egui::Theme::Dark
        );
    }

    #[test]
    fn app_starts_on_login() {
        let app = NpgoApp::new(None);
        assert_eq!(app.state().screen(), &Screen::Login);
        assert!(app.state().is_live_enabled());
    }

    #[test]
    fn desktop_has_no_system_bar_safe_area() {
        let mut app = NpgoApp::new(None);
        assert_eq!(app.safe_area_margin(3.25), egui::Margin::ZERO);
    }

    fn report_system_theme(ctx: &egui::Context, theme: egui::Theme) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(430.0, 900.0),
            )),
            system_theme: Some(theme),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |_| {});
        output.textures_delta.clear();
    }

    /// Isolated app data so settings writes never touch the developer profile.
    fn fresh_app(tag: &str) -> NpgoApp {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("apprewrite-app-{tag}-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        NpgoApp::new(Some(dir))
    }

    /// A tap that changes the page makes the screen return early; that half-drawn frame must
    /// never reach the display (it was the flash before the notifications sheet opened).
    #[test]
    fn a_tap_that_changes_the_page_is_drawn_again_not_shown_half_done() {
        let mut app = fresh_app("flash");
        app.state.set_screen_fixture(Screen::Home);
        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 1.0_f64;
        let mut run = |app: &mut NpgoApp, time: f64| -> (usize, usize) {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(430.0, 900.0))),
                time: Some(time),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
            output.textures_delta.clear();
            let passes = output.platform_output.num_completed_passes;
            let vertices = ctx
                .tessellate(output.shapes, 1.0)
                .iter()
                .map(|primitive| match &primitive.primitive {
                    egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.len(),
                    _ => 0,
                })
                .sum();
            (vertices, passes)
        };
        let mut resting = 0;
        for _ in 0..4 {
            time += 0.016;
            resting = run(&mut app, time).0;
        }
        assert!(resting > 100, "the home page has content to compare against");
        widgets::test_tap(3);
        time += 0.016;
        let (vertices, passes) = run(&mut app, time);
        assert_eq!(app.state.screen(), &Screen::Notifications);
        assert_eq!(passes, 2, "the half-drawn pass is thrown away and drawn again");
        assert!(
            vertices >= resting,
            "the frame that opens the sheet still shows the page ({vertices} < {resting})"
        );
    }

    #[test]
    fn app_reapplies_when_theme_resolution_changes() {
        let ctx = egui::Context::default();
        let mut app = fresh_app("theme");
        assert_eq!(app.state.theme_choice(), ThemeChoice::System);

        report_system_theme(&ctx, egui::Theme::Light);
        app.apply_theme(&ctx);
        assert_eq!(app.applied_theme, Some(egui::Theme::Light));
        assert!(!theme::is_dark());

        // An explicit choice applies on the next frame, as Settings does.
        app.state.set_theme(ThemeChoice::Dark);
        app.apply_theme(&ctx);
        assert_eq!(app.applied_theme, Some(egui::Theme::Dark));
        assert!(theme::is_dark());

        // Back to System while the OS reports dark keeps the dark palette.
        report_system_theme(&ctx, egui::Theme::Dark);
        app.state.set_theme(ThemeChoice::System);
        app.apply_theme(&ctx);
        assert_eq!(app.applied_theme, Some(egui::Theme::Dark));
        assert!(theme::is_dark());

        // The OS switches to light: still `System`, but the resolved theme
        // changes, so the app must reapply the light palette.
        report_system_theme(&ctx, egui::Theme::Light);
        app.apply_theme(&ctx);
        assert_eq!(app.applied_theme, Some(egui::Theme::Light));
        assert!(!theme::is_dark());
    }

    #[test]
    fn app_applies_a_custom_palette_and_repaints_when_it_changes() {
        let ctx = egui::Context::default();
        let mut app = fresh_app("custom-palette");
        report_system_theme(&ctx, egui::Theme::Light);

        let first = egui::Color32::from_rgb(0x12, 0x34, 0x56);
        app.set_custom_palette(theme::CustomPalette {
            light: theme::PaletteOverrides {
                primary: Some(first),
                ..Default::default()
            },
            ..Default::default()
        });
        app.apply_theme(&ctx);
        assert_eq!(theme::primary(), first);
        assert_eq!(app.applied_custom, app.host_palette.unwrap());

        let second = egui::Color32::from_rgb(0x65, 0x43, 0x21);
        app.set_custom_palette(theme::CustomPalette {
            light: theme::PaletteOverrides {
                primary: Some(second),
                ..Default::default()
            },
            ..Default::default()
        });
        app.apply_theme(&ctx);
        assert_eq!(theme::primary(), second);
        assert_eq!(app.applied_custom, app.host_palette.unwrap());
    }

    #[test]
    fn app_applies_the_color_theme_selected_in_settings() {
        let ctx = egui::Context::default();
        let mut app = fresh_app("color-theme");
        report_system_theme(&ctx, egui::Theme::Light);
        app.apply_theme(&ctx);
        assert_eq!(
            theme::primary(),
            egui::Color32::from_rgb(0x5b, 0x3f, 0xc4),
            "a fresh app starts on Classic"
        );

        app.state.set_color_theme("cobalt", "Cobalt");
        app.apply_theme(&ctx);
        assert_eq!(
            theme::primary(),
            egui::Color32::from_rgb(0x1c, 0x3f, 0xaa),
            "Cobalt's light primary is applied"
        );

        app.state.set_color_theme("azure_sky", "Azure Sky");
        app.apply_theme(&ctx);
        assert_eq!(
            theme::primary(),
            egui::Color32::from_rgb(0x08, 0x52, 0xa0),
            "switching themes re-applies without a restart"
        );

        app.state.set_color_theme("forest", "Forest");
        app.apply_theme(&ctx);
        assert_eq!(theme::primary(), egui::Color32::from_rgb(0x22, 0x64, 0x40));

        report_system_theme(&ctx, egui::Theme::Dark);
        app.apply_theme(&ctx);
        assert_eq!(theme::primary(), egui::Color32::from_rgb(0x85, 0xcc, 0x98));

        report_system_theme(&ctx, egui::Theme::Light);
        app.state.set_color_theme("classic", "Classic");
        app.apply_theme(&ctx);
        assert_eq!(
            theme::primary(),
            egui::Color32::from_rgb(0x5b, 0x3f, 0xc4),
            "Classic restores the built-in primary"
        );
    }

    fn run_with_browser_back(ctx: &egui::Context, app: &mut NpgoApp) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(430.0, 900.0),
            )),
            events: vec![egui::Event::Key {
                key: egui::Key::BrowserBack,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.handle_back(ui.ctx()));
        output.textures_delta.clear();
    }

    #[test]
    fn browser_back_navigates_back_through_history() {
        let ctx = egui::Context::default();
        let mut app = NpgoApp::new(None);
        app.state.set_screen_fixture(Screen::Home);
        app.state.navigate(Screen::Settings);
        assert_eq!(app.state.screen(), &Screen::Settings);

        run_with_browser_back(&ctx, &mut app);
        assert_eq!(app.state.screen(), &Screen::Home);
    }

    #[test]
    fn browser_back_dismisses_an_overlay_before_navigating() {
        let ctx = egui::Context::default();
        let mut app = NpgoApp::new(None);
        app.state.set_screen_fixture(Screen::Home);
        app.state.navigate(Screen::Timetable);
        app.state.open_import_modal();

        run_with_browser_back(&ctx, &mut app);
        assert!(!app.state.import_open(), "overlay closes first");
        assert_eq!(
            app.state.screen(),
            &Screen::Timetable,
            "history is untouched"
        );
    }

    #[cfg(not(feature = "custom-ui"))]
    #[test]
    fn default_build_has_no_registered_overrides() {
        let app = NpgoApp::new(None);
        assert!(app.overrides.is_empty());
    }

    #[cfg(feature = "custom-ui")]
    fn fresh_state(tag: &str) -> AppState {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("apprewrite-app-custom-{tag}-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        AppState::new(Some(dir))
    }

    #[cfg(feature = "custom-ui")]
    fn run_registry(
        registry: &mut OverrideRegistry,
        state: &mut AppState,
        screen: Screen,
        default_calls: &mut usize,
    ) {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(430.0, 900.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let mut cx = UiContext {
                service: &mut *state,
                palette: theme::palette(),
            };
            registry.dispatch(&screen, ui, &mut cx, |_, _, _| {
                *default_calls += 1;
                None
            });
        });
        output.textures_delta.clear();
    }

    #[cfg(feature = "custom-ui")]
    #[test]
    fn custom_ui_registers_and_claims_exams() {
        let mut registry = OverrideRegistry::new();
        apprewrite_ui_custom::register(&mut registry);
        assert!(!registry.is_empty());

        let mut state = fresh_state("exams");
        state.set_screen_fixture(Screen::Exams);
        let mut default_calls = 0;
        run_registry(&mut registry, &mut state, Screen::Exams, &mut default_calls);

        assert_eq!(default_calls, 0, "the custom body claims Exams");
        assert_eq!(state.screen(), &Screen::Exams);
    }

    #[cfg(feature = "custom-ui")]
    #[test]
    fn custom_ui_declines_non_overridden_screens() {
        let mut registry = OverrideRegistry::new();
        apprewrite_ui_custom::register(&mut registry);

        let mut state = fresh_state("fallback");
        state.set_screen_fixture(Screen::Timetable);
        let mut default_calls = 0;
        run_registry(
            &mut registry,
            &mut state,
            Screen::Timetable,
            &mut default_calls,
        );

        assert_eq!(default_calls, 1, "default body runs for a declined route");
        assert_eq!(state.screen(), &Screen::Timetable);
    }

    #[test]
    fn the_notifications_sheet_travels_all_the_way_off_the_screen() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |_ui| {});
        output.textures_delta.clear();
        let page = egui::vec2(402.0, 700.0);
        let reach = sheet_reach(&ctx, page);
        // The sheet sits below the status bar, so the page's own height is not enough.
        assert!(reach >= ctx.viewport_rect().height());
        assert!(reach >= page.y);
    }
}
