import UIKit
import WidgetKit
import WebKit
import UserNotifications
import UniformTypeIdentifiers
import os.log

@_silgen_name("npgo_objc_set_status_bar_dark")
private func npgo_objc_set_status_bar_dark(_ dark: Bool)

private let logger = OSLog(subsystem: "com.apprewrite.npgo", category: "NPGo")

private enum NpgoConstants {
    static let npgoRoot = "https://osapps.np.edu.sg/"
    static let npgoSite = "https://osapps.np.edu.sg/NPGo/"
    static let npgoHost = "osapps.np.edu.sg"
    static let authCookieNames = Set(["nr1Users", "nr2Users", "ASP.NET_SessionId", "Users.sid"])
    static let identityHosts = [
        ("https://login.microsoftonline.com/", "login.microsoftonline.com"),
        ("https://login.live.com/", "login.live.com"),
    ]
    static let splashGifFile = "splash.gif"
    static let splashGifMaxBytes = 12 * 1024 * 1024
    static let mcMaxBytes = 2 * 1024 * 1024
    static let notificationPrefix = "npgo.ipl."
    static let permissionAskedKey = "npgo_ipl_notification_permission_asked"
}

private final class KeyboardTracker {
    static let shared = KeyboardTracker()
    private(set) var keyboardHeightPx: Int32 = 0
    private var installed = false

    func ensureInstalled() {
        guard !installed else { return }
        installed = true
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(keyboardChanged(_:)),
            name: UIResponder.keyboardWillChangeFrameNotification,
            object: nil
        )
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(keyboardHidden(_:)),
            name: UIResponder.keyboardWillHideNotification,
            object: nil
        )
    }

    @objc private func keyboardChanged(_ note: Notification) {
        guard let userInfo = note.userInfo,
              let endFrame = userInfo[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else {
            return
        }
        let screenHeight = UIScreen.main.bounds.height
        let overlapPt = max(0.0, screenHeight - endFrame.origin.y)
        let scale = UIScreen.main.scale
        keyboardHeightPx = Int32((overlapPt * scale).rounded())
        npgo_ios_on_insets_or_theme_changed()
    }

    @objc private func keyboardHidden(_ note: Notification) {
        keyboardHeightPx = 0
        npgo_ios_on_insets_or_theme_changed()
    }
}

func activeKeyWindow() -> UIWindow? {
    for scene in UIApplication.shared.connectedScenes {
        guard let windowScene = scene as? UIWindowScene else { continue }
        if let key = windowScene.windows.first(where: { $0.isKeyWindow }) {
            return key
        }
        if let first = windowScene.windows.first {
            return first
        }
    }
    return UIApplication.shared.delegate?.window ?? nil
}

func topViewController() -> UIViewController? {
    var top = activeKeyWindow()?.rootViewController
    while let presented = top?.presentedViewController {
        top = presented
    }
    return top
}

func appSupportDir() -> URL? {
    let fm = FileManager.default
    if let url = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first {
        try? fm.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }
    return fm.urls(for: .documentDirectory, in: .userDomainMask).first
}

private func dupCString(_ value: String) -> UnsafeMutablePointer<CChar>? {
    return strdup(value)
}

private func onMainSync<T>(_ work: () -> T) -> T {
    if Thread.isMainThread {
        return work()
    }
    return DispatchQueue.main.sync(execute: work)
}

// MARK: - Cookie jar access
//
// WKHTTPCookieStore is asynchronous and main-thread only. The Rust UI (egui) runs ON the
// main thread inside winit's event callback, so nothing reachable from Rust may wait for
// the jar there: spinning the run loop (or blocking) re-enters winit and crashes the app.
// Main-thread callers therefore get a cached snapshot and fire-and-forget mutations;
// background threads may wait, but only for a bounded time.

private func runOnMain(_ work: @escaping () -> Void) {
    if Thread.isMainThread {
        work()
    } else {
        DispatchQueue.main.async(execute: work)
    }
}

final class CookieJarCache {
    static let shared = CookieJarCache()

    private let lock = NSLock()
    private var cookies: [HTTPCookie] = []
    /// True once the jar has been read at least once, so the snapshot can be trusted.
    private var loaded = false

    // Main thread only.
    private var observing = false
    private var pendingMutations = 0
    private var idleWaiters: [() -> Void] = []

    func snapshot() -> [HTTPCookie] {
        lock.lock()
        defer { lock.unlock() }
        return cookies
    }

    func replace(with new: [HTTPCookie]) {
        lock.lock()
        cookies = new
        loaded = true
        lock.unlock()
    }

    var isLoaded: Bool {
        lock.lock()
        defer { lock.unlock() }
        return loaded
    }

    /// Re-read the jar asynchronously. Safe from any thread and never blocks.
    func refresh(_ completion: (([HTTPCookie]) -> Void)? = nil) {
        runOnMain { [weak self] in
            WKWebsiteDataStore.default().httpCookieStore.getAllCookies { all in
                self?.replace(with: all)
                completion?(all)
            }
        }
    }

    /// Keep the cache warm: read it now and whenever the app becomes active.
    func startObserving() {
        runOnMain { [weak self] in
            guard let self, !self.observing else { return }
            self.observing = true
            NotificationCenter.default.addObserver(
                forName: UIApplication.didBecomeActiveNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                self?.refresh()
            }
            self.refresh()
        }
    }

    /// Run jar changes without blocking. `work` must call `done` once, on the main
    /// thread; a watchdog completes the change anyway if WebKit never answers.
    func mutate(_ work: @escaping (WKHTTPCookieStore, @escaping () -> Void) -> Void) {
        runOnMain { [weak self] in
            guard let self else { return }
            self.pendingMutations += 1
            var finished = false
            let finish: () -> Void = { [weak self] in
                guard let self, !finished else { return }
                finished = true
                self.pendingMutations = max(0, self.pendingMutations - 1)
                self.refresh()
                if self.pendingMutations == 0 {
                    let waiters = self.idleWaiters
                    self.idleWaiters = []
                    waiters.forEach { $0() }
                }
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 5.0, execute: finish)
            work(WKWebsiteDataStore.default().httpCookieStore, finish)
        }
    }

    /// Run `block` on the main thread once every queued jar change has landed, so a
    /// page load never races a cookie restore/clear. Falls back after 2 seconds.
    func whenSettled(_ block: @escaping () -> Void) {
        runOnMain { [weak self] in
            var ran = false
            let once: () -> Void = {
                guard !ran else { return }
                ran = true
                block()
            }
            guard let self, self.pendingMutations > 0 else {
                once()
                return
            }
            self.idleWaiters.append(once)
            DispatchQueue.main.asyncAfter(deadline: .now() + 2.0, execute: once)
        }
    }
}

/// Read the jar. Main thread: cached snapshot (a refresh is started for the next call).
/// Other threads: waits up to `timeoutSeconds` for a fresh read.
private func fetchCookiesSync(timeoutSeconds: TimeInterval = 5.0, allowCached: Bool = false) -> [HTTPCookie] {
    let cache = CookieJarCache.shared
    if Thread.isMainThread {
        cache.refresh()
        return cache.snapshot()
    }
    // A caller that polls (the launch session probe) takes the warm snapshot at once and lets
    // the refresh it starts answer the next poll, instead of waiting for WebKit every time.
    if allowCached && cache.isLoaded {
        cache.refresh()
        return cache.snapshot()
    }
    let sem = DispatchSemaphore(value: 0)
    cache.refresh { _ in sem.signal() }
    _ = sem.wait(timeout: .now() + timeoutSeconds)
    return cache.snapshot()
}

private func domainMatches(_ cookieDomain: String, host: String) -> Bool {
    let d = cookieDomain.trimmingCharacters(in: CharacterSet(charactersIn: ".")).lowercased()
    let h = host.lowercased()
    return h == d || h.hasSuffix("." + d)
}

func formatNpgoCookieHeader(from cookies: [HTTPCookie]) -> String {
    let matching = cookies.filter { domainMatches($0.domain, host: NpgoConstants.npgoHost) }
    var seen = Set<String>()
    var pairs: [String] = []
    // Prefer /NPGo scoped cookies first, then root cookies.
    let sorted = matching.sorted { lhs, rhs in
        let lPref = lhs.path.hasPrefix("/NPGo") ? 0 : 1
        let rPref = rhs.path.hasPrefix("/NPGo") ? 0 : 1
        return lPref < rPref
    }
    for cookie in sorted {
        if seen.insert(cookie.name).inserted {
            pairs.append("\(cookie.name)=\(cookie.value)")
        }
    }
    return pairs.joined(separator: "; ")
}

private final class PickerCoordinator: NSObject, UIDocumentPickerDelegate {
    enum Mode {
        case splashGif
        case mcPick(ticket: Int64)
        case mcSave(ticket: Int64, tempUrl: URL)
    }

    static var active: PickerCoordinator?
    let mode: Mode

    init(mode: Mode) {
        self.mode = mode
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        PickerCoordinator.active = nil
        switch mode {
        case .splashGif:
            guard let src = urls.first, let dir = appSupportDir() else {
                npgo_ios_on_splash_gif_changed()
                return
            }
            let accessed = src.startAccessingSecurityScopedResource()
            defer {
                if accessed { src.stopAccessingSecurityScopedResource() }
            }
            let dest = dir.appendingPathComponent(NpgoConstants.splashGifFile)
            do {
                let data = try Data(contentsOf: src)
                if !data.isEmpty && data.count <= NpgoConstants.splashGifMaxBytes {
                    try data.write(to: dest, options: .atomic)
                }
            } catch {
                os_log("splash copy failed: %{public}@", log: logger, type: .error, error.localizedDescription)
            }
            npgo_ios_on_splash_gif_changed()

        case .mcPick(let ticket):
            guard let src = urls.first else {
                npgo_ios_on_mc_picked(ticket, 0, nil, nil, 0)
                return
            }
            let accessed = src.startAccessingSecurityScopedResource()
            defer {
                if accessed { src.stopAccessingSecurityScopedResource() }
            }
            do {
                let data = try Data(contentsOf: src)
                if data.isEmpty || data.count > NpgoConstants.mcMaxBytes {
                    npgo_ios_on_mc_picked(ticket, 2, nil, nil, 0)
                    return
                }
                let name = src.lastPathComponent
                data.withUnsafeBytes { raw in
                    let ptr = raw.bindMemory(to: UInt8.self).baseAddress
                    name.withCString { cName in
                        npgo_ios_on_mc_picked(ticket, 1, cName, ptr, data.count)
                    }
                }
            } catch {
                npgo_ios_on_mc_picked(ticket, 4, nil, nil, 0)
            }

        case .mcSave(let ticket, let tempUrl):
            try? FileManager.default.removeItem(at: tempUrl)
            npgo_ios_on_mc_saved(ticket, urls.isEmpty ? 0 : 1)
        }
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        PickerCoordinator.active = nil
        switch mode {
        case .splashGif:
            npgo_ios_on_splash_gif_changed()
        case .mcPick(let ticket):
            npgo_ios_on_mc_picked(ticket, 0, nil, nil, 0)
        case .mcSave(let ticket, let tempUrl):
            try? FileManager.default.removeItem(at: tempUrl)
            npgo_ios_on_mc_saved(ticket, 0)
        }
    }
}

// MARK: - C FFI Exports for Rust

@_cdecl("npgo_ios_log")
public func npgo_ios_log(_ level: Int32, _ tag: UnsafePointer<CChar>?, _ msg: UnsafePointer<CChar>?) {
    let tagStr = tag.map { String(cString: $0) } ?? "NPGo"
    let msgStr = msg.map { String(cString: $0) } ?? ""
    let osType: OSLogType
    switch level {
    case 0: osType = .error
    case 1: osType = .fault
    case 2: osType = .info
    default: osType = .debug
    }
    os_log("[%{public}@] %{public}@", log: logger, type: osType, tagStr, msgStr)
}

@_cdecl("npgo_ios_data_dir")
public func npgo_ios_data_dir() -> UnsafeMutablePointer<CChar>? {
    guard let url = appSupportDir() else { return nil }
    return dupCString(url.path)
}

@_cdecl("npgo_ios_cache_dir")
public func npgo_ios_cache_dir() -> UnsafeMutablePointer<CChar>? {
    guard let url = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first else {
        return nil
    }
    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return dupCString(url.path)
}

@_cdecl("npgo_ios_free_string")
public func npgo_ios_free_string(_ ptr: UnsafeMutablePointer<CChar>?) {
    if let ptr {
        free(ptr)
    }
}

@_cdecl("npgo_ios_app_version_code")
public func npgo_ios_app_version_code() -> UInt64 {
    let raw = Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "0"
    return UInt64(raw) ?? 0
}

/// Called as soon as the app has launched: WebKit's cookie store starts up in parallel with the
/// Rust UI, so the stored sign-in is already read by the time the first frame asks for it.
@_cdecl("npgo_cookies_prewarm")
public func npgo_cookies_prewarm() {
    CookieJarCache.shared.startObserving()
}

/// The widgets' data: written into the shared app-group folder, then the widgets are asked to
/// redraw. Nothing happens (and nothing breaks) when this build has no app group.
@_cdecl("npgo_ios_widget_publish")
public func npgo_ios_widget_publish(_ json: UnsafePointer<CChar>?) {
    guard let json else { return }
    let text = String(cString: json)
    SpotlightIndex.update(json: text)
    DispatchQueue.global(qos: .utility).async {
        guard let url = NPGoShared.fileURL, let data = text.data(using: .utf8) else { return }
        if let old = try? Data(contentsOf: url), old == data { return }
        do {
            try data.write(to: url, options: .atomic)
        } catch {
            return
        }
        DispatchQueue.main.async {
            WidgetCenter.shared.reloadAllTimelines()
        }
    }
}

@_cdecl("npgo_ios_window_insets")
public func npgo_ios_window_insets(
    _ left: UnsafeMutablePointer<Int32>?,
    _ top: UnsafeMutablePointer<Int32>?,
    _ right: UnsafeMutablePointer<Int32>?,
    _ bottom: UnsafeMutablePointer<Int32>?
) {
    onMainSync {
        KeyboardTracker.shared.ensureInstalled()
        CookieJarCache.shared.startObserving()
        let window = activeKeyWindow()
        let insets = window?.safeAreaInsets ?? .zero
        let scale = window?.screen.scale ?? UIScreen.main.scale
        left?.pointee = Int32((insets.left * scale).rounded(.up))
        top?.pointee = Int32((insets.top * scale).rounded(.up))
        right?.pointee = Int32((insets.right * scale).rounded(.up))
        bottom?.pointee = Int32((insets.bottom * scale).rounded(.up))
    }
}

@_cdecl("npgo_ios_ime_inset")
public func npgo_ios_ime_inset() -> Int32 {
    return onMainSync {
        KeyboardTracker.shared.ensureInstalled()
        return KeyboardTracker.shared.keyboardHeightPx
    }
}

@_cdecl("npgo_ios_system_dark_mode")
public func npgo_ios_system_dark_mode() -> Int32 {
    return onMainSync {
        let style = (activeKeyWindow()?.traitCollection ?? UIScreen.main.traitCollection).userInterfaceStyle
        switch style {
        case .dark: return 1
        case .light: return 0
        default: return -1
        }
    }
}

@_cdecl("npgo_ios_set_system_bars_dark")
public func npgo_ios_set_system_bars_dark(_ dark: Bool) {
    npgo_objc_set_status_bar_dark(dark)
}

@_cdecl("npgo_ios_system_animations_enabled")
public func npgo_ios_system_animations_enabled() -> Bool {
    return !UIAccessibility.isReduceMotionEnabled
}

@_cdecl("npgo_ios_copy_to_clipboard")
public func npgo_ios_copy_to_clipboard(_ text: UnsafePointer<CChar>?) -> Bool {
    guard let text else { return false }
    let value = String(cString: text)
    DispatchQueue.main.async {
        UIPasteboard.general.string = value
    }
    return true
}

@_cdecl("npgo_ios_open_url")
public func npgo_ios_open_url(_ urlPtr: UnsafePointer<CChar>?) -> Bool {
    guard let urlPtr, let url = URL(string: String(cString: urlPtr)) else { return false }
    DispatchQueue.main.async {
        UIApplication.shared.open(url, options: [:], completionHandler: nil)
    }
    return true
}

@_cdecl("npgo_ios_pick_splash_gif")
public func npgo_ios_pick_splash_gif() -> Bool {
    DispatchQueue.main.async {
        guard let presenter = topViewController() else {
            npgo_ios_on_splash_gif_changed()
            return
        }
        let types: [UTType] = [.gif, .png, .jpeg]
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: types, asCopy: true)
        let coord = PickerCoordinator(mode: .splashGif)
        PickerCoordinator.active = coord
        picker.delegate = coord
        picker.allowsMultipleSelection = false
        presenter.present(picker, animated: true)
    }
    return true
}

@_cdecl("npgo_ios_reset_splash_gif")
public func npgo_ios_reset_splash_gif() -> Bool {
    DispatchQueue.main.async {
        if let dir = appSupportDir() {
            try? FileManager.default.removeItem(at: dir.appendingPathComponent(NpgoConstants.splashGifFile))
        }
        npgo_ios_on_splash_gif_changed()
    }
    return true
}

@_cdecl("npgo_ios_pick_mc_file")
public func npgo_ios_pick_mc_file(_ ticket: Int64) -> Bool {
    DispatchQueue.main.async {
        guard PickerCoordinator.active == nil, let presenter = topViewController() else {
            npgo_ios_on_mc_picked(ticket, 3, nil, nil, 0)
            return
        }
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.jpeg, .pdf], asCopy: true)
        let coord = PickerCoordinator(mode: .mcPick(ticket: ticket))
        PickerCoordinator.active = coord
        picker.delegate = coord
        picker.allowsMultipleSelection = false
        presenter.present(picker, animated: true)
    }
    return true
}

@_cdecl("npgo_ios_save_mc_file")
public func npgo_ios_save_mc_file(
    _ ticket: Int64,
    _ namePtr: UnsafePointer<CChar>?,
    _ mimePtr: UnsafePointer<CChar>?,
    _ bytesPtr: UnsafePointer<UInt8>?,
    _ len: Int
) -> Bool {
    guard let bytesPtr, len > 0 else { return false }
    let data = Data(bytes: bytesPtr, count: len)
    let rawName = namePtr.map { String(cString: $0) } ?? "medical-certificate"
    let cleanName = rawName.isEmpty ? "medical-certificate" : (rawName as NSString).lastPathComponent
    _ = mimePtr

    DispatchQueue.main.async {
        guard PickerCoordinator.active == nil, let presenter = topViewController() else {
            npgo_ios_on_mc_saved(ticket, 2)
            return
        }
        let tempUrl = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString)-\(cleanName)")
        do {
            try data.write(to: tempUrl, options: .atomic)
        } catch {
            npgo_ios_on_mc_saved(ticket, 2)
            return
        }
        let picker = UIDocumentPickerViewController(forExporting: [tempUrl], asCopy: true)
        let coord = PickerCoordinator(mode: .mcSave(ticket: ticket, tempUrl: tempUrl))
        PickerCoordinator.active = coord
        picker.delegate = coord
        presenter.present(picker, animated: true)
    }
    return true
}

@_cdecl("npgo_ios_stored_npgo_cookies")
public func npgo_ios_stored_npgo_cookies() -> UnsafeMutablePointer<CChar>? {
    let cookies = fetchCookiesSync(allowCached: true)
    let header = formatNpgoCookieHeader(from: cookies)
    return dupCString(header)
}

@_cdecl("npgo_ios_clear_npgo_session_cookies")
public func npgo_ios_clear_npgo_session_cookies() -> Bool {
    // Asynchronous by design (see the cookie jar note above); later page loads wait
    // for it through `whenSettled`.
    CookieJarCache.shared.mutate { store, done in
        store.getAllCookies { all in
            // Every cookie of the school's site, not only the session ones: a stale token left
            // behind makes its server answer the next sign-in with an error page.
            let targets = all.filter { cookie in
                domainMatches(cookie.domain, host: NpgoConstants.npgoHost)
            }
            guard !targets.isEmpty else {
                done()
                return
            }
            let group = DispatchGroup()
            for cookie in targets {
                group.enter()
                store.delete(cookie) { group.leave() }
            }
            group.notify(queue: .main) { done() }
        }
    }
    return true
}

@_cdecl("npgo_ios_restore_npgo_session_cookies")
public func npgo_ios_restore_npgo_session_cookies(_ headerPtr: UnsafePointer<CChar>?) -> Bool {
    guard let headerPtr else { return false }
    let header = String(cString: headerPtr)
    var toSet: [HTTPCookie] = []
    for rawPair in header.split(separator: ";") {
        let pair = rawPair.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let eq = pair.firstIndex(of: "=") else { continue }
        let name = String(pair[..<eq]).trimmingCharacters(in: .whitespaces)
        let value = String(pair[pair.index(after: eq)...]).trimmingCharacters(in: .whitespaces)
        guard NpgoConstants.authCookieNames.contains(where: { $0.caseInsensitiveCompare(name) == .orderedSame }) else {
            continue
        }
        let props: [HTTPCookiePropertyKey: Any] = [
            .name: name,
            .value: value,
            .domain: NpgoConstants.npgoHost,
            .path: "/",
            .secure: "TRUE",
            .expires: Date(timeIntervalSinceNow: 2_592_000),
        ]
        if let cookie = HTTPCookie(properties: props) {
            toSet.append(cookie)
        }
    }
    guard !toSet.isEmpty else { return false }
    let cookies = toSet
    CookieJarCache.shared.mutate { store, done in
        let group = DispatchGroup()
        for cookie in cookies {
            group.enter()
            store.setCookie(cookie) { group.leave() }
        }
        group.notify(queue: .main) { done() }
    }
    return true
}

@_cdecl("npgo_ios_export_identity_cookies")
public func npgo_ios_export_identity_cookies() -> UnsafeMutablePointer<CChar>? {
    let cookies = fetchCookiesSync()
    var lines: [String] = []
    for (url, host) in NpgoConstants.identityHosts {
        let matching = cookies.filter { domainMatches($0.domain, host: host) }
        var seen = Set<String>()
        var pairs: [String] = []
        for c in matching where seen.insert(c.name).inserted {
            pairs.append("\(c.name)=\(c.value)")
        }
        if !pairs.isEmpty {
            lines.append("\(url)\t\(pairs.joined(separator: "; "))")
        }
    }
    let snapshot = lines.isEmpty ? "" : (lines.joined(separator: "\n") + "\n")
    return dupCString(snapshot)
}

@_cdecl("npgo_ios_restore_identity_cookies")
public func npgo_ios_restore_identity_cookies(_ snapshotPtr: UnsafePointer<CChar>?) -> Bool {
    let snapshot = snapshotPtr.map { String(cString: $0) } ?? ""
    var toSet: [HTTPCookie] = []
    for line in snapshot.split(separator: "\n") {
        guard let tab = line.firstIndex(of: "\t") else { continue }
        let url = String(line[..<tab]).trimmingCharacters(in: .whitespaces)
        guard let host = NpgoConstants.identityHosts.first(where: { $0.0 == url })?.1 else { continue }
        let header = line[line.index(after: tab)...]
        for rawPair in header.split(separator: ";") {
            let pair = rawPair.trimmingCharacters(in: .whitespacesAndNewlines)
            guard let eq = pair.firstIndex(of: "=") else { continue }
            let name = String(pair[..<eq]).trimmingCharacters(in: .whitespaces)
            let value = String(pair[pair.index(after: eq)...]).trimmingCharacters(in: .whitespaces)
            var props: [HTTPCookiePropertyKey: Any] = [
                .name: name,
                .value: value,
                .domain: host,
                .path: "/",
                .secure: "TRUE",
                .expires: Date(timeIntervalSinceNow: 7_776_000),
            ]
            if #available(iOS 13.0, *) {
                props[.sameSitePolicy] = HTTPCookieStringPolicy(rawValue: "None")
            }
            if let cookie = HTTPCookie(properties: props) {
                toSet.append(cookie)
            }
        }
    }
    let replacements = toSet
    CookieJarCache.shared.mutate { store, done in
        store.getAllCookies { existing in
            let toDelete = existing.filter { cookie in
                NpgoConstants.identityHosts.contains(where: { domainMatches(cookie.domain, host: $0.1) })
            }
            let deleteGroup = DispatchGroup()
            for cookie in toDelete {
                deleteGroup.enter()
                store.delete(cookie) { deleteGroup.leave() }
            }
            deleteGroup.notify(queue: .main) {
                let setGroup = DispatchGroup()
                for cookie in replacements {
                    setGroup.enter()
                    store.setCookie(cookie) { setGroup.leave() }
                }
                setGroup.notify(queue: .main) { done() }
            }
        }
    }
    return !toSet.isEmpty
}

// MARK: - Local Notifications (IPL Lesson Reminders)

private struct PlannedReminderPayload: Decodable {
    let requestCode: Int32
    let title: String
    let body: String
    let triggerAtMillis: Int64
}

@_cdecl("npgo_ios_sync_ipl_reminders")
public func npgo_ios_sync_ipl_reminders(_ payloadPtr: UnsafePointer<CChar>?) -> Bool {
    guard let payloadPtr else { return false }
    let json = String(cString: payloadPtr)
    guard let data = json.data(using: .utf8),
          let items = try? JSONDecoder().decode([PlannedReminderPayload].self, from: data) else {
        return false
    }

    let center = UNUserNotificationCenter.current()
    center.getPendingNotificationRequests { pending in
        let oldIds = pending.map(\.identifier).filter { $0.hasPrefix(NpgoConstants.notificationPrefix) }
        if !oldIds.isEmpty {
            center.removePendingNotificationRequests(withIdentifiers: oldIds)
        }
        let now = Date()
        var seen = Set<Int32>()
        for item in items {
            guard item.requestCode > 0,
                  item.triggerAtMillis > 0,
                  !item.title.isEmpty,
                  !item.body.isEmpty,
                  seen.insert(item.requestCode).inserted else {
                continue
            }
            let fireDate = Date(timeIntervalSince1970: TimeInterval(item.triggerAtMillis) / 1000.0)
            guard fireDate > now else { continue }
            let content = UNMutableNotificationContent()
            content.title = item.title
            content.body = item.body
            content.sound = .default
            let comps = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute, .second], from: fireDate)
            let trigger = UNCalendarNotificationTrigger(dateMatching: comps, repeats: false)
            let request = UNNotificationRequest(
                identifier: "\(NpgoConstants.notificationPrefix)\(item.requestCode)",
                content: content,
                trigger: trigger
            )
            center.add(request, withCompletionHandler: nil)
        }
    }
    return true
}

/// Brightspace deadline reminders: the same shape as the lesson reminders, kept apart by the
/// identifier prefix so replacing one set never touches the other.
@_cdecl("npgo_ios_sync_deadline_reminders")
public func npgo_ios_sync_deadline_reminders(_ payloadPtr: UnsafePointer<CChar>?) -> Bool {
    guard let payloadPtr else { return false }
    let json = String(cString: payloadPtr)
    guard let data = json.data(using: .utf8),
          let items = try? JSONDecoder().decode([PlannedReminderPayload].self, from: data) else {
        return false
    }
    let prefix = "npgo.dl."
    let center = UNUserNotificationCenter.current()
    center.getPendingNotificationRequests { pending in
        let oldIds = pending.map(\.identifier).filter { $0.hasPrefix(prefix) }
        if !oldIds.isEmpty {
            center.removePendingNotificationRequests(withIdentifiers: oldIds)
        }
        let now = Date()
        var seen = Set<Int32>()
        for item in items {
            guard item.requestCode > 0,
                  item.triggerAtMillis > 0,
                  !item.title.isEmpty,
                  seen.insert(item.requestCode).inserted else {
                continue
            }
            let fireDate = Date(timeIntervalSince1970: TimeInterval(item.triggerAtMillis) / 1000.0)
            guard fireDate > now else { continue }
            let content = UNMutableNotificationContent()
            content.title = item.title
            content.body = item.body
            content.sound = .default
            let comps = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute, .second], from: fireDate)
            let trigger = UNCalendarNotificationTrigger(dateMatching: comps, repeats: false)
            let request = UNNotificationRequest(
                identifier: "\(prefix)\(item.requestCode)",
                content: content,
                trigger: trigger
            )
            center.add(request, withCompletionHandler: nil)
        }
    }
    return true
}

@_cdecl("npgo_ios_clear_ipl_reminders")
public func npgo_ios_clear_ipl_reminders() -> Bool {
    let center = UNUserNotificationCenter.current()
    center.getPendingNotificationRequests { pending in
        let ids = pending.map(\.identifier).filter { $0.hasPrefix(NpgoConstants.notificationPrefix) }
        if !ids.isEmpty {
            center.removePendingNotificationRequests(withIdentifiers: ids)
        }
    }
    center.getDeliveredNotifications { delivered in
        let ids = delivered.map(\.request.identifier).filter { $0.hasPrefix(NpgoConstants.notificationPrefix) }
        if !ids.isEmpty {
            center.removeDeliveredNotifications(withIdentifiers: ids)
        }
    }
    return true
}

@_cdecl("npgo_ios_request_notification_permission")
public func npgo_ios_request_notification_permission() -> Bool {
    let defaults = UserDefaults.standard
    guard !defaults.bool(forKey: NpgoConstants.permissionAskedKey) else {
        return true
    }
    defaults.set(true, forKey: NpgoConstants.permissionAskedKey)
    UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { _, _ in }
    return true
}
