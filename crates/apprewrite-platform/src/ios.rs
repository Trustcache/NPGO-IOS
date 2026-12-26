//! iOS platform helpers. Bridges to Swift/UIKit/WebKit/AVFoundation/UserNotifications
//! via a narrow C ABI (`npgo_ios_*`).

use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use crate::scan::ScanOptions;
use crate::{NativeSettingsStyle, GlassBackdrop, GlassButton, GlassPill, GlassSegments, GlassSlider, GlassSwitch, Haptic, GlassSymbol, SymbolBitmap, Insets, NativeNav, PlannedReminder, SSO_CALLBACK_PACKAGE, SSO_PACKAGE, SsoCallback, StoredWebSession, WebSession};

unsafe extern "C" {
    fn npgo_ios_log(level: i32, tag: *const c_char, msg: *const c_char);
    fn npgo_ios_data_dir() -> *mut c_char;
    fn npgo_ios_cache_dir() -> *mut c_char;
    fn npgo_ios_free_string(ptr: *mut c_char);
    fn npgo_ios_app_version_code() -> u64;
    fn npgo_ios_window_insets(
        left: *mut i32,
        top: *mut i32,
        right: *mut i32,
        bottom: *mut i32,
    );
    fn npgo_ios_ime_inset() -> i32;
    fn npgo_ios_system_dark_mode() -> i32;
    fn npgo_ios_set_system_bars_dark(dark: bool);
    fn npgo_ios_system_animations_enabled() -> bool;
    fn npgo_ios_copy_to_clipboard(text: *const c_char) -> bool;
    fn npgo_ios_open_url(url: *const c_char) -> bool;
    fn npgo_ios_pick_splash_gif() -> bool;
    fn npgo_ios_reset_splash_gif() -> bool;
    fn npgo_ios_pick_mc_file(ticket: i64) -> bool;
    fn npgo_ios_save_mc_file(
        ticket: i64,
        name: *const c_char,
        mime: *const c_char,
        bytes: *const u8,
        len: usize,
    ) -> bool;
    fn npgo_ios_open_sso(
        url: *const c_char,
        auto_login: bool,
        silent: bool,
        clear_npgo: bool,
    ) -> bool;
    fn npgo_ios_start_background_refresh(url: *const c_char);
    fn npgo_ios_cancel_background_refresh();
    fn npgo_ios_stored_npgo_cookies() -> *mut c_char;
    fn npgo_ios_widget_publish(json: *const c_char);
    fn npgo_ios_class_countdown(json: *const c_char);
    fn npgo_ios_share_timetable(json: *const c_char);
    fn npgo_ios_sync_deadline_reminders(json: *const c_char) -> bool;
    fn npgo_ios_plan_leave_by(json: *const c_char);
    fn npgo_ios_clear_npgo_session_cookies() -> bool;
    fn npgo_ios_restore_npgo_session_cookies(header: *const c_char) -> bool;
    fn npgo_ios_export_identity_cookies() -> *mut c_char;
    fn npgo_ios_restore_identity_cookies(snapshot: *const c_char) -> bool;
    fn npgo_ios_sync_ipl_reminders(payload_json: *const c_char) -> bool;
    fn npgo_ios_clear_ipl_reminders() -> bool;
    fn npgo_ios_request_notification_permission() -> bool;
    fn npgo_ios_start_scan(enhanced: bool, speedup_cam: bool, zoom_level: i32) -> bool;
    fn npgo_ios_set_glass_buttons(buttons: *const RawGlassButton, count: i32, dark: bool);
    fn npgo_ios_set_glass_refraction(percent: i32);
    fn npgo_ios_set_glass_switches(switches: *const RawGlassSwitch, count: i32, dark: bool);
    fn npgo_ios_set_sync_present(on: bool);
    fn npgo_ios_open_native_settings(json: *const c_char);
    fn npgo_ios_update_native_settings(json: *const c_char);
    fn npgo_ios_close_native_settings();
    fn npgo_ios_open_native_sheet(json: *const c_char);
    fn npgo_ios_update_native_sheet(json: *const c_char);
    fn npgo_ios_close_native_sheet();
    fn npgo_ios_pop_native_settings() -> bool;
    fn npgo_ios_set_native_settings_preview(data: *const u8, len: usize, key: u64);
    fn npgo_ios_native_settings_style(
        dark: bool,
        primary: u32,
        background: u32,
        surface: u32,
        text: u32,
        muted: u32,
        divider: u32,
    );
    fn npgo_ios_set_glass_pills(pills: *const RawGlassPill, count: i32, accent: u32, dark: bool);
    fn npgo_ios_set_glass_sliders(
        sliders: *const RawGlassSlider,
        count: i32,
        accent: u32,
        dark: bool,
    );
    fn npgo_ios_set_glass_backdrop(
        visible: bool,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        dark: bool,
    );
    fn npgo_ios_set_haptics_enabled(enabled: bool);
    fn npgo_ios_set_haptics_strength(percent: i32);
    fn npgo_ios_set_ui_prefs(pair_gap_millis: i32, map_default_mode: i32, map_app: i32);
    fn npgo_ios_set_face_id_lock(enabled: bool);
    fn npgo_ios_pick_profile_picture() -> bool;
    fn npgo_ios_remove_profile_picture() -> bool;
    fn npgo_ios_show_library(visible: bool, dark: bool);
    fn npgo_ios_haptic(kind: i32);
    fn npgo_ios_system_font(buffer: *mut u8, capacity: usize) -> usize;
    #[allow(clippy::too_many_arguments)]
    fn npgo_ios_render_symbol(
        name: *const c_char,
        point_size: f32,
        weight: i32,
        scale: f32,
        buffer: *mut u8,
        capacity: usize,
        out_width: *mut i32,
        out_height: *mut i32,
    ) -> bool;
    fn npgo_ios_set_swipe_back_enabled(enabled: bool);
    fn npgo_ios_set_glass_behind_clip(active: bool, left: f32, top: f32, right: f32, bottom: f32);
    fn npgo_ios_set_glass_segments(
        segments: *const RawGlassSegments,
        count: i32,
        accent: u32,
        dark: bool,
    );
    #[allow(clippy::too_many_arguments)]
    fn npgo_ios_set_native_nav(
        visible: bool,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        selected: i32,
        unread: i32,
        accent: u32,
        muted: u32,
        dark: bool,
        clip_y: f32,
    );
}

static INITIALISED: AtomicBool = AtomicBool::new(false);
static CALLBACK: Mutex<Option<SsoCallback>> = Mutex::new(None);
static WEB_SESSION: Mutex<Option<WebSession>> = Mutex::new(None);
static SSO_CANCELLED: Mutex<bool> = Mutex::new(false);
static RESUMED: AtomicBool = AtomicBool::new(false);
static SPLASH_GIF_CHANGED: AtomicBool = AtomicBool::new(false);
static PROFILE_PICTURE_CHANGED: AtomicBool = AtomicBool::new(false);
static MC_TICKET: AtomicI64 = AtomicI64::new(1);
static MC_PICK: Mutex<Option<(i64, super::McPick)>> = Mutex::new(None);
static MC_SAVE_TICKET: AtomicI64 = AtomicI64::new(1);
static MC_SAVE: Mutex<Option<(i64, super::McSaveResult)>> = Mutex::new(None);

pub fn init() {
    INITIALISED.store(true, Ordering::Release);
}

pub fn log_message(level: i32, tag: &str, message: &str) {
    let Ok(tag_c) = CString::new(tag) else {
        return;
    };
    let Ok(msg_c) = CString::new(message.replace('\0', " ")) else {
        return;
    };
    unsafe {
        npgo_ios_log(level, tag_c.as_ptr(), msg_c.as_ptr());
    }
}

fn take_owned_c_string(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let text = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    unsafe { npgo_ios_free_string(ptr) };
    Some(text)
}

pub fn data_dir() -> Option<PathBuf> {
    take_owned_c_string(unsafe { npgo_ios_data_dir() })
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub fn cache_dir() -> Option<PathBuf> {
    take_owned_c_string(unsafe { npgo_ios_cache_dir() })
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub fn app_version_code() -> u64 {
    unsafe { npgo_ios_app_version_code() }
}

pub fn window_insets() -> Insets {
    let mut left = 0;
    let mut top = 0;
    let mut right = 0;
    let mut bottom = 0;
    unsafe {
        npgo_ios_window_insets(&mut left, &mut top, &mut right, &mut bottom);
    }
    Insets {
        left,
        top,
        right,
        bottom,
    }
}

pub fn ime_inset() -> i32 {
    unsafe { npgo_ios_ime_inset() }
}

pub fn system_dark_mode() -> Option<bool> {
    match unsafe { npgo_ios_system_dark_mode() } {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

pub fn set_system_bars_dark(dark: bool) -> Result<(), String> {
    unsafe { npgo_ios_set_system_bars_dark(dark) };
    Ok(())
}

pub fn system_animations_enabled() -> bool {
    unsafe { npgo_ios_system_animations_enabled() }
}

pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let c_text = CString::new(text).map_err(|_| "clipboard text contains NUL".to_owned())?;
    if unsafe { npgo_ios_copy_to_clipboard(c_text.as_ptr()) } {
        Ok(())
    } else {
        Err("iOS pasteboard unavailable".to_owned())
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    let c_url = CString::new(url).map_err(|_| "invalid URL".to_owned())?;
    if unsafe { npgo_ios_open_url(c_url.as_ptr()) } {
        Ok(())
    } else {
        Err("Could not open URL in Safari".to_owned())
    }
}

pub fn pick_splash_gif() -> Result<(), String> {
    if unsafe { npgo_ios_pick_splash_gif() } {
        Ok(())
    } else {
        Err("Could not open the iOS file picker.".to_owned())
    }
}

pub fn reset_splash_gif() -> Result<(), String> {
    if unsafe { npgo_ios_reset_splash_gif() } {
        Ok(())
    } else {
        Err("Could not reset custom splash.".to_owned())
    }
}

pub fn pick_mc_file() -> Result<i64, &'static str> {
    const ERROR: &str = "Could not open the iOS document picker.";
    let ticket = MC_TICKET.fetch_add(1, Ordering::Relaxed);
    if unsafe { npgo_ios_pick_mc_file(ticket) } {
        Ok(ticket)
    } else {
        Err(ERROR)
    }
}

pub fn take_mc_pick() -> Option<(i64, super::McPick)> {
    MC_PICK.lock().ok()?.take()
}

pub fn save_mc_file(name: &str, mime: &str, bytes: &[u8]) -> Result<i64, String> {
    const ERROR: &str = "Could not open the iOS share/save sheet.";
    let ticket = MC_SAVE_TICKET.fetch_add(1, Ordering::Relaxed);
    let c_name = CString::new(name).unwrap_or_else(|_| CString::new("medical-certificate").unwrap());
    let c_mime =
        CString::new(mime).unwrap_or_else(|_| CString::new("application/octet-stream").unwrap());
    let ok = unsafe {
        npgo_ios_save_mc_file(
            ticket,
            c_name.as_ptr(),
            c_mime.as_ptr(),
            bytes.as_ptr(),
            bytes.len(),
        )
    };
    if ok {
        Ok(ticket)
    } else {
        Err(ERROR.to_owned())
    }
}

pub fn take_mc_saved() -> Option<(i64, super::McSaveResult)> {
    MC_SAVE.lock().ok()?.take()
}

pub fn open_sso(url: &str, _render_mode: &str) -> Result<(), String> {
    let c_url = CString::new(url).map_err(|_| "invalid SSO URL".to_owned())?;
    if unsafe { npgo_ios_open_sso(c_url.as_ptr(), false, false, false) } {
        Ok(())
    } else {
        Err("Could not open sign-in sheet.".to_owned())
    }
}

pub fn open_sso_auto(url: &str, auto_login: bool, _render_mode: &str) -> Result<(), String> {
    let c_url = CString::new(url).map_err(|_| "invalid SSO URL".to_owned())?;
    if auto_login {
        unsafe { npgo_ios_start_background_refresh(c_url.as_ptr()) };
        return Ok(());
    }
    if unsafe { npgo_ios_open_sso(c_url.as_ptr(), false, false, true) } {
        Ok(())
    } else {
        Err("Could not open sign-in sheet.".to_owned())
    }
}

pub fn cancel_background_refresh() {
    unsafe { npgo_ios_cancel_background_refresh() };
}

pub fn stored_web_session_probe() -> StoredWebSession {
    if !INITIALISED.load(Ordering::Acquire) {
        return StoredWebSession::NoPlatformHandle;
    }
    let Some(cookies) = take_owned_c_string(unsafe { npgo_ios_stored_npgo_cookies() }) else {
        return StoredWebSession::EmptyJar;
    };
    if cookies.trim().is_empty() {
        StoredWebSession::EmptyJar
    } else if !cookies.contains(crate::NPGO_SESSION_COOKIE) {
        StoredWebSession::CookieNames(crate::cookie_names(&cookies))
    } else {
        StoredWebSession::Found(WebSession {
            cookies,
            url: String::new(),
            name: None,
        })
    }
}

/// Write the widget snapshot where the widgets can read it and ask them to redraw.
pub fn publish_widget_snapshot(json: &str) {
    let Ok(text) = CString::new(json) else {
        return;
    };
    unsafe { npgo_ios_widget_publish(text.as_ptr()) };
}

/// Hand Swift the class countdown (JSON), or an empty string to end it.
pub fn set_class_countdown(json: &str) {
    let Ok(text) = CString::new(json) else {
        return;
    };
    unsafe { npgo_ios_class_countdown(text.as_ptr()) };
}

/// Open the share sheet with a picture of the week (see the app's `share_json`).
pub fn share_timetable(json: &str) {
    let Ok(text) = CString::new(json) else {
        return;
    };
    unsafe { npgo_ios_share_timetable(text.as_ptr()) };
}

pub fn plan_leave_by(json: &str) {
    let Ok(text) = CString::new(json) else {
        return;
    };
    unsafe { npgo_ios_plan_leave_by(text.as_ptr()) };
}

pub fn start_web_session_probe() -> super::WebSessionProbe {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("npgo-cookie-probe".to_owned())
        .spawn(move || {
            let _ = tx.send(stored_web_session_probe());
            super::wake_ui();
        });
    super::WebSessionProbe::from_receiver(rx)
}

pub fn clear_apprewrite_auth_cookies() -> Result<bool, String> {
    Ok(unsafe { npgo_ios_clear_npgo_session_cookies() })
}

pub fn restore_apprewrite_auth_cookies(header: &str) -> Result<bool, String> {
    let c_header = CString::new(header).map_err(|_| "invalid cookie header".to_owned())?;
    Ok(unsafe { npgo_ios_restore_npgo_session_cookies(c_header.as_ptr()) })
}

pub fn export_identity_cookies() -> Result<String, String> {
    Ok(take_owned_c_string(unsafe { npgo_ios_export_identity_cookies() }).unwrap_or_default())
}

pub fn restore_identity_cookies(snapshot: &str) -> Result<bool, String> {
    let c_snapshot = CString::new(snapshot).map_err(|_| "invalid identity snapshot".to_owned())?;
    Ok(unsafe { npgo_ios_restore_identity_cookies(c_snapshot.as_ptr()) })
}

pub fn sync_ipl_reminders(reminders: &[PlannedReminder]) -> Result<(), String> {
    let payload = crate::payload_json(reminders);
    let c_payload = CString::new(payload).map_err(|_| "invalid reminder payload".to_owned())?;
    if unsafe { npgo_ios_sync_ipl_reminders(c_payload.as_ptr()) } {
        Ok(())
    } else {
        Err("Could not schedule iOS local notifications".to_owned())
    }
}

/// Replace the deadline reminders (see the app's `deadline_reminders`) with `reminders`.
pub fn sync_deadline_reminders(reminders: &[PlannedReminder]) -> Result<(), String> {
    let payload = crate::payload_json(reminders);
    let c_payload = CString::new(payload).map_err(|_| "invalid reminder payload".to_owned())?;
    if unsafe { npgo_ios_sync_deadline_reminders(c_payload.as_ptr()) } {
        Ok(())
    } else {
        Err("Could not schedule deadline reminders".to_owned())
    }
}

pub fn clear_ipl_reminders() -> Result<(), String> {
    if unsafe { npgo_ios_clear_ipl_reminders() } {
        Ok(())
    } else {
        Err("Could not clear iOS local notifications".to_owned())
    }
}

pub fn request_notification_permission() -> Result<(), String> {
    if unsafe { npgo_ios_request_notification_permission() } {
        Ok(())
    } else {
        Err("Could not request iOS notification permission".to_owned())
    }
}

pub fn start_scan(options: ScanOptions) -> Result<(), String> {
    crate::scan::set_speedup_flags(options);
    crate::scan::clear_scan_result();
    if unsafe { npgo_ios_start_scan(
            options.enhanced_detection,
            options.speedup_cam,
            i32::from(options.zoom_level),
        ) } {
        Ok(())
    } else {
        Err("Could not open the iOS camera scanner.".to_owned())
    }
}

/// iOS does not allow direct APK/IPA installation via PackageInstaller.
pub fn install_apk(_path: &str) -> Result<(), String> {
    Err("Direct in-app package installation is not supported on iOS; open the release page to download the IPA for sideloading.".to_owned())
}

pub fn can_install_packages() -> bool {
    false
}

pub fn open_install_permission_settings() {}

pub fn take_back_pressed() -> bool {
    false
}

pub fn take_resumed() -> bool {
    RESUMED.swap(false, Ordering::AcqRel)
}

pub fn take_splash_gif_changed() -> bool {
    SPLASH_GIF_CHANGED.swap(false, Ordering::AcqRel)
}

pub fn take_sso_cancelled() -> bool {
    match SSO_CANCELLED.lock() {
        Ok(mut slot) => std::mem::replace(&mut *slot, false),
        Err(poisoned) => std::mem::replace(&mut *poisoned.into_inner(), false),
    }
}

pub fn take_web_session() -> Option<WebSession> {
    match WEB_SESSION.lock() {
        Ok(mut slot) => slot.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

pub fn clear_web_session() {
    match WEB_SESSION.lock() {
        Ok(mut slot) => *slot = None,
        Err(poisoned) => *poisoned.into_inner() = None,
    }
}

pub fn take_sso_callback() -> Option<SsoCallback> {
    match CALLBACK.lock() {
        Ok(mut slot) => slot.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

pub fn clear_sso_callback() {
    match CALLBACK.lock() {
        Ok(mut slot) => *slot = None,
        Err(poisoned) => *poisoned.into_inner() = None,
    }
}

fn store_callback(uri: &str, cookies: &str) {
    let is_callback = uri.starts_with(&format!("{SSO_CALLBACK_PACKAGE}://"))
        || uri.starts_with(&format!("{SSO_PACKAGE}://"));
    if !is_callback {
        return;
    }
    let callback = SsoCallback {
        uri: uri.to_owned(),
        cookies: cookies.to_owned(),
    };
    match CALLBACK.lock() {
        Ok(mut slot) => *slot = Some(callback),
        Err(poisoned) => *poisoned.into_inner() = Some(callback),
    }
    super::wake_ui();
}

unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
}

// --- Callbacks invoked from Swift / Objective-C ---

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_resumed() {
    RESUMED.store(true, Ordering::Release);
    super::wake_ui();
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_insets_or_theme_changed() {
    super::wake_ui();
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_open_url(uri: *const c_char) {
    let uri_text = unsafe { cstr_to_string(uri) };
    if uri_text.is_empty() {
        return;
    }
    // A widget's Scan button.
    if uri_text.eq_ignore_ascii_case(&format!("{SSO_PACKAGE}://scan")) {
        super::request_scan();
        return;
    }
    // A "leave by" notification, or "Next class" in iPhone search: Home, where the countdown is.
    if uri_text.eq_ignore_ascii_case(&format!("{SSO_PACKAGE}://home"))
        || uri_text.eq_ignore_ascii_case(&format!("{SSO_PACKAGE}://nextclass"))
    {
        super::request_home();
        return;
    }
    // A module tapped in iPhone search.
    if let Some(id) = uri_text.strip_prefix(&format!("{SSO_PACKAGE}://module/")) {
        super::request_module(id);
        return;
    }
    // Siri shortcuts that open a page of the app.
    for (name, page) in [("deadlines", "deadlines"), ("gpa", "gpa")] {
        if uri_text.eq_ignore_ascii_case(&format!("{SSO_PACKAGE}://{name}")) {
            super::request_destination(page);
            return;
        }
    }
    // The Action Button's "Show Student Barcode".
    if uri_text.eq_ignore_ascii_case(&format!("{SSO_PACKAGE}://barcode")) {
        super::request_barcode();
        return;
    }
    if uri_text.starts_with(&format!("{SSO_PACKAGE}://")) {
        store_callback(&uri_text, "");
    } else if crate::scan::parse_attendance_qr(&uri_text).is_ok() {
        crate::scan::accept_external_scan(&uri_text);
        super::wake_ui();
    }
}

/// Swift's plan for the "leave by" notifications: a JSON array.
#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_leave_plan(json: *const c_char) {
    let text = unsafe { cstr_to_string(json) };
    super::set_leave_plan(&text);
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_sso_callback(uri: *const c_char, cookies: *const c_char) {
    let uri_text = unsafe { cstr_to_string(uri) };
    let cookie_text = unsafe { cstr_to_string(cookies) };
    store_callback(&uri_text, &cookie_text);
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_web_session(
    cookies: *const c_char,
    url: *const c_char,
    name: *const c_char,
) {
    let cookie_text = unsafe { cstr_to_string(cookies) };
    if cookie_text.trim().is_empty() {
        return;
    }
    let url_text = unsafe { cstr_to_string(url) };
    let name_text = unsafe { cstr_to_string(name) };
    let name = if name_text.trim().is_empty() {
        None
    } else {
        Some(name_text.trim().to_owned())
    };
    let session = WebSession {
        cookies: cookie_text,
        url: url_text,
        name,
    };
    match WEB_SESSION.lock() {
        Ok(mut slot) => *slot = Some(session),
        Err(poisoned) => *poisoned.into_inner() = Some(session),
    }
    super::wake_ui();
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_sso_cancelled() {
    match SSO_CANCELLED.lock() {
        Ok(mut slot) => *slot = true,
        Err(poisoned) => *poisoned.into_inner() = true,
    }
    super::wake_ui();
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_profile_picture_changed() {
    PROFILE_PICTURE_CHANGED.store(true, Ordering::Release);
    super::wake_ui();
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_splash_gif_changed() {
    SPLASH_GIF_CHANGED.store(true, Ordering::Release);
    super::wake_ui();
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_mc_picked(
    ticket: i64,
    status: i32,
    name: *const c_char,
    bytes: *const u8,
    len: usize,
) {
    const READ_ERROR: &str = "Could not read the selected attachment.";
    const SIZE_ERROR: &str = "Choose a non-empty file up to 2 MB.";
    let result = match status {
        0 => None,
        1 if !name.is_null() && !bytes.is_null() && (1..=2 * 1024 * 1024).contains(&len) => {
            let file_name = unsafe { cstr_to_string(name) };
            let data = unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec();
            Some(Ok((file_name, data)))
        }
        1 | 2 => Some(Err(SIZE_ERROR)),
        3 => Some(Err("Could not open the iOS document picker.")),
        _ => Some(Err(READ_ERROR)),
    };
    if let Ok(mut slot) = MC_PICK.lock() {
        if slot.as_ref().is_none_or(|(prev, _)| ticket >= *prev) {
            *slot = Some((ticket, result));
        }
    }
    super::wake_ui();
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_mc_saved(ticket: i64, status: i32) {
    let result = match status {
        1 => super::McSaveResult::Saved,
        2 => super::McSaveResult::Failed,
        _ => super::McSaveResult::Cancelled,
    };
    if let Ok(mut slot) = MC_SAVE.lock() {
        if slot.as_ref().is_none_or(|(prev, _)| ticket >= *prev) {
            *slot = Some((ticket, result));
        }
    }
    super::wake_ui();
}

// --- Native (Liquid Glass) bottom bar -------------------------------------------

/// Tab the user tapped on the native bar, or -1.
static NAV_TAP: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

fn pack_rgba(c: [u8; 4]) -> u32 {
    (u32::from(c[0]) << 24) | (u32::from(c[1]) << 16) | (u32::from(c[2]) << 8) | u32::from(c[3])
}

/// Show/update the native bar (`Some`) or hide it (`None`). Call from the UI thread each frame.
pub fn set_native_nav(state: Option<NativeNav>) {
    match state {
        Some(nav) => unsafe {
            npgo_ios_set_native_nav(
                true,
                nav.x,
                nav.y,
                nav.width,
                nav.height,
                nav.selected.map_or(-1, |i| i as i32),
                nav.unread.min(i32::MAX as usize) as i32,
                pack_rgba(nav.accent),
                pack_rgba(nav.muted),
                nav.dark,
                nav.clip_y,
            )
        },
        None => unsafe { npgo_ios_set_native_nav(false, 0.0, 0.0, 0.0, 0.0, -1, 0, 0, 0, false, 100_000.0) },
    }
}

/// The tab index tapped on the native bar since the last call.
pub fn take_native_nav_tap() -> Option<usize> {
    let tapped = NAV_TAP.swap(-1, Ordering::AcqRel);
    usize::try_from(tapped).ok()
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_nav_tap(index: i32) {
    NAV_TAP.store(index, Ordering::Release);
    super::wake_ui();
}

// --- Native glass buttons ----------------------------------------------------------

/// Mirrors `NpgoGlassButton` in `npgo_bridge.h`.
#[repr(C)]
struct RawGlassButton {
    id: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    alpha: f32,
    badge: i32,
    symbol: *const std::os::raw::c_char,
}

fn symbol_name(symbol: GlassSymbol) -> &'static std::ffi::CStr {
    match symbol {
        GlassSymbol::Back => c"chevron.left",
        GlassSymbol::Refresh => c"arrow.clockwise",
        GlassSymbol::Bell => c"bell",
        GlassSymbol::More => c"ellipsis",
        GlassSymbol::Close => c"xmark",
        GlassSymbol::Scan => c"qrcode.viewfinder",
    }
}

/// Replace the set of floating glass buttons (an empty slice removes them all).
/// Call once per frame from the UI thread.
pub fn set_glass_buttons(buttons: &[GlassButton], dark: bool) {
    let raw: Vec<RawGlassButton> = buttons
        .iter()
        .map(|b| RawGlassButton {
            id: b.id,
            x: b.x,
            y: b.y,
            width: b.width,
            height: b.height,
            alpha: b.alpha.clamp(-1.0, 1.0),
            badge: b.badge.min(i32::MAX as u32) as i32,
            symbol: symbol_name(b.symbol).as_ptr(),
        })
        .collect();
    // SAFETY: `raw` and the static symbol names outlive the call; Swift copies what it keeps.
    unsafe { npgo_ios_set_glass_buttons(raw.as_ptr(), raw.len() as i32, dark) };
}

static GLASS_TAPS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Ids of the glass buttons tapped since the last call.
pub fn take_glass_taps() -> Vec<u32> {
    match GLASS_TAPS.lock() {
        Ok(mut taps) => std::mem::take(&mut *taps),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_glass_tap(id: u32) {
    match GLASS_TAPS.lock() {
        Ok(mut taps) => taps.push(id),
        Err(poisoned) => poisoned.into_inner().push(id),
    }
    super::wake_ui();
}

// --- Native glass segmented controls ---------------------------------------------

/// Mirrors `NpgoGlassSegments` in `npgo_bridge.h`.
#[repr(C)]
struct RawGlassSegments {
    id: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    alpha: f32,
    selected: i32,
    /// Segment titles joined with `\n`.
    labels: *const std::os::raw::c_char,
}

/// The uncovered part of the screen (`[left, top, right, bottom]`, points) while a page behind
/// the front one is drawn; `None` otherwise. Native controls flagged "behind" (negative alpha)
/// are clipped to it.
pub fn set_glass_behind_clip(clip: Option<[f32; 4]>) {
    let [left, top, right, bottom] = clip.unwrap_or([0.0; 4]);
    // SAFETY: plain values.
    unsafe { npgo_ios_set_glass_behind_clip(clip.is_some(), left, top, right, bottom) };
}

/// Replace the set of floating glass segmented controls (empty removes them all).
pub fn set_glass_segments(segments: &[GlassSegments], accent: [u8; 4], dark: bool) {
    // Titles never contain NUL; strip it anyway so the C string can always be built.
    let labels: Vec<std::ffi::CString> = segments
        .iter()
        .map(|segment| {
            let joined = segment.labels.join("\n").replace('\0', "");
            std::ffi::CString::new(joined).unwrap_or_default()
        })
        .collect();
    let raw: Vec<RawGlassSegments> = segments
        .iter()
        .zip(labels.iter())
        .map(|(segment, labels)| RawGlassSegments {
            id: segment.id,
            x: segment.x,
            y: segment.y,
            width: segment.width,
            height: segment.height,
            alpha: segment.alpha.clamp(-1.0, 1.0),
            selected: segment.selected.min(i32::MAX as usize) as i32,
            labels: labels.as_ptr(),
        })
        .collect();
    // SAFETY: `raw` and `labels` outlive the call; Swift copies what it keeps.
    unsafe { npgo_ios_set_glass_segments(raw.as_ptr(), raw.len() as i32, pack_rgba(accent), dark) };
}

static GLASS_PICKS: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());

/// `(control id, picked index)` since the last call.
pub fn take_glass_segment_picks() -> Vec<(u32, usize)> {
    match GLASS_PICKS.lock() {
        Ok(mut picks) => std::mem::take(&mut *picks),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_glass_segment(id: u32, index: i32) {
    if let Ok(index) = usize::try_from(index) {
        match GLASS_PICKS.lock() {
            Ok(mut picks) => picks.push((id, index)),
            Err(poisoned) => poisoned.into_inner().push((id, index)),
        }
        super::wake_ui();
    }
}

// --- Glass refraction and the edge-swipe back gesture -------------------------------

/// Strength of the glass lens refraction, 0 to 100 percent.
pub fn set_glass_refraction(percent: u8) {
    // SAFETY: plain integer argument; Swift applies it on the main thread.
    unsafe { npgo_ios_set_glass_refraction(i32::from(percent.min(100))) };
}

/// Arm (or disarm) the native left-edge swipe that goes back one screen.
pub fn set_swipe_back_enabled(enabled: bool) {
    // SAFETY: plain boolean argument; Swift applies it on the main thread.
    unsafe { npgo_ios_set_swipe_back_enabled(enabled) };
}

static SWIPE_EVENTS: Mutex<Vec<super::SwipeBackEvent>> = Mutex::new(Vec::new());

/// Edge-swipe steps since the last call, oldest first.
pub fn take_swipe_back_events() -> Vec<super::SwipeBackEvent> {
    match SWIPE_EVENTS.lock() {
        Ok(mut events) => std::mem::take(&mut *events),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

/// `phase`: 0 began, 1 moved, 2 committed, 3 cancelled.
#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_swipe_back(phase: i32, progress: f32, velocity: f32) {
    let phase = match phase {
        0 => super::SwipePhase::Began,
        1 => super::SwipePhase::Moved,
        2 => super::SwipePhase::Committed,
        _ => super::SwipePhase::Cancelled,
    };
    let event = super::SwipeBackEvent {
        phase,
        progress: if progress.is_finite() { progress.clamp(0.0, 1.0) } else { 0.0 },
        velocity: if velocity.is_finite() { velocity } else { 0.0 },
    };
    match SWIPE_EVENTS.lock() {
        Ok(mut events) => events.push(event),
        Err(poisoned) => poisoned.into_inner().push(event),
    }
    super::wake_ui();
}

/// How far the native Settings screen has slid in, 0 (off to the right) to 1 (in place), as
/// f32 bits. Swift reports it every frame of a push, pop or interactive swipe.
static NATIVE_PUSH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The native Settings slide in progress, 0.0 to 1.0.
pub fn native_push_progress() -> f32 {
    f32::from_bits(NATIVE_PUSH.load(std::sync::atomic::Ordering::Relaxed))
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_native_push(progress: f32) {
    let progress = if progress.is_finite() { progress.clamp(0.0, 1.0) } else { 0.0 };
    NATIVE_PUSH.store(progress.to_bits(), std::sync::atomic::Ordering::Relaxed);
    super::wake_ui();
}

// --- Native switches ------------------------------------------------------------------

/// Mirrors `NpgoGlassSwitch` in `npgo_bridge.h`.
#[repr(C)]
struct RawGlassSwitch {
    id: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    alpha: f32,
    on: i32,
}

// --- The native Settings screen ----------------------------------------------------------------

static NATIVE_SETTINGS_EVENTS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Show the native Settings screen with the given state (JSON) pushed over the page.
pub fn open_native_settings(json: &str) {
    if let Ok(text) = CString::new(json) {
        // SAFETY: the string outlives the call; Swift copies what it keeps.
        unsafe { npgo_ios_open_native_settings(text.as_ptr()) };
    }
}

/// Replace the state shown by the native Settings screen.
pub fn update_native_settings(json: &str) {
    if let Ok(text) = CString::new(json) {
        // SAFETY: as above.
        unsafe { npgo_ios_update_native_settings(text.as_ptr()) };
    }
}

/// Present the app's pop-up sheet (a system sheet) with the given content (JSON).
pub fn open_native_sheet(json: &str) {
    if let Ok(text) = CString::new(json) {
        // SAFETY: the string outlives the call; Swift copies what it keeps.
        unsafe { npgo_ios_open_native_sheet(text.as_ptr()) };
    }
}

/// Replace the content of the pop-up sheet that is showing.
pub fn update_native_sheet(json: &str) {
    if let Ok(text) = CString::new(json) {
        // SAFETY: as above.
        unsafe { npgo_ios_update_native_sheet(text.as_ptr()) };
    }
}

/// Dismiss the pop-up sheet (the app moved on without the student closing it).
pub fn close_native_sheet() {
    // SAFETY: no arguments, called on the UI thread.
    unsafe { npgo_ios_close_native_sheet() };
}

/// The picture the native Settings preview animates: GIF, PNG or JPEG bytes, and a key that
/// changes whenever the bytes do.
pub fn set_native_settings_preview(bytes: &[u8], key: u64) {
    // SAFETY: the buffer outlives the call; Swift copies it before returning.
    unsafe { npgo_ios_set_native_settings_preview(bytes.as_ptr(), bytes.len(), key) };
}

/// Remove the native Settings screen without animation.
pub fn close_native_settings() {
    // SAFETY: no arguments, called on the UI thread.
    unsafe { npgo_ios_close_native_settings() };
}

/// Slide the native Settings screens away to the page they were opened from. Returns whether
/// the slide started; when it did, Swift reports "closed" once the page underneath is back.
pub fn pop_native_settings() -> bool {
    // SAFETY: no arguments, called on the UI thread.
    unsafe { npgo_ios_pop_native_settings() }
}

/// Give the native Settings screen the app's theme colours.
pub fn set_native_settings_style(style: NativeSettingsStyle) {
    // SAFETY: plain values, called on the UI thread.
    unsafe {
        npgo_ios_native_settings_style(
            style.dark,
            style.primary,
            style.background,
            style.surface,
            style.text,
            style.muted,
            style.divider,
        )
    };
}

/// `(key, value)` changes made on the native Settings screen since the last call, oldest first.
pub fn take_native_settings_events() -> Vec<(String, String)> {
    match NATIVE_SETTINGS_EVENTS.lock() {
        Ok(mut events) => std::mem::take(&mut *events),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

/// Swift: something changed on the native Settings screen (`key`, `value` are UTF-8 strings).
///
/// # Safety
/// Both pointers must be null or point to NUL-terminated strings valid for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn npgo_ios_on_native_settings_event(key: *const c_char, value: *const c_char) {
    if key.is_null() {
        return;
    }
    // SAFETY: checked non-null; the caller guarantees NUL termination.
    let key = unsafe { CStr::from_ptr(key) }.to_string_lossy().into_owned();
    let value = if value.is_null() {
        String::new()
    } else {
        // SAFETY: as above.
        unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned()
    };
    match NATIVE_SETTINGS_EVENTS.lock() {
        Ok(mut events) => events.push((key, value)),
        Err(poisoned) => poisoned.into_inner().push((key, value)),
    }
    super::wake_ui();
}

/// Choose how the next frame reaches the screen. `true` ties it to the native glass views
/// (they move in step with the picture, at the cost of waiting for the GPU each frame); `false`
/// is the ordinary path. Call from the UI thread each frame, before drawing.
pub fn set_sync_present(on: bool) {
    // SAFETY: plain value argument, called on the UI thread.
    unsafe { npgo_ios_set_sync_present(on) };
}

/// Replace the set of native switches (an empty slice removes them all).
pub fn set_glass_switches(switches: &[GlassSwitch], dark: bool) {
    let raw: Vec<RawGlassSwitch> = switches
        .iter()
        .map(|s| RawGlassSwitch {
            id: s.id,
            x: s.x,
            y: s.y,
            width: s.width,
            height: s.height,
            alpha: s.alpha.clamp(-1.0, 1.0),
            on: i32::from(s.on),
        })
        .collect();
    // SAFETY: `raw` outlives the call; Swift copies what it keeps.
    unsafe { npgo_ios_set_glass_switches(raw.as_ptr(), raw.len() as i32, dark) };
}

static GLASS_SWITCHES: Mutex<Vec<(u32, bool)>> = Mutex::new(Vec::new());

/// `(switch id, new value)` since the last call, oldest first.
pub fn take_glass_switch_changes() -> Vec<(u32, bool)> {
    match GLASS_SWITCHES.lock() {
        Ok(mut changes) => std::mem::take(&mut *changes),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_glass_switch(id: u32, on: i32) {
    match GLASS_SWITCHES.lock() {
        Ok(mut changes) => changes.push((id, on != 0)),
        Err(poisoned) => poisoned.into_inner().push((id, on != 0)),
    }
    super::wake_ui();
}

// --- Native pills (text / menu buttons), sliders and haptics ----------------------------------

/// Mirrors `NpgoGlassPill` in `npgo_bridge.h`.
#[repr(C)]
struct RawGlassPill {
    id: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    alpha: f32,
    prominent: i32,
    label: *const c_char,
    symbol: *const c_char,
    menu: *const c_char,
}

/// Replace the set of native glass pills (an empty slice removes them all).
pub fn set_glass_pills(pills: &[GlassPill], accent: [u8; 4], dark: bool) {
    let text = |value: &str| CString::new(value.replace('\0', "")).unwrap_or_default();
    let strings: Vec<(CString, CString, CString)> = pills
        .iter()
        .map(|pill| (text(&pill.label), text(&pill.symbol), text(&pill.menu)))
        .collect();
    let raw: Vec<RawGlassPill> = pills
        .iter()
        .zip(strings.iter())
        .map(|(pill, (label, symbol, menu))| RawGlassPill {
            id: pill.id,
            x: pill.x,
            y: pill.y,
            width: pill.width,
            height: pill.height,
            alpha: pill.alpha.clamp(-1.0, 1.0),
            prominent: i32::from(pill.prominent),
            label: label.as_ptr(),
            symbol: symbol.as_ptr(),
            menu: menu.as_ptr(),
        })
        .collect();
    // SAFETY: `raw` and `strings` outlive the call; Swift copies what it keeps.
    unsafe { npgo_ios_set_glass_pills(raw.as_ptr(), raw.len() as i32, pack_rgba(accent), dark) };
}

static GLASS_MENU_PICKS: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());

/// `(pill id, picked menu index)` since the last call, oldest first.
pub fn take_glass_menu_picks() -> Vec<(u32, usize)> {
    match GLASS_MENU_PICKS.lock() {
        Ok(mut picks) => std::mem::take(&mut *picks),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_glass_menu(id: u32, index: i32) {
    if let Ok(index) = usize::try_from(index) {
        match GLASS_MENU_PICKS.lock() {
            Ok(mut picks) => picks.push((id, index)),
            Err(poisoned) => poisoned.into_inner().push((id, index)),
        }
        super::wake_ui();
    }
}

/// Mirrors `NpgoGlassSlider` in `npgo_bridge.h`.
#[repr(C)]
struct RawGlassSlider {
    id: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    alpha: f32,
    min: f32,
    max: f32,
    value: f32,
    step: f32,
}

/// Replace the set of native sliders (an empty slice removes them all).
pub fn set_glass_sliders(sliders: &[GlassSlider], accent: [u8; 4], dark: bool) {
    let raw: Vec<RawGlassSlider> = sliders
        .iter()
        .map(|s| RawGlassSlider {
            id: s.id,
            x: s.x,
            y: s.y,
            width: s.width,
            height: s.height,
            alpha: s.alpha.clamp(-1.0, 1.0),
            min: s.min,
            max: s.max,
            value: s.value,
            step: s.step.max(0.0),
        })
        .collect();
    // SAFETY: `raw` outlives the call; Swift copies what it keeps.
    unsafe { npgo_ios_set_glass_sliders(raw.as_ptr(), raw.len() as i32, pack_rgba(accent), dark) };
}

static GLASS_SLIDERS: Mutex<Vec<(u32, f32)>> = Mutex::new(Vec::new());

/// `(slider id, new value)` since the last call, oldest first.
pub fn take_glass_slider_changes() -> Vec<(u32, f32)> {
    match GLASS_SLIDERS.lock() {
        Ok(mut changes) => std::mem::take(&mut *changes),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn npgo_ios_on_glass_slider(id: u32, value: f32) {
    if !value.is_finite() {
        return;
    }
    match GLASS_SLIDERS.lock() {
        Ok(mut changes) => changes.push((id, value)),
        Err(poisoned) => poisoned.into_inner().push((id, value)),
    }
    super::wake_ui();
}

/// Show (or, with `None`, remove) the blurred backdrop behind a dialog. The rect is the
/// dialog itself, which stays sharp.
pub fn set_glass_backdrop(backdrop: Option<GlassBackdrop>, dark: bool) {
    let b = backdrop.unwrap_or(GlassBackdrop { x: 0.0, y: 0.0, width: 0.0, height: 0.0, radius: 0.0 });
    // SAFETY: plain scalar arguments.
    unsafe {
        npgo_ios_set_glass_backdrop(backdrop.is_some(), b.x, b.y, b.width, b.height, b.radius, dark)
    };
}

/// Turn haptic feedback on or off for the native controls and the tab bar.
pub fn set_haptics_enabled(enabled: bool) {
    // SAFETY: plain boolean argument.
    unsafe { npgo_ios_set_haptics_enabled(enabled) };
}

/// How strong the haptic taps are, 10 to 100 percent.
pub fn set_haptics_strength(percent: u8) {
    // SAFETY: plain integer argument.
    unsafe { npgo_ios_set_haptics_strength(i32::from(percent)) };
}

/// The pause between the two clicks of the QR hold (milliseconds) and what the campus map plans
/// by away from the campus (0 car, 1 bus / MRT).
pub fn set_ui_prefs(pair_gap_millis: u16, map_default_mode: u8, map_app: u8) {
    // SAFETY: plain integer and boolean arguments.
    unsafe { npgo_ios_set_ui_prefs(i32::from(pair_gap_millis), i32::from(map_default_mode), i32::from(map_app)) };
}

/// Ask for Face ID (or the passcode) before the app shows anything, or stop asking.
pub fn set_face_id_lock(enabled: bool) {
    // SAFETY: plain boolean argument.
    unsafe { npgo_ios_set_face_id_lock(enabled) };
}

/// Open the photo picker, then the screen where the picture is moved and zoomed inside the
/// circle. Swift saves the result and reports it with `take_profile_picture_changed`.
pub fn pick_profile_picture() -> Result<(), String> {
    // SAFETY: no arguments, called on the UI thread.
    if unsafe { npgo_ios_pick_profile_picture() } {
        Ok(())
    } else {
        Err("Could not open the photo picker.".to_owned())
    }
}

/// Delete the saved profile picture.
pub fn remove_profile_picture() {
    // SAFETY: no arguments, called on the UI thread.
    let _ = unsafe { npgo_ios_remove_profile_picture() };
}

/// True once after the profile picture was saved or removed.
pub fn take_profile_picture_changed() -> bool {
    PROFILE_PICTURE_CHANGED.swap(false, Ordering::AcqRel)
}

/// Show (or hide) the native Library page between the status bar and the tab bar.
pub fn show_native_library(visible: bool, dark: bool) {
    // SAFETY: plain values, called on the UI thread.
    unsafe { npgo_ios_show_library(visible, dark) };
}

/// Fire one haptic (does nothing while haptics are off).
pub fn haptic(kind: Haptic) {
    let code = match kind {
        Haptic::Selection => 0,
        Haptic::Light => 1,
    };
    // SAFETY: plain integer argument; Swift hops to the main thread itself.
    unsafe { npgo_ios_haptic(code) };
}

// --- System font and SF Symbols --------------------------------------------------------

/// The San Francisco system font as the bytes of a TrueType file, if iOS hands it over.
pub fn system_font() -> Option<Vec<u8>> {
    // SAFETY: a null buffer only asks for the size.
    let size = unsafe { npgo_ios_system_font(std::ptr::null_mut(), 0) };
    // A real font is far larger than a few KB and far smaller than 256 MB.
    if !(4096..=256 * 1024 * 1024).contains(&size) {
        return None;
    }
    let mut bytes = vec![0_u8; size];
    // SAFETY: `bytes` has exactly `size` writable bytes.
    let written = unsafe { npgo_ios_system_font(bytes.as_mut_ptr(), bytes.len()) };
    (written == size).then_some(bytes)
}

/// An SF Symbol drawn white on transparent, as premultiplied RGBA pixels.
pub fn render_symbol(name: &str, point_size: f32, weight: u8, scale: f32) -> Option<SymbolBitmap> {
    let name = CString::new(name).ok()?;
    let (mut width, mut height) = (0_i32, 0_i32);
    // SAFETY: a null buffer only asks for the pixel size; the out pointers are valid.
    let known = unsafe {
        npgo_ios_render_symbol(
            name.as_ptr(),
            point_size,
            i32::from(weight),
            scale,
            std::ptr::null_mut(),
            0,
            &mut width,
            &mut height,
        )
    };
    if !known || width <= 0 || height <= 0 || width > 1024 || height > 1024 {
        return None;
    }
    let mut rgba = vec![0_u8; width as usize * height as usize * 4];
    // SAFETY: `rgba` has exactly the number of bytes passed as the capacity.
    let drawn = unsafe {
        npgo_ios_render_symbol(
            name.as_ptr(),
            point_size,
            i32::from(weight),
            scale,
            rgba.as_mut_ptr(),
            rgba.len(),
            &mut width,
            &mut height,
        )
    };
    drawn.then_some(SymbolBitmap {
        width: width as usize,
        height: height as usize,
        rgba,
    })
}
