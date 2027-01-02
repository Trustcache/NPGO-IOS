import UIKit

// MARK: - The native Settings and Themes screens
//
// Settings and Themes are real iPhone screens: a UINavigationController with a large title,
// a grouped table, and the system's own switches, segmented controls and sliders. Every control
// is therefore drawn by UIKit (Liquid Glass on iOS 26) exactly like Apple's own Settings, not
// imitated in egui.
//
// Rust owns all state. It sends a JSON snapshot (open / update) and applies the changes this
// file reports back with `npgo_ios_on_native_settings_event(key, value)`. Nothing here keeps a
// setting of its own.
//
// The navigation controller sits above the egui view and below the tab bar. Its root is an
// invisible placeholder with a hidden bar, so the page Settings was opened from shows through
// while the screen slides in and while the finger drags it back out.

@_cdecl("npgo_ios_open_native_settings")
public func npgo_ios_open_native_settings(_ json: UnsafePointer<CChar>?) {
    guard let json else { return }
    let text = String(cString: json)
    nativeSettingsOnMain { NativeSettings.shared.open(json: text) }
}

@_cdecl("npgo_ios_update_native_settings")
public func npgo_ios_update_native_settings(_ json: UnsafePointer<CChar>?) {
    guard let json else { return }
    let text = String(cString: json)
    nativeSettingsOnMain { NativeSettings.shared.update(json: text) }
}

@_cdecl("npgo_ios_close_native_settings")
public func npgo_ios_close_native_settings() {
    nativeSettingsOnMain { NativeSettings.shared.close() }
}

/// Tapping the tab the app is already on: the native screens slide away (Back, in one go, however
/// deep) instead of vanishing. False when there is nothing to slide or UIKit is busy moving.
@_cdecl("npgo_ios_pop_native_settings")
public func npgo_ios_pop_native_settings() -> Bool {
    var started = false
    if Thread.isMainThread {
        started = NativeSettings.shared.popToRoot()
    } else {
        DispatchQueue.main.sync { started = NativeSettings.shared.popToRoot() }
    }
    return started
}

@_cdecl("npgo_ios_native_settings_style")
public func npgo_ios_native_settings_style(
    _ dark: Bool,
    _ primary: UInt32,
    _ background: UInt32,
    _ surface: UInt32,
    _ text: UInt32,
    _ muted: UInt32,
    _ divider: UInt32
) {
    let style = NativeSettingsTheme(
        dark: dark,
        primary: nativeSettingsColor(primary),
        background: nativeSettingsColor(background),
        surface: nativeSettingsColor(surface),
        divider: nativeSettingsColor(divider)
    )
    nativeSettingsOnMain { NativeSettings.shared.apply(style: style) }
}

func nativeSettingsOnMain(_ block: @escaping () -> Void) {
    if Thread.isMainThread {
        block()
    } else {
        DispatchQueue.main.async(execute: block)
    }
}

private func nativeSettingsColor(_ hex: UInt32) -> UIColor {
    UIColor(
        red: CGFloat((hex >> 16) & 0xFF) / 255,
        green: CGFloat((hex >> 8) & 0xFF) / 255,
        blue: CGFloat(hex & 0xFF) / 255,
        alpha: 1
    )
}

private func nativeSettingsEmit(_ key: String, _ value: String) {
    key.withCString { keyPointer in
        value.withCString { valuePointer in
            npgo_ios_on_native_settings_event(keyPointer, valuePointer)
        }
    }
}

/// The app's current theme, in the few places the system colours are not used.
struct NativeSettingsTheme {
    var dark: Bool
    var primary: UIColor
    var background: UIColor
    var surface: UIColor
    var divider: UIColor

    static let fallback = NativeSettingsTheme(
        dark: false,
        primary: UIColor.systemBlue,
        background: UIColor.systemGroupedBackground,
        surface: UIColor.secondarySystemGroupedBackground,
        divider: UIColor.separator
    )
}

/// Values in the JSON snapshot, read leniently.
struct NativeSettingsValues {
    private(set) var raw: [String: Any]

    init(json: String) {
        if let data = json.data(using: .utf8),
           let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            raw = object
        } else {
            raw = [:]
        }
    }

    /// Remember a value the user just set, until Rust's copy of it comes back.
    mutating func set(_ key: String, _ value: Int) {
        raw[key] = NSNumber(value: value)
    }

    func bool(_ key: String) -> Bool { (raw[key] as? NSNumber)?.boolValue ?? false }
    func int(_ key: String, _ fallback: Int = 0) -> Int { (raw[key] as? NSNumber)?.intValue ?? fallback }
    func string(_ key: String) -> String { raw[key] as? String ?? "" }
    func double(_ key: String, _ fallback: Double) -> Double { (raw[key] as? NSNumber)?.doubleValue ?? fallback }
    var themes: [[String: Any]] { raw["themes"] as? [[String: Any]] ?? [] }
}

final class NativeSettings: NSObject, UINavigationControllerDelegate {
    static let shared = NativeSettings()

    private var nav: UINavigationController?
    private var placeholder: UIViewController?
    private var settingsController: SettingsViewController?
    private var themesController: ThemesViewController?
    private var developerController: SettingsViewController?
    private var mapController: CampusMapViewController?
    private var infoController: InfoPageViewController?
    private var ccaController: CcaPointsViewController?
    private var values = NativeSettingsValues(json: "{}")
    private(set) var theme = NativeSettingsTheme.fallback
    /// The page Rust last said is showing ("settings" or "colors").
    private var reportedScreen = "settings"
    private var openAttempts = 0
    /// A page is about to be pushed (scheduled, not yet done).
    private var pushPending = false
    private var bottomInset: CGFloat = -1
    /// True once a page has started to come in (a push began); the placeholder showing before
    /// that is not a close. Set when the push STARTS, not when it ends: a swipe back during the
    /// push never reaches its end, and the screens must still be taken away.
    private var sawContent = false
    /// The screens are on their way out (waiting for UIKit to finish its own transition).
    private var closing = false
    /// A page was asked for while the last one was still sliding out: it opens the moment that
    /// close is over, instead of being dropped (the second tap that used to be needed).
    private var pendingOpen: String?

    // MARK: From Rust

    func apply(style: NativeSettingsTheme) {
        theme = style
        NotificationsSheet.shared.applyStyle()
        FormSheet.shared.applyStyle()
        guard let nav else { return }
        nav.overrideUserInterfaceStyle = style.dark ? .dark : .light
        nav.view.tintColor = style.primary
        settingsController?.applyStyle()
        developerController?.applyStyle()
        themesController?.applyStyle()
        mapController?.applyStyle()
        infoController?.applyStyle()
        ccaController?.applyStyle()
    }

    func open(json: String) {
        values = NativeSettingsValues(json: json)
        // Notifications is a system sheet of its own, not a page of this stack.
        let wanted = values.string("screen")
        if wanted == "notifications" || wanted == "notification_detail" {
            NotificationsSheet.shared.open(json: json)
            return
        }
        if nav != nil {
            if closing {
                // Opened again before the last close finished (a quick out and in). While UIKit
                // is still sliding the old page out it must not be pulled apart: remember the
                // request and open it the moment the close is over.
                if nav?.transitionCoordinator != nil {
                    pendingOpen = json
                    return
                }
                tearDown()
            } else {
                update(json: json)
                // Rust says a page should be showing. If the stack is still empty (a push that
                // never happened), show it now instead of leaving the app waiting for it.
                if let nav, let placeholder, nav.viewControllers.count == 1,
                   nav.transitionCoordinator == nil, !pushPending
                {
                    presentPage(on: nav, placeholder: placeholder, screen: values.string("screen"))
                }
                return
            }
        }
        guard let host = LiquidGlass.hostView(), let root = activeKeyWindow()?.rootViewController,
              root.view === host
        else {
            // A full-screen sheet covers the app for the moment: try again shortly.
            openAttempts += 1
            guard openAttempts < 40 else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
                guard let self, self.nav == nil else { return }
                self.open(json: json)
            }
            return
        }
        openAttempts = 0
        let placeholder = UIViewController()
        placeholder.view.backgroundColor = .clear
        // The page underneath (drawn by the app) owns its own title, so the root's bar is
        // invisible and empty. It is never hidden or shown again: toggling the bar in the middle
        // of a swipe-back is what made the screen flicker and the page vanish. The back button on
        // Settings shows only its arrow: each page's title is the one big title on top.
        let invisibleBar = UINavigationBarAppearance()
        invisibleBar.configureWithTransparentBackground()
        invisibleBar.shadowColor = .clear
        placeholder.navigationItem.standardAppearance = invisibleBar
        placeholder.navigationItem.scrollEdgeAppearance = invisibleBar
        placeholder.navigationItem.compactAppearance = invisibleBar
        placeholder.navigationItem.largeTitleDisplayMode = .never
        placeholder.navigationItem.backButtonDisplayMode = .minimal
        let nav = UINavigationController(rootViewController: placeholder)
        nav.delegate = self
        nav.navigationBar.prefersLargeTitles = true
        // A little smaller than the system's 34 pt.
        nav.navigationBar.largeTitleTextAttributes = [.font: UIFont.systemFont(ofSize: 28, weight: .bold)]
        nav.view.backgroundColor = .clear
        // Until a page is pushed there is nothing here to touch: the empty, transparent
        // navigation view must never sit over the app and swallow every swipe and tap.
        nav.view.isUserInteractionEnabled = false
        nav.overrideUserInterfaceStyle = theme.dark ? .dark : .light
        nav.view.tintColor = theme.primary
        root.addChild(nav)
        nav.view.frame = host.bounds
        nav.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        host.addSubview(nav.view)
        nav.didMove(toParent: root)
        self.nav = nav
        self.placeholder = placeholder
        bottomInset = -1
        sawContent = false
        closing = false
        startTracking()
        if let top = GlassNavBar.shared.barTop(in: host) {
            clearBar(at: top, in: host)
        } else if GlassNavBar.shared.leftInset > 0 {
            clearBar(at: host.bounds.height - host.safeAreaInsets.bottom, in: host)
        }

        presentPage(on: nav, placeholder: placeholder, screen: values.string("screen"))
    }

    /// Make the page for `screen` and push it onto the stack (which holds only the empty root).
    private func presentPage(on nav: UINavigationController, placeholder: UIViewController, screen: String) {
        let wantsInfo = screen == "exams" || screen == "balance"
        let wantsMap = screen == "map"
        let wantsCca = screen == "cca"
        let wantsThemes = screen == "colors"
        let info: InfoPageViewController? = wantsInfo ? InfoPageViewController(screen: screen, values: values) : nil
        let settings: SettingsViewController? = (wantsMap || wantsInfo || wantsCca) ? nil : SettingsViewController(values: values)
        let map: CampusMapViewController? = wantsMap ? CampusMapViewController() : nil
        let cca: CcaPointsViewController? = wantsCca ? CcaPointsViewController() : nil
        // A class's Location row sends the map straight to that place; the destination is used once.
        let destination = values.string("map_destination")
        if wantsMap, !destination.isEmpty {
            map?.pendingDestination = destination
            nativeSettingsEmit("map_destination", "")
        }
        settingsController = settings
        mapController = map
        infoController = info
        ccaController = cca
        reportedScreen = wantsInfo ? screen : (wantsMap ? "map" : (wantsCca ? "cca" : (wantsThemes ? "colors" : "settings")))
        // UIKit only animates a push once the navigation controller is on screen, which takes a
        // moment after it is added: pushing at once would just appear. The page underneath shows
        // meanwhile.
        nav.view.layoutIfNeeded()
        pushPending = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.03) { [weak self, weak nav] in
            guard let self else { return }
            self.pushPending = false
            guard let nav, self.nav === nav, nav.viewControllers.count == 1 else { return }
            if let info {
                nav.pushViewController(info, animated: true)
            } else if let map {
                nav.pushViewController(map, animated: true)
            } else if let cca {
                nav.pushViewController(cca, animated: true)
            } else if let settings {
                if wantsThemes {
                    nav.setViewControllers([placeholder, settings], animated: false)
                    self.pushThemes(animated: true)
                } else {
                    nav.pushViewController(settings, animated: true)
                }
            }
        }
    }

    func update(json: String) {
        if NotificationsSheet.shared.isActive {
            NotificationsSheet.shared.update(json: json)
            return
        }
        guard let nav else { return }
        if pendingOpen != nil {
            pendingOpen = json
            return
        }
        values = NativeSettingsValues(json: json)
        settingsController?.apply(values: values)
        developerController?.apply(values: values)
        themesController?.apply(values: values)
        infoController?.apply(values: values)
        let screen = values.string("screen")
        guard screen != reportedScreen else { return }
        reportedScreen = screen
        if screen == "colors", themesController == nil || nav.topViewController !== themesController {
            if nav.topViewController === settingsController {
                pushThemes(animated: true)
            }
        } else if screen == "settings", nav.topViewController === themesController {
            nav.popViewController(animated: true)
        }
    }

    /// Remove the screens at once (the app moved to another page, for example by a tab tap).
    func close() {
        NotificationsSheet.shared.close()
        pendingOpen = nil
        guard let nav, !closing else { return }
        // Taking the screens apart in the middle of UIKit's own transition leaves it half
        // finished (and the app deaf to touches): wait until it is over.
        if nav.transitionCoordinator != nil {
            tearDownAfterTransition()
        } else {
            tearDown()
        }
    }

    /// Slide back to the page the screens were opened from. The stack's own delegate reports the
    /// arrival ("closed") exactly as for a tap on Back, so the app's state follows by itself.
    func popToRoot() -> Bool {
        guard let nav, !closing, !pushPending, nav.viewControllers.count > 1,
              nav.transitionCoordinator == nil
        else { return false }
        // A keyboard that belongs to the page being left goes with it.
        nav.view.window?.endEditing(true)
        nav.popToRootViewController(animated: true)
        return true
    }

    /// The navigation stack is back at its empty root: Settings (or the map) has been left, by
    /// a swipe, the Back button or a swipe that was let go half way. Tell the app and clear away.
    private func returnedToRoot() {
        guard let nav, !closing else { return }
        // At once, before anything else: the empty root must not catch another touch.
        nav.view.isUserInteractionEnabled = false
        // A keyboard that belonged to the page just left goes with it.
        nav.view.window?.endEditing(true)
        nativeSettingsEmit("closed", "")
        tearDownAfterTransition()
    }

    /// Settings is sliding out: tell the app now (see `willShow`), and clear away after the slide.
    private func leavingBegan() {
        guard let nav, !closing, nav.viewControllers.count == 1 || nav.transitionCoordinator != nil else { return }
        returnedToRoot()
    }

    private func tearDownAfterTransition() {
        guard let nav else { return }
        closing = true
        let finish: () -> Void = { [weak self, weak nav] in
            guard let self, let nav, self.nav === nav else { return }
            self.tearDown()
        }
        var queued = false
        if let coordinator = nav.transitionCoordinator {
            // False when the transition is already finishing: it will not call back then.
            queued = coordinator.animate(alongsideTransition: nil) { _ in
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.05, execute: finish)
            }
        }
        // Whatever UIKit does, the screens are gone shortly: a leftover navigation view over the
        // app is what made it deaf to touches.
        DispatchQueue.main.asyncAfter(deadline: .now() + (queued ? 0.7 : 0.08), execute: finish)
    }

    // MARK: Layout, called by the tab bar each frame

    /// Keep the screens just under the tab bar and clear of it, whatever was added to the app
    /// view since.
    func keepBelow(_ cover: UIView, in host: UIView, barTop: CGFloat) {
        guard let nav else { return }
        let view: UIView = nav.view
        if view.superview !== host {
            host.addSubview(view)
        }
        let subviews = host.subviews
        if subviews.count < 2 || subviews[subviews.count - 2] !== view || subviews.last !== cover {
            host.insertSubview(view, belowSubview: cover)
        }
        if view.frame != host.bounds {
            view.frame = host.bounds
        }
        clearBar(at: barTop, in: host)
    }

    /// The bar floats over the bottom of the screen (on an iPad held sideways, the sidebar over
    /// the left edge): the lists keep clear of it.
    private func clearBar(at barTop: CGFloat, in host: UIView) {
        guard let nav else { return }
        let inset = max(0, host.bounds.height - barTop - host.safeAreaInsets.bottom)
        let left = max(0, GlassNavBar.shared.leftInset - host.safeAreaInsets.left)
        if abs(inset - bottomInset) > 0.5 || abs(left - nav.additionalSafeAreaInsets.left) > 0.5 {
            bottomInset = inset
            nav.additionalSafeAreaInsets = UIEdgeInsets(top: 0, left: left, bottom: inset, right: 0)
        }
    }

    // MARK: To Rust

    func change(_ key: String, _ value: String) {
        nativeSettingsEmit(key, value)
    }

    /// Settings → Developer: a page of this stack. Rust still sees "settings" (nothing to follow).
    func pushDeveloper() {
        pushSubpage(.developer)
    }

    /// Settings → Campus Map Preferences: a page of this stack like Developer Options.
    func pushCampus() {
        pushSubpage(.campus)
    }

    /// Settings → Notifications: a page of this stack like Developer Options.
    func pushNotifications() {
        pushSubpage(.notifications)
    }

    private func pushSubpage(_ kind: SettingsPage) {
        guard let nav, !closing, nav.transitionCoordinator == nil,
              nav.topViewController === settingsController
        else { return }
        let page = SettingsViewController(values: values, page: kind)
        developerController = page
        nav.pushViewController(page, animated: true)
    }

    private func pushThemes(animated: Bool) {
        guard let nav else { return }
        let themes = themesController ?? ThemesViewController(values: values)
        themesController = themes
        nav.pushViewController(themes, animated: animated)
    }

    private func tearDown() {
        guard let nav else { return }
        let host = nav.view.superview
        closing = false
        stopTracking()
        nav.view.window?.endEditing(true)
        nav.willMove(toParent: nil)
        nav.view.removeFromSuperview()
        nav.removeFromParent()
        self.nav = nil
        placeholder = nil
        settingsController = nil
        developerController = nil
        themesController = nil
        mapController = nil
        infoController = nil
        ccaController = nil
        // Whatever UIKit switched off for its transition, the app must answer touches again.
        host?.isUserInteractionEnabled = true
        host?.window?.isUserInteractionEnabled = true
        if let json = pendingOpen {
            pendingOpen = nil
            DispatchQueue.main.async { [weak self] in self?.open(json: json) }
        }
    }

    // MARK: Following the slide (for the page underneath)

    private var displayLink: CADisplayLink?
    private var publishedProgress: CGFloat = -1

    /// Tell the app, every frame of a push, pop or swipe, how far Settings has come in, so the
    /// page underneath can trail it at a third of the speed and darken, as on an iPhone.
    private func startTracking() {
        if let displayLink {
            displayLink.isPaused = false
            return
        }
        let link = CADisplayLink(target: self, selector: #selector(trackSlide))
        if #available(iOS 15.0, *) {
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        }
        link.add(to: .main, forMode: .common)
        displayLink = link
    }

    private func stopTracking() {
        displayLink?.invalidate()
        displayLink = nil
        publish(0)
    }

    private func publish(_ progress: CGFloat) {
        guard abs(progress - publishedProgress) > 0.0004 else { return }
        publishedProgress = progress
        npgo_ios_on_native_push(Float(progress))
    }

    @objc private func trackSlide() {
        // Safety net: back at the empty root with nothing moving, yet nobody said so (a push that
        // was swiped back before it ended): close now.
        if let nav, !closing, sawContent, nav.viewControllers.count == 1,
           nav.transitionCoordinator == nil
        {
            returnedToRoot()
            return
        }
        let front: UIViewController?
        if let page = settingsController {
            front = page
        } else if let page = mapController {
            front = page
        } else if let page = ccaController {
            front = page
        } else {
            front = infoController
        }
        guard let nav, let page = front, page.isViewLoaded, page.view.window != nil else {
            publish(0)
            return
        }
        let width = max(nav.view.bounds.width, 1)
        // The slide lives on the presentation layers of the views between Settings and the
        // navigation controller; add their offsets up.
        var x: CGFloat = 0
        var current: UIView? = page.view
        while let view = current, view !== nav.view {
            x += (view.layer.presentation() ?? view.layer).frame.origin.x
            current = view.superview
        }
        let progress = min(max(1 - x / width, 0), 1)
        publish(progress)
        // Settled and not moving: no need to wake every frame until the next transition.
        if nav.transitionCoordinator == nil, progress > 0.999 {
            displayLink?.isPaused = true
        }
    }

    // MARK: UINavigationControllerDelegate

    func navigationController(
        _ navigationController: UINavigationController,
        willShow viewController: UIViewController,
        animated: Bool
    ) {
        // A transition is starting (a push, a tap on Back or a swipe): follow it.
        displayLink?.isPaused = false
        if viewController === placeholder, sawContent, !closing {
            // Going back to the page underneath. From this moment the sliding screens must not
            // take another touch, and the app should know Settings is on its way out: a tap on
            // the page underneath right now opens the next page at once. A swipe that is let go
            // before it passes the middle comes back, and then nothing has happened.
            if let coordinator = navigationController.transitionCoordinator, coordinator.isInteractive {
                coordinator.notifyWhenInteractionChanges { [weak self] context in
                    if !context.isCancelled { self?.leavingBegan() }
                }
            } else {
                leavingBegan()
            }
        }
        if viewController !== placeholder {
            // A page is coming in: from now on the stack takes touches, and a return to the
            // empty root means Settings was left.
            sawContent = true
            navigationController.view.isUserInteractionEnabled = true
        }
    }

    func navigationController(
        _ navigationController: UINavigationController,
        didShow viewController: UIViewController,
        animated: Bool
    ) {
        if viewController === placeholder {
            // Swiped or tapped back out of Settings: the page underneath is already showing.
            guard sawContent, navigationController.viewControllers.count == 1 else { return }
            returnedToRoot()
            return
        }
        sawContent = true
        if viewController !== themesController {
            // Back from Themes: it is gone for good.
            themesController = nil
        }
        if viewController !== developerController {
            // Back from Developer: it is gone for good.
            developerController = nil
        }
        let screen: String
        if viewController === settingsController || viewController === developerController {
            screen = "settings"
        } else if viewController === mapController {
            screen = "map"
        } else if viewController === ccaController {
            screen = "cca"
        } else if let info = viewController as? InfoPageViewController {
            screen = info.screen
        } else {
            screen = "colors"
        }
        if screen != reportedScreen {
            reportedScreen = screen
            nativeSettingsEmit("screen", screen)
        }
        // Tell the app the page really is on screen, so it knows it need not ask again.
        nativeSettingsEmit("shown", screen)
    }
}

// MARK: - Settings

private enum SettingsRowKind {
    case toggle(key: String, title: String)
    case segmented(key: String, title: String?, options: [String])
    /// `unit` follows the number ("%", " ms"); `step` is how far one notch is; `ticks` says whether
    /// each notch clicks; `test` plays the QR hold's two clicks when the finger lets go.
    case slider(key: String, title: String, minKey: String, maxKey: String, unit: String, step: Int, ticks: Bool, test: Bool)
    /// A row that opens a pop-up menu of day counts (the presets, then "Custom…" which asks for a
    /// number). The value is a whole number of days.
    case daysMenu(key: String, title: String, presets: [Int])
    /// A row that opens a pop-up menu of named choices; the value is the choice's number.
    case optionMenu(key: String, title: String, options: [MenuOption])
    case themes
    case picture(title: String, remove: Bool)
    case text(key: String, title: String, placeholder: String)
    case preview
    case action(event: String, title: String)
    case info(title: String, detail: String)
    /// A row that opens another page: `action` is "developer" (a page of this stack) or
    /// "diagnostics" (the app's Diagnostics page, which Rust opens).
    case page(title: String, action: String)
}

private struct SettingsRow {
    let id: String
    let kind: SettingsRowKind
}

private struct SettingsSection {
    let id: String
    let header: String?
    let footer: String?
    let rows: [SettingsRow]
}

/// "1 day", "7 days".
private func dayWord(_ days: Int) -> String {
    days == 1 ? "1 day" : "\(days) days"
}

/// One choice of a pop-up menu row.
struct MenuOption {
    let code: Int
    let name: String
}

private enum SettingsPage {
    case main
    case developer
    case campus
    case notifications
}

/// Every notification the app can give, each with its own switch. The deadline options show only
/// while Deadline Reminders is on.
private func notificationRows(_ values: NativeSettingsValues) -> [SettingsRow] {
    func toggle(_ key: String, _ title: String) -> SettingsRow {
        SettingsRow(id: key, kind: .toggle(key: key, title: title))
    }
    var rows: [SettingsRow] = [
        toggle("notify_lessons", "Class Reminders"),
        toggle("notify_scan", "Scan-In Countdown"),
        toggle("notify_deadlines", "Deadline Reminders"),
    ]
    if values.bool("notify_deadlines") {
        rows.append(toggle("notify_dl_day", "1 Day Before"))
        rows.append(toggle("notify_dl_hour", "1 Hour Before"))
        rows.append(toggle("notify_dl_assignments", "Assignments"))
        rows.append(toggle("notify_dl_quizzes", "Quizzes"))
        rows.append(toggle("notify_dl_tests", "Tests"))
        rows.append(toggle("notify_dl_etests", "eTests"))
        rows.append(toggle("notify_dl_discussions", "Discussions"))
    }
    return rows
}

/// How many app shortcuts the copy of the app on this phone declares to iOS (read from the
/// metadata inside the bundle, so it shows what survived the sideloading tool).
private func installedShortcutCount() -> String {
    guard let url = Bundle.main.url(
        forResource: "extract", withExtension: "actionsdata", subdirectory: "Metadata.appintents"
    ), let data = try? Data(contentsOf: url) else { return "None" }
    let root = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    guard let shortcuts = root?["autoShortcuts"] as? [Any] else { return "Unknown" }
    return String(shortcuts.count)
}

private func buildSettingsSections(_ values: NativeSettingsValues, page: SettingsPage = .main) -> [SettingsSection] {
    let storage = values.string("storage_dir")
    let leadDays = dayWord(max(values.int("ct_home_lead", 7), 1))
    if page == .campus {
        return [
            SettingsSection(
                id: "map_mode", header: nil,
                footer: "At NP, the map shows the walking route. Elsewhere it shows your Travel Method.",
                rows: [
                    SettingsRow(id: "map_default_mode", kind: .segmented(key: "map_default_mode", title: "Travel Method", options: ["Driving", "Public Transport"])),
                    SettingsRow(
                        id: "map_app",
                        kind: .optionMenu(key: "map_app", title: "Preferred Maps", options: MapApp.available().map { MenuOption(code: $0.rawValue, name: $0.name) })
                    ),
                ]
            ),
            SettingsSection(
                id: "leave_by", header: nil,
                footer: values.bool("leave_by")
                    ? "Home shows when to leave for your next class. Extra Buffer Time is added so you arrive early."
                    : "Home shows when to leave for your next class.",
                rows: [
                    SettingsRow(id: "leave_by", kind: .toggle(key: "leave_by", title: "Show Leave-By on Home")),
                ] + (values.bool("leave_by")
                    ? [SettingsRow(id: "leave_by_extra", kind: .segmented(key: "leave_by_extra", title: "Extra Buffer Time", options: ["None", "5 min", "10 min"]))]
                    : [])
            ),
        ]
    }
    if page == .notifications {
        return [
            SettingsSection(
                id: "notifications", header: nil,
                footer: values.bool("notify_deadlines")
                    ? "Reminders arrive even when the app is closed. Deadlines come from your Brightspace link; open the app now and then so new ones are scheduled."
                    : "Reminders arrive even when the app is closed.",
                rows: notificationRows(values)
            ),
            SettingsSection(id: "notify_system", header: nil, footer: nil, rows: [
                SettingsRow(id: "notify_system", kind: .action(event: "open_system_notifications", title: "iOS Notification Settings")),
            ]),
        ]
    }
    if page == .developer {
        return [
            SettingsSection(
                id: "siri_check", header: nil,
                footer: "Should say 6. If it does and the Shortcuts app shows fewer, iOS is still showing an old list.",
                rows: [SettingsRow(id: "siri_count", kind: .info(title: "Siri shortcuts inside", detail: installedShortcutCount()))]
            ),
            SettingsSection(
                id: "hold_gap", header: nil,
                footer: "The pause between the two clicks when you press and hold Modules for the QR scanner. Drag to set it; let go to feel the two clicks. Lower is tighter.",
                rows: [SettingsRow(id: "haptic_pair_gap", kind: .slider(key: "haptic_pair_gap", title: "QR hold click gap", minKey: "haptic_pair_gap_min", maxKey: "haptic_pair_gap_max", unit: " ms", step: 1, ticks: false, test: true))]
            ),
            SettingsSection(id: "signin", header: nil, footer: "Try Software if the sign-in page stays black or freezes.", rows: [
                SettingsRow(id: "rendering", kind: .segmented(key: "rendering", title: "Sign-in rendering", options: ["Auto", "Hardware", "Software"])),
                SettingsRow(id: "direct_saml", kind: .toggle(key: "direct_saml", title: "Direct SAML refresh")),
            ]),
            SettingsSection(
                id: "scan_zoom", header: nil,
                footer: "How far the round zoom button in the QR scanner zooms. Tap it again to come back to 1×.",
                rows: [SettingsRow(id: "scan_zoom", kind: .segmented(key: "scan_zoom", title: "Scanner zoom button", options: ["2×", "3×", "4×"]))]
            ),
            SettingsSection(
                id: "scan_qr", header: nil,
                footer: "Finds small or distant class codes with an on-device neural detector. Each frame costs more, so leave it off unless scanning struggles.",
                rows: [SettingsRow(id: "enhanced_qr", kind: .toggle(key: "enhanced_qr", title: "Enhanced QR detection"))]
            ),
            SettingsSection(
                id: "scan_cam", header: nil,
                footer: "Off by default. On: scans every frame, uses direct QRCodeReader with zero-copy buffer, sets a center AF/AE region, triggers AF on tap, and keeps analysis resolution at 1080p or higher.",
                rows: [SettingsRow(id: "speedup_cam", kind: .toggle(key: "speedup_cam", title: "Experimental speedup-cam"))]
            ),
            SettingsSection(
                id: "scan_decode", header: nil,
                footer: "Off by default. On: tries a faster full-frame GlobalHistogramBinarizer pass before HybridBinarizer fallback.",
                rows: [SettingsRow(id: "decode_speedup", kind: .toggle(key: "decode_speedup", title: "Experimental camera-decode speedup"))]
            ),
            SettingsSection(
                id: "diagnostics", header: nil,
                footer: values.bool("diagnostics") ? "Saved in \(storage)" : "Shows technical status lines on the app's screens.",
                rows: [SettingsRow(id: "diagnostics", kind: .toggle(key: "diagnostics", title: "Diagnostic messages"))]
            ),
            SettingsSection(id: "diagnostics_page", header: nil, footer: nil, rows: [
                SettingsRow(id: "diagnostics_page", kind: .page(title: "Diagnostics & RE facts", action: "diagnostics")),
            ]),
        ]
    }
    var main: [SettingsSection] = [
        SettingsSection(id: "appearance", header: "Appearance", footer: nil, rows: [
            SettingsRow(id: "theme_choice", kind: .segmented(key: "theme_choice", title: nil, options: ["System", "Light", "Dark"])),
            SettingsRow(id: "themes", kind: .themes),
            SettingsRow(id: "profile_picture", kind: .picture(title: "Profile Picture", remove: false)),
            SettingsRow(id: "nickname", kind: .text(key: "nickname", title: "Nickname", placeholder: "—")),
        ] + (values.bool("has_profile_picture")
            ? [SettingsRow(id: "remove_profile_picture", kind: .picture(title: "Remove Profile Picture", remove: true))]
            : [])),
        SettingsSection(
            id: "home", header: "Home",
            footer: "A CT/Exam Card will appear on your home tab " + leadDays + " before your CT/Exam.",
            rows: [
                SettingsRow(id: "barcode_home", kind: .toggle(key: "barcode_home", title: "Barcode on Home")),
                SettingsRow(id: "deadlines_home", kind: .toggle(key: "deadlines_home", title: "Show Deadlines on Home")),
                SettingsRow(id: "ct_home_lead", kind: .daysMenu(key: "ct_home_lead", title: "Exam Timetable Visibility", presets: [1, 3, 7])),
            ]
        ),
        SettingsSection(
            id: "brightspace", header: "Brightspace",
            footer: "In Brightspace open Calendar, tap Subscribe, copy the link and paste it here.",
            rows: [SettingsRow(id: "deadlines_url", kind: .text(key: "deadlines_url", title: "Calendar Link", placeholder: "Paste link"))]
        ),
        SettingsSection(id: "pages", header: nil, footer: nil, rows: [
            SettingsRow(id: "notifications_page", kind: .page(title: "Notifications", action: "notifications")),
            SettingsRow(id: "campus_page", kind: .page(title: "Campus Map Preferences", action: "campus")),
        ]),
        SettingsSection(
            id: "general", header: "General", footer: nil,
            rows: [
                SettingsRow(id: "barcode_more", kind: .toggle(key: "barcode_more", title: "Barcode on More")),
                SettingsRow(id: "haptics", kind: .toggle(key: "haptics", title: "Haptics")),
            ] + (values.bool("haptics")
                ? [SettingsRow(id: "haptic_strength", kind: .slider(key: "haptic_strength", title: "Haptic Strength", minKey: "haptic_strength_min", maxKey: "haptic_strength_max", unit: "%", step: 5, ticks: true, test: false))]
                : []) + [
                SettingsRow(id: "face_id", kind: .toggle(key: "face_id", title: "Unlock with Biometrics")),
            ]
        ),
    ]
    main.append(contentsOf: [
        SettingsSection(id: "developer", header: nil, footer: nil, rows: [
            SettingsRow(id: "developer", kind: .page(title: "Developer Options", action: "developer")),
        ]),
        SettingsSection(id: "about", header: "About", footer: nil, rows: [
            SettingsRow(id: "about", kind: .info(title: "NP Stop!", detail: "Version \(values.string("version"))")),
        ]),
    ])
    return main
}

final class SettingsViewController: UIViewController, UITableViewDataSource, UITableViewDelegate {
    private var values: NativeSettingsValues
    private var sections: [SettingsSection]
    private let page: SettingsPage
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    /// Values being dragged right now (a slider or the preview), which win over Rust's copy
    /// until the finger lets go.
    private var live: [String: Int] = [:]
    private weak var previewView: SplashPreviewView?

    fileprivate init(values: NativeSettingsValues, page: SettingsPage = .main) {
        self.values = values
        self.page = page
        self.sections = buildSettingsSections(values, page: page)
        super.init(nibName: nil, bundle: nil)
        switch page {
        case .developer: title = "Developer Options"
        case .campus: title = "Preferences"
        case .notifications: title = "Notifications"
        case .main: title = "Settings"
        }
        navigationItem.largeTitleDisplayMode = .always
        navigationItem.backButtonDisplayMode = .minimal
    }

    /// The table is the page's whole view, so the large title follows its scrolling.
    override func loadView() {
        view = tableView
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.dataSource = self
        tableView.delegate = self
        tableView.cellLayoutMarginsFollowReadableWidth = true
        tableView.keyboardDismissMode = .onDrag
        tableView.register(SettingsToggleCell.self, forCellReuseIdentifier: "toggle")
        tableView.register(SettingsSegmentedCell.self, forCellReuseIdentifier: "segmented")
        tableView.register(SettingsSliderCell.self, forCellReuseIdentifier: "slider")
        tableView.register(SettingsValueCell.self, forCellReuseIdentifier: "value")
        tableView.register(SettingsMenuCell.self, forCellReuseIdentifier: "menu")
        tableView.register(SettingsActionCell.self, forCellReuseIdentifier: "action")
        tableView.register(SettingsTextCell.self, forCellReuseIdentifier: "text")
        tableView.register(SettingsPreviewCell.self, forCellReuseIdentifier: "preview")
        applyStyle()
    }

    func applyStyle() {
        let theme = NativeSettings.shared.theme
        guard isViewLoaded else { return }
        tableView.backgroundColor = theme.background
        tableView.separatorColor = theme.divider
        for cell in tableView.visibleCells {
            cell.backgroundColor = theme.surface
            (cell as? SettingsActionCell)?.applyTint(theme.primary)
            (cell as? SettingsValueCell)?.applyDot(theme.primary, from: values)
        }
        refreshPreview()
    }

    /// Take a new snapshot: rows that appear or disappear fade in and out, and the rest are
    /// refreshed in place, so a switch that was just flipped is never rebuilt under the finger.
    func apply(values newValues: NativeSettingsValues) {
        values = newValues
        let fresh = buildSettingsSections(newValues, page: page)
        guard isViewLoaded, tableView.window != nil, fresh.count == sections.count else {
            sections = fresh
            if isViewLoaded {
                tableView.reloadData()
            }
            return
        }
        var deletions: [IndexPath] = []
        var insertions: [IndexPath] = []
        for (index, section) in fresh.enumerated() {
            let oldIds = sections[index].rows.map { $0.id }
            let newIds = section.rows.map { $0.id }
            for (row, id) in oldIds.enumerated() where !newIds.contains(id) {
                deletions.append(IndexPath(row: row, section: index))
            }
            for (row, id) in newIds.enumerated() where !oldIds.contains(id) {
                insertions.append(IndexPath(row: row, section: index))
            }
        }
        let footersChanged = zip(sections, fresh).contains { $0.footer != $1.footer }
        let oldSections = sections
        sections = fresh
        if !deletions.isEmpty || !insertions.isEmpty {
            tableView.performBatchUpdates({
                self.tableView.deleteRows(at: deletions, with: .fade)
                self.tableView.insertRows(at: insertions, with: .fade)
            }, completion: nil)
        }
        for indexPath in tableView.indexPathsForVisibleRows ?? [] {
            guard let cell = tableView.cellForRow(at: indexPath), indexPath.section < sections.count,
                  indexPath.row < sections[indexPath.section].rows.count
            else { continue }
            configure(cell, with: sections[indexPath.section].rows[indexPath.row])
        }
        if footersChanged {
            for index in 0..<sections.count where oldSections[index].footer != sections[index].footer {
                if let footer = tableView.footerView(forSection: index) {
                    footer.textLabel?.text = sections[index].footer
                    footer.textLabel?.sizeToFit()
                }
            }
            UIView.performWithoutAnimation {
                self.tableView.beginUpdates()
                self.tableView.endUpdates()
            }
        }
    }

    // MARK: Live editing

    private func effective(_ key: String, _ fallback: Int) -> Int {
        live[key] ?? values.int(key, fallback)
    }

    /// Show the current (possibly mid-drag) size, zoom and position in the preview.
    private func refreshPreview() {
        guard let preview = previewView else { return }
        let theme = NativeSettings.shared.theme
        preview.stage = CGSize(
            width: CGFloat(max(values.double("stage_w", 390), 1)),
            height: CGFloat(max(values.double("stage_h", 640), 1))
        )
        preview.accent = theme.primary
        preview.customPicture = values.bool("has_gif")
        preview.scalePercent = effective("scale", 100)
        preview.zoomPercent = effective("zoom", 100)
        preview.panX = effective("pan_x", 0)
        preview.panY = effective("pan_y", 0)
    }

    /// Move the sliders along while the preview is pinched.
    private func refreshSliders() {
        for indexPath in tableView.indexPathsForVisibleRows ?? [] {
            guard indexPath.section < sections.count, indexPath.row < sections[indexPath.section].rows.count,
                  case .slider = sections[indexPath.section].rows[indexPath.row].kind,
                  let cell = tableView.cellForRow(at: indexPath)
            else { continue }
            configure(cell, with: sections[indexPath.section].rows[indexPath.row])
        }
    }

    /// The finger left the preview: save what it changed.
    private func commitLive() {
        let changes = live
        live.removeAll()
        for (key, value) in changes where key != "pan_x" && key != "pan_y" {
            values.set(key, value)
            NativeSettings.shared.change(key, String(value))
        }
        if changes["pan_x"] != nil || changes["pan_y"] != nil {
            let x = changes["pan_x"] ?? values.int("pan_x", 0)
            let y = changes["pan_y"] ?? values.int("pan_y", 0)
            values.set("pan_x", x)
            values.set("pan_y", y)
            NativeSettings.shared.change("pan", "\(x),\(y)")
        }
        refreshPreview()
        refreshSliders()
    }

    func tableView(_ tableView: UITableView, heightForRowAt indexPath: IndexPath) -> CGFloat {
        guard case .preview = sections[indexPath.section].rows[indexPath.row].kind else {
            return UITableView.automaticDimension
        }
        let stageWidth = max(values.double("stage_w", 390), 1)
        let stageHeight = max(values.double("stage_h", 640), 1)
        let available = tableView.bounds.width - 72
        var width = min(max(available * 0.6, 120), 240)
        var height = width * CGFloat(stageHeight / stageWidth)
        if height > 360 {
            width *= 360 / height
            height = 360
        }
        // The phone's bezel and some air above and below.
        return height + 10 + 24
    }

    // MARK: Table

    func numberOfSections(in tableView: UITableView) -> Int { sections.count }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        sections[section].rows.count
    }

    func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        sections[section].header
    }

    func tableView(_ tableView: UITableView, titleForFooterInSection section: Int) -> String? {
        sections[section].footer
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let row = sections[indexPath.section].rows[indexPath.row]
        let identifier: String
        switch row.kind {
        case .toggle: identifier = "toggle"
        case .segmented: identifier = "segmented"
        case .slider: identifier = "slider"
        case .daysMenu, .optionMenu: identifier = "menu"
        case .preview: identifier = "preview"
        case .themes, .info, .picture, .page: identifier = "value"
        case .text: identifier = "text"
        case .action: identifier = "action"
        }
        let cell = tableView.dequeueReusableCell(withIdentifier: identifier, for: indexPath)
        configure(cell, with: row)
        return cell
    }

    /// Where the line between two rows starts (the same on every row, whatever it shows).
    private static let rowSeparatorInset = UIEdgeInsets(top: 0, left: 20, bottom: 0, right: 0)

    /// "Custom…": a small pop-up with a number pad for how many days, and Save.
    private func askForCustomDays(key: String, current: Int) {
        let alert = UIAlertController(
            title: "Custom Days",
            message: "Show the CT/Exam card on your home tab this many days before your CT/Exam (1 to 365).",
            preferredStyle: .alert
        )
        alert.addTextField { field in
            field.keyboardType = .numberPad
            field.placeholder = "Days"
            field.text = String(current)
            field.clearButtonMode = .never
        }
        let putKeyboardAway = { [weak self, weak alert] in
            alert?.textFields?.first?.resignFirstResponder()
            self?.view.window?.endEditing(true)
            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        }
        let save = UIAlertAction(title: "Save", style: .default) { [weak self, weak alert] _ in
            putKeyboardAway()
            let text = alert?.textFields?.first?.text ?? ""
            guard let days = Int(text.trimmingCharacters(in: .whitespaces)), days >= 1 else { return }
            let held = min(days, 365)
            self?.values.set(key, held)
            NativeSettings.shared.change(key, String(held))
            Haptics.light()
        }
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel) { _ in putKeyboardAway() })
        alert.addAction(save)
        alert.preferredAction = save
        // Save is only on for a whole number of days.
        if let field = alert.textFields?.first {
            field.addAction(
                UIAction { [weak field] _ in
                    let text = field?.text ?? ""
                    save.isEnabled = Int(text.trimmingCharacters(in: .whitespaces)).map { $0 >= 1 } ?? false
                },
                for: .editingChanged
            )
        }
        present(alert, animated: true)
    }

    private func configure(_ cell: UITableViewCell, with row: SettingsRow) {
        let theme = NativeSettings.shared.theme
        cell.backgroundColor = theme.surface
        switch row.kind {
        case let .toggle(key, title):
            guard let cell = cell as? SettingsToggleCell else { return }
            cell.textLabel?.text = title
            let on = values.bool(key)
            if cell.toggle.isOn != on {
                cell.toggle.setOn(on, animated: cell.window != nil)
            }
            cell.onChange = { value in
                NativeSettings.shared.change(key, value ? "1" : "0")
            }
        case let .segmented(key, title, options):
            guard let cell = cell as? SettingsSegmentedCell else { return }
            cell.configure(title: title, options: options)
            let index = min(max(values.int(key), 0), options.count - 1)
            if cell.control.selectedSegmentIndex != index {
                cell.control.selectedSegmentIndex = index
            }
            cell.onChange = { value in
                Haptics.selection()
                NativeSettings.shared.change(key, String(value))
            }
        case let .slider(key, title, minKey, maxKey, unit, step, ticks, test):
            guard let cell = cell as? SettingsSliderCell else { return }
            cell.configure(
                title: title,
                minimum: values.int(minKey, 0),
                maximum: values.int(maxKey, 100),
                value: effective(key, key == "haptic_pair_gap" ? 55 : 100),
                unit: unit,
                step: step,
                ticks: ticks
            )
            cell.onLive = { [weak self] value in
                self?.live[key] = value
                if key == "haptic_strength" {
                    // The tap for this very step is already as strong as the slider says.
                    Haptics.strength = CGFloat(value) / 100
                }
                if key == "haptic_pair_gap" {
                    Haptics.pairGap = Double(value) / 1000
                }
                self?.refreshPreview()
            }
            cell.onCommit = { [weak self] value in
                self?.live[key] = nil
                self?.values.set(key, value)
                NativeSettings.shared.change(key, String(value))
                if test {
                    Haptics.pairGap = Double(value) / 1000
                    Haptics.pressPair()
                }
                self?.refreshPreview()
            }
        case let .optionMenu(key, title, options):
            guard let cell = cell as? SettingsMenuCell else { return }
            let current = values.int(key)
            cell.textLabel?.text = title
            cell.textLabel?.textColor = .label
            // A choice that is no longer there (an app taken off the phone) shows as the first.
            cell.detailTextLabel?.text = (options.first { $0.code == current } ?? options.first)?.name
            cell.imageView?.image = nil
            cell.separatorInset = Self.rowSeparatorInset
            let chosen = options.contains { $0.code == current } ? current : (options.first?.code ?? current)
            cell.setMenu(UIMenu(children: options.map { option in
                UIAction(title: option.name, state: option.code == chosen ? .on : .off) { [weak self] _ in
                    Haptics.selection()
                    self?.values.set(key, option.code)
                    NativeSettings.shared.change(key, String(option.code))
                }
            }))
        case let .daysMenu(key, title, presets):
            guard let cell = cell as? SettingsMenuCell else { return }
            let days = max(values.int(key, 7), 1)
            cell.textLabel?.text = title
            cell.textLabel?.textColor = .label
            cell.detailTextLabel?.text = dayWord(days)
            cell.imageView?.image = nil
            cell.separatorInset = Self.rowSeparatorInset
            var actions: [UIAction] = presets.map { preset in
                UIAction(title: dayWord(preset), state: days == preset ? .on : .off) { [weak self] _ in
                    Haptics.selection()
                    self?.values.set(key, preset)
                    NativeSettings.shared.change(key, String(preset))
                }
            }
            actions.append(
                UIAction(
                    title: "Custom…", image: UIImage(systemName: "pencil"),
                    state: presets.contains(days) ? .off : .on
                ) { [weak self] _ in
                    // The menu has to be gone before the alert comes up.
                    DispatchQueue.main.async { self?.askForCustomDays(key: key, current: days) }
                }
            )
            cell.setMenu(UIMenu(children: actions))
        case .preview:
            guard let cell = cell as? SettingsPreviewCell else { return }
            previewView = cell.preview
            cell.preview.onBegin = nil
            cell.preview.onChange = { [weak self] key, value in
                self?.live[key] = value
                self?.refreshSliders()
            }
            cell.preview.onEnd = { [weak self] in
                self?.commitLive()
            }
            refreshPreview()
        case .themes:
            guard let cell = cell as? SettingsValueCell else { return }
            cell.textLabel?.text = "Themes"
            cell.textLabel?.textColor = .label
            cell.detailTextLabel?.text = values.string("color_theme_name")
            cell.accessoryType = .disclosureIndicator
            cell.selectionStyle = .default
            cell.applyDot(theme.primary, from: values)
            // The line under Themes runs the full width like the others, not from the text.
            cell.separatorInset = Self.rowSeparatorInset
            cell.useRoundedHighlight(dark: theme.dark)
        case let .picture(title, remove):
            guard let cell = cell as? SettingsValueCell else { return }
            cell.textLabel?.text = title
            cell.textLabel?.textColor = remove ? .systemRed : .label
            cell.detailTextLabel?.text = nil
            cell.accessoryType = remove ? .none : .disclosureIndicator
            cell.selectionStyle = .default
            cell.imageView?.image = nil
            cell.separatorInset = Self.rowSeparatorInset
            cell.useRoundedHighlight(dark: theme.dark)
        case let .text(key, title, placeholder):
            guard let cell = cell as? SettingsTextCell else { return }
            cell.configure(
                title: title, placeholder: placeholder, text: values.string(key),
                maxLength: key == "deadlines_url" ? 800 : values.int("nickname_max", 24),
                isLink: key == "deadlines_url"
            )
            cell.onChange = { text in
                NativeSettings.shared.change(key, text)
            }
        case let .info(title, detail):
            guard let cell = cell as? SettingsValueCell else { return }
            cell.textLabel?.text = title
            cell.textLabel?.textColor = .label
            cell.detailTextLabel?.text = detail
            cell.accessoryType = .none
            cell.selectionStyle = .none
            cell.imageView?.image = nil
            cell.separatorInset = Self.rowSeparatorInset
        case let .page(title, _):
            guard let cell = cell as? SettingsValueCell else { return }
            cell.textLabel?.text = title
            cell.textLabel?.textColor = .label
            cell.detailTextLabel?.text = nil
            cell.accessoryType = .disclosureIndicator
            cell.selectionStyle = .default
            cell.imageView?.image = nil
            cell.separatorInset = Self.rowSeparatorInset
            cell.useRoundedHighlight(dark: theme.dark)
        case let .action(_, title):
            guard let cell = cell as? SettingsActionCell else { return }
            cell.textLabel?.text = title
            cell.applyTint(theme.primary)
            cell.useRoundedHighlight(dark: theme.dark)
        }
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let row = sections[indexPath.section].rows[indexPath.row]
        switch row.kind {
        case .themes:
            Haptics.light()
            NativeSettings.shared.change("screen", "colors")
        case let .picture(_, remove):
            Haptics.light()
            view.endEditing(true)
            if remove {
                ProfilePictureFlow.removeSaved()
            } else {
                // Straight to the photo library.
                ProfilePictureFlow.shared.start()
            }
        case let .action(event, _):
            Haptics.light()
            if event == "open_system_notifications" {
                // The app's own page in iOS Settings → Notifications.
                var target = UIApplication.openSettingsURLString
                if #available(iOS 16.0, *) {
                    target = UIApplication.openNotificationSettingsURLString
                }
                if let url = URL(string: target) {
                    UIApplication.shared.open(url)
                }
                break
            }
            NativeSettings.shared.change(event, "")
        case let .page(_, action):
            Haptics.light()
            if action == "developer" {
                NativeSettings.shared.pushDeveloper()
            } else if action == "campus" {
                NativeSettings.shared.pushCampus()
            } else if action == "notifications" {
                NativeSettings.shared.pushNotifications()
            } else if action == "diagnostics" {
                NativeSettings.shared.change("open_diagnostics", "")
            }
        default:
            break
        }
    }

    func tableView(_ tableView: UITableView, shouldHighlightRowAt indexPath: IndexPath) -> Bool {
        switch sections[indexPath.section].rows[indexPath.row].kind {
        case .themes, .action, .picture, .page: return true
        default: return false
        }
    }
}

// MARK: Cells

final class SettingsToggleCell: UITableViewCell {
    let toggle = UISwitch()
    var onChange: ((Bool) -> Void)?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .default, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        accessoryView = toggle
        textLabel?.numberOfLines = 0
        toggle.addTarget(self, action: #selector(changed), for: .valueChanged)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    @objc private func changed() {
        onChange?(toggle.isOn)
    }
}

final class SettingsSegmentedCell: UITableViewCell {
    let control = UISegmentedControl()
    private let titleLabel = UILabel()
    var onChange: ((Int) -> Void)?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .default, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        titleLabel.font = UIFont.preferredFont(forTextStyle: .body)
        titleLabel.textColor = .label
        let stack = UIStackView(arrangedSubviews: [titleLabel, control])
        stack.axis = .vertical
        stack.spacing = 10
        stack.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(stack)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 11),
            stack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -11),
            stack.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
        control.addTarget(self, action: #selector(changed), for: .valueChanged)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(title: String?, options: [String]) {
        titleLabel.text = title
        titleLabel.isHidden = title == nil
        if control.numberOfSegments != options.count {
            control.removeAllSegments()
            for (index, option) in options.enumerated() {
                control.insertSegment(withTitle: option, at: index, animated: false)
            }
        }
    }

    @objc private func changed() {
        onChange?(control.selectedSegmentIndex)
    }
}

final class SettingsSliderCell: UITableViewCell {
    private let titleLabel = UILabel()
    private let valueLabel = UILabel()
    private let slider = UISlider()
    private var lastStep = Int.min
    private var unit = "%"
    private var stepSize = 5
    private var ticks = true
    var onLive: ((Int) -> Void)?
    var onCommit: ((Int) -> Void)?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .default, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        titleLabel.font = UIFont.preferredFont(forTextStyle: .body)
        titleLabel.textColor = .label
        valueLabel.font = UIFont.monospacedDigitSystemFont(
            ofSize: UIFont.preferredFont(forTextStyle: .body).pointSize, weight: .regular
        )
        valueLabel.textColor = .secondaryLabel
        valueLabel.textAlignment = .right
        valueLabel.setContentHuggingPriority(.required, for: .horizontal)
        let top = UIStackView(arrangedSubviews: [titleLabel, valueLabel])
        top.axis = .horizontal
        let stack = UIStackView(arrangedSubviews: [top, slider])
        stack.axis = .vertical
        stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(stack)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 11),
            stack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -11),
            stack.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
        slider.isContinuous = true
        slider.addTarget(self, action: #selector(moved), for: .valueChanged)
        slider.addTarget(self, action: #selector(released), for: [.touchUpInside, .touchUpOutside, .touchCancel])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(title: String, minimum: Int, maximum: Int, value: Int, unit: String, step: Int, ticks: Bool) {
        self.unit = unit
        self.stepSize = max(step, 1)
        self.ticks = ticks
        titleLabel.text = title
        slider.minimumValue = Float(minimum)
        slider.maximumValue = Float(maximum)
        // A finger on the slider owns its value; Rust's copy catches up when it lets go.
        if !slider.isTracking {
            slider.value = Float(value)
            valueLabel.text = "\(value)\(unit)"
            lastStep = value
        }
    }

    private func step() -> Int {
        let size = Float(stepSize)
        let snapped = (slider.value / size).rounded() * size
        return Int(min(max(snapped, slider.minimumValue), slider.maximumValue))
    }

    @objc private func moved() {
        let now = step()
        guard now != lastStep else { return }
        lastStep = now
        valueLabel.text = "\(now)\(unit)"
        onLive?(now)
        if ticks {
            Haptics.selection()
        }
    }

    @objc private func released() {
        let now = step()
        slider.setValue(Float(now), animated: true)
        valueLabel.text = "\(now)\(unit)"
        lastStep = now
        onCommit?(now)
    }
}

final class SettingsPreviewCell: UITableViewCell {
    let preview = SplashPreviewView()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .default, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        contentView.addSubview(preview)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        // The row is as tall as the phone plus air; the phone has the stage's proportions.
        let height = max(contentView.bounds.height - 24, 20)
        let stage = preview.stage
        let screenHeight = height - 10
        let screenWidth = screenHeight * stage.width / max(stage.height, 1)
        preview.frame = CGRect(
            x: (contentView.bounds.width - (screenWidth + 10)) / 2, y: 12,
            width: screenWidth + 10, height: height
        )
    }
}

/// A title with its current value and up/down chevrons at the right; a tap opens a pop-up menu
/// (the system's own, anchored to the row).
final class SettingsMenuCell: UITableViewCell {
    private let button = UIButton(type: .system)

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .value1, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        let chevrons = UIImageView(image: UIImage(systemName: "chevron.up.chevron.down"))
        chevrons.tintColor = .tertiaryLabel
        chevrons.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: 13, weight: .semibold)
        chevrons.sizeToFit()
        accessoryView = chevrons
        // As tall as the other rows (the system only gives the minimum to rows it lays out itself).
        let tall = contentView.heightAnchor.constraint(greaterThanOrEqualToConstant: 52)
        tall.priority = UILayoutPriority(999)
        tall.isActive = true
        // The menu opens from the button it belongs to, so the button is only the value and the
        // chevrons at the right (on the cell itself, as the chevrons are outside the content view):
        // the menu then comes out of the arrow, not out of the left edge of a row-wide button.
        button.showsMenuAsPrimaryAction = true
        button.translatesAutoresizingMaskIntoConstraints = false
        addSubview(button)
        NSLayoutConstraint.activate([
            button.topAnchor.constraint(equalTo: topAnchor),
            button.bottomAnchor.constraint(equalTo: bottomAnchor),
            button.trailingAnchor.constraint(equalTo: trailingAnchor),
            button.widthAnchor.constraint(equalToConstant: 150),
        ])
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        bringSubviewToFront(button)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func setMenu(_ menu: UIMenu) {
        button.menu = menu
    }
}

final class SettingsValueCell: UITableViewCell {
    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .value1, reuseIdentifier: reuseIdentifier)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    /// The little colour dot in front of the Themes row.
    func applyDot(_ color: UIColor, from values: NativeSettingsValues) {
        guard textLabel?.text == "Themes" else { return }
        let size = CGSize(width: 22, height: 22)
        let image = UIGraphicsImageRenderer(size: size).image { _ in
            color.setFill()
            UIBezierPath(ovalIn: CGRect(origin: .zero, size: size)).fill()
        }
        imageView?.image = image
    }
}

/// A row with a title and a text field at the right (the nickname).
final class SettingsTextCell: UITableViewCell, UITextFieldDelegate {
    private let titleLabel = UILabel()
    let field = UITextField()
    private var maxLength = 24
    var onChange: ((String) -> Void)?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .default, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        titleLabel.font = UIFont.preferredFont(forTextStyle: .body)
        titleLabel.textColor = .label
        titleLabel.setContentHuggingPriority(.required, for: .horizontal)
        titleLabel.setContentCompressionResistancePriority(.required, for: .horizontal)
        field.font = UIFont.preferredFont(forTextStyle: .body)
        field.textAlignment = .right
        field.textColor = .secondaryLabel
        field.returnKeyType = .done
        field.autocorrectionType = .no
        field.autocapitalizationType = .words
        field.clearButtonMode = .never
        field.delegate = self
        field.addTarget(self, action: #selector(edited), for: .editingChanged)
        field.addTarget(self, action: #selector(returned), for: .editingDidEndOnExit)
        let stack = UIStackView(arrangedSubviews: [titleLabel, field])
        stack.axis = .horizontal
        stack.spacing = 12
        stack.alignment = .center
        stack.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(stack)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 11),
            stack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -11),
            stack.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(title: String, placeholder: String, text: String, maxLength: Int, isLink: Bool = false) {
        titleLabel.text = title
        field.placeholder = placeholder
        self.maxLength = max(maxLength, 1)
        // A link is typed (or pasted) as it is: no capitals, the web keyboard.
        field.keyboardType = isLink ? .URL : .default
        field.autocapitalizationType = isLink ? .none : .words
        // What is being typed belongs to the finger; the app's copy catches up afterwards.
        if !field.isFirstResponder, field.text != text {
            field.text = text
        }
    }

    @objc private func edited() {
        var text = field.text ?? ""
        if text.count > maxLength {
            text = String(text.prefix(maxLength))
            field.text = text
        }
        onChange?(text)
    }

    /// Put the keyboard away, whichever view of the app it belongs to.
    private func dismissKeyboard() {
        field.resignFirstResponder()
        window?.endEditing(true)
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }

    @objc private func returned() {
        dismissKeyboard()
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        dismissKeyboard()
        return true
    }

    func textFieldDidEndEditing(_ textField: UITextField) {
        // Show the cleaned-up nickname (no stray spaces) once typing is over.
        let cleaned = (textField.text ?? "").split(separator: " ").joined(separator: " ")
        if cleaned != textField.text {
            textField.text = cleaned
        }
        onChange?(cleaned)
    }
}

/// The pressed look of a tappable row: a rounded highlight inset from the edges of its group, so
/// the group's rounded corners and sides stay visible while a row is held.
final class RoundedHighlightView: UIView {
    private let pill = UIView()
    let dark: Bool

    init(dark: Bool) {
        self.dark = dark
        super.init(frame: .zero)
        backgroundColor = .clear
        pill.backgroundColor = dark ? UIColor(white: 1, alpha: 0.12) : UIColor(white: 0, alpha: 0.08)
        pill.layer.cornerCurve = .continuous
        addSubview(pill)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        pill.frame = bounds.insetBy(dx: 8, dy: 3)
        pill.layer.cornerRadius = min(pill.bounds.height / 2, 22)
    }
}

extension UITableViewCell {
    func useRoundedHighlight(dark: Bool) {
        if (selectedBackgroundView as? RoundedHighlightView)?.dark != dark {
            selectedBackgroundView = RoundedHighlightView(dark: dark)
        }
    }
}

final class SettingsActionCell: UITableViewCell {
    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .default, reuseIdentifier: reuseIdentifier)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func applyTint(_ color: UIColor) {
        textLabel?.textColor = color
    }
}

// MARK: - Themes

final class ThemesViewController: UIViewController, UICollectionViewDataSource, UICollectionViewDelegateFlowLayout {
    private var values: NativeSettingsValues
    private let collectionView: UICollectionView
    private weak var customHeader: ThemeCustomHeader?

    init(values: NativeSettingsValues) {
        self.values = values
        let layout = UICollectionViewFlowLayout()
        layout.minimumInteritemSpacing = 10
        layout.minimumLineSpacing = 10
        layout.sectionInset = UIEdgeInsets(top: 12, left: 16, bottom: 24, right: 16)
        collectionView = UICollectionView(frame: .zero, collectionViewLayout: layout)
        super.init(nibName: nil, bundle: nil)
        title = "Themes"
        navigationItem.largeTitleDisplayMode = .always
        navigationItem.backButtonDisplayMode = .minimal
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func loadView() {
        view = collectionView
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        collectionView.dataSource = self
        collectionView.delegate = self
        collectionView.alwaysBounceVertical = true
        collectionView.register(ThemeTileCell.self, forCellWithReuseIdentifier: "tile")
        collectionView.register(
            ThemeCustomHeader.self,
            forSupplementaryViewOfKind: UICollectionView.elementKindSectionHeader,
            withReuseIdentifier: "custom"
        )
        applyStyle()
    }

    override func viewWillTransition(to size: CGSize, with coordinator: UIViewControllerTransitionCoordinator) {
        super.viewWillTransition(to: size, with: coordinator)
        collectionView.collectionViewLayout.invalidateLayout()
    }

    func applyStyle() {
        guard isViewLoaded else { return }
        collectionView.backgroundColor = NativeSettings.shared.theme.background
        for case let cell as ThemeTileCell in collectionView.visibleCells {
            cell.applyStyle(NativeSettings.shared.theme)
        }
        customHeader?.applyStyle(NativeSettings.shared.theme)
    }

    func apply(values newValues: NativeSettingsValues) {
        let changed = newValues.themes.count != values.themes.count
        values = newValues
        guard isViewLoaded else { return }
        customHeader?.update(values: newValues)
        if changed {
            collectionView.reloadData()
            return
        }
        for indexPath in collectionView.indexPathsForVisibleItems {
            if let cell = collectionView.cellForItem(at: indexPath) as? ThemeTileCell {
                configure(cell, at: indexPath.item)
            }
        }
    }

    private func configure(_ cell: ThemeTileCell, at index: Int) {
        let themes = values.themes
        guard index < themes.count else { return }
        let entry = themes[index]
        let id = entry["id"] as? String ?? ""
        cell.configure(
            name: entry["name"] as? String ?? "",
            light: nativeSettingsColor(UInt32((entry["light"] as? NSNumber)?.uint32Value ?? 0)),
            dark: nativeSettingsColor(UInt32((entry["dark"] as? NSNumber)?.uint32Value ?? 0)),
            selected: id == values.string("color_theme"),
            theme: NativeSettings.shared.theme
        )
    }

    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        values.themes.count
    }

    func collectionView(
        _ collectionView: UICollectionView,
        viewForSupplementaryElementOfKind kind: String,
        at indexPath: IndexPath
    ) -> UICollectionReusableView {
        let view = collectionView.dequeueReusableSupplementaryView(
            ofKind: kind, withReuseIdentifier: "custom", for: indexPath
        )
        if let header = view as? ThemeCustomHeader {
            header.update(values: values)
            header.applyStyle(NativeSettings.shared.theme)
            header.onChange = { key, color in
                NativeSettings.shared.change(key, color.npgoHex)
            }
            customHeader = header
        }
        return view
    }

    func collectionView(
        _ collectionView: UICollectionView,
        layout collectionViewLayout: UICollectionViewLayout,
        referenceSizeForHeaderInSection section: Int
    ) -> CGSize {
        let insets = collectionView.adjustedContentInset
        return CGSize(width: collectionView.bounds.width - insets.left - insets.right, height: ThemeCustomHeader.height)
    }

    func collectionView(_ collectionView: UICollectionView, cellForItemAt indexPath: IndexPath) -> UICollectionViewCell {
        let cell = collectionView.dequeueReusableCell(withReuseIdentifier: "tile", for: indexPath)
        if let tile = cell as? ThemeTileCell {
            configure(tile, at: indexPath.item)
        }
        return cell
    }

    func collectionView(_ collectionView: UICollectionView, didSelectItemAt indexPath: IndexPath) {
        let themes = values.themes
        guard indexPath.item < themes.count, let id = themes[indexPath.item]["id"] as? String else { return }
        if id != values.string("color_theme") {
            Haptics.selection()
            NativeSettings.shared.change("color_theme", id)
        }
    }

    func collectionView(
        _ collectionView: UICollectionView,
        layout collectionViewLayout: UICollectionViewLayout,
        sizeForItemAt indexPath: IndexPath
    ) -> CGSize {
        let safe = collectionView.adjustedContentInset
        let available = collectionView.bounds.width - safe.left - safe.right
        let columns: CGFloat = available > 600 ? 5 : 3
        let insets: CGFloat = 32
        let gaps = 10 * (columns - 1)
        let width = floor((available - insets - gaps) / columns)
        return CGSize(width: max(width, 60), height: 100)
    }
}

extension UIColor {
    /// "RRGGBB", for the two custom theme colours.
    var npgoHex: String {
        var red: CGFloat = 0, green: CGFloat = 0, blue: CGFloat = 0, alpha: CGFloat = 0
        getRed(&red, green: &green, blue: &blue, alpha: &alpha)
        return String(
            format: "%02X%02X%02X",
            Int((red * 255).rounded()), Int((green * 255).rounded()), Int((blue * 255).rounded())
        )
    }
}

/// The top of the Themes page: the two colours of the student's own theme.
final class ThemeCustomHeader: UICollectionReusableView {
    static let height: CGFloat = 176 + 168

    private let card = UIView()
    private let titleLabel = UILabel()
    private let noteLabel = UILabel()
    private let mainLabel = UILabel()
    private let secondLabel = UILabel()
    private let mainWell = UIColorWell()
    private let secondWell = UIColorWell()
    // The CT colour card: one colour, whichever theme is chosen.
    private let ctCard = UIView()
    private let ctTitleLabel = UILabel()
    private let ctNoteLabel = UILabel()
    private let ctLabel = UILabel()
    private let ctWell = UIColorWell()
    private let ctReset = UIButton(type: .system)
    private var pending: [String: DispatchWorkItem] = [:]
    var onChange: ((String, UIColor) -> Void)?

    override init(frame: CGRect) {
        super.init(frame: frame)
        card.layer.cornerRadius = 16
        card.layer.cornerCurve = .continuous
        titleLabel.text = "Custom Theme"
        titleLabel.font = UIFont.systemFont(ofSize: 17, weight: .semibold)
        noteLabel.text = "Pick two colours and the whole app follows."
        noteLabel.font = UIFont.systemFont(ofSize: 13)
        noteLabel.textColor = .secondaryLabel
        mainLabel.text = "Main colour"
        secondLabel.text = "Second colour"
        for label in [mainLabel, secondLabel] {
            label.font = UIFont.systemFont(ofSize: 16)
        }
        mainWell.title = "Main colour"
        secondWell.title = "Second colour"
        for well in [mainWell, secondWell] {
            well.supportsAlpha = false
        }
        mainWell.addTarget(self, action: #selector(mainChanged), for: .valueChanged)
        secondWell.addTarget(self, action: #selector(secondChanged), for: .valueChanged)
        addSubview(card)
        for view in [titleLabel, noteLabel, mainLabel, secondLabel, mainWell, secondWell] {
            card.addSubview(view)
        }

        ctCard.layer.cornerRadius = 16
        ctCard.layer.cornerCurve = .continuous
        ctTitleLabel.text = "CT Colour"
        ctTitleLabel.font = UIFont.systemFont(ofSize: 17, weight: .semibold)
        ctNoteLabel.text = "The next CT and exam card on Home. Works with any theme."
        ctNoteLabel.font = UIFont.systemFont(ofSize: 13)
        ctNoteLabel.textColor = .secondaryLabel
        ctNoteLabel.numberOfLines = 2
        ctLabel.text = "Colour"
        ctLabel.font = UIFont.systemFont(ofSize: 16)
        ctWell.title = "CT colour"
        ctWell.supportsAlpha = false
        ctWell.addTarget(self, action: #selector(ctChanged), for: .valueChanged)
        ctReset.setTitle("Use the theme's red", for: .normal)
        ctReset.titleLabel?.font = UIFont.systemFont(ofSize: 15)
        ctReset.contentHorizontalAlignment = .leading
        ctReset.addTarget(self, action: #selector(ctResetTapped), for: .touchUpInside)
        addSubview(ctCard)
        for view in [ctTitleLabel, ctNoteLabel, ctLabel, ctWell, ctReset] {
            ctCard.addSubview(view)
        }
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        card.frame = CGRect(x: 16, y: 8, width: bounds.width - 32, height: 164)
        let width = card.bounds.width
        ctCard.frame = CGRect(x: 16, y: 184, width: bounds.width - 32, height: bounds.height - 184 - 4)
        ctTitleLabel.frame = CGRect(x: 16, y: 14, width: width - 32, height: 22)
        ctNoteLabel.frame = CGRect(x: 16, y: 38, width: width - 32, height: 36)
        ctLabel.frame = CGRect(x: 16, y: 80, width: width - 80, height: 36)
        ctWell.frame = CGRect(x: width - 16 - 36, y: 80, width: 36, height: 36)
        ctReset.frame = CGRect(x: 16, y: 120, width: width - 32, height: 30)
        titleLabel.frame = CGRect(x: 16, y: 14, width: width - 32, height: 22)
        noteLabel.frame = CGRect(x: 16, y: 38, width: width - 32, height: 18)
        mainLabel.frame = CGRect(x: 16, y: 72, width: width - 80, height: 36)
        secondLabel.frame = CGRect(x: 16, y: 118, width: width - 80, height: 36)
        mainWell.frame = CGRect(x: width - 16 - 36, y: 72, width: 36, height: 36)
        secondWell.frame = CGRect(x: width - 16 - 36, y: 118, width: 36, height: 36)
    }

    func applyStyle(_ theme: NativeSettingsTheme) {
        card.backgroundColor = theme.surface
        card.layer.borderWidth = 1
        card.layer.borderColor = theme.divider.cgColor
        titleLabel.textColor = .label
        mainLabel.textColor = .label
        secondLabel.textColor = .label
        ctCard.backgroundColor = theme.surface
        ctCard.layer.borderWidth = 1
        ctCard.layer.borderColor = theme.divider.cgColor
        ctTitleLabel.textColor = .label
        ctLabel.textColor = .label
        ctReset.tintColor = theme.primary
    }

    /// Show the stored colours, without fighting a picker the student is dragging.
    func update(values: NativeSettingsValues) {
        let main = nativeSettingsColor(UInt32((values.raw["custom_theme_primary"] as? NSNumber)?.uint32Value ?? 0x2F6BFF))
        let second = nativeSettingsColor(UInt32((values.raw["custom_theme_secondary"] as? NSNumber)?.uint32Value ?? 0xFF8A3D))
        if mainWell.selectedColor?.npgoHex != main.npgoHex {
            mainWell.selectedColor = main
        }
        if secondWell.selectedColor?.npgoHex != second.npgoHex {
            secondWell.selectedColor = second
        }
        let ct = nativeSettingsColor(UInt32((values.raw["ct_color"] as? NSNumber)?.uint32Value ?? 0xFF3B30))
        if ctWell.selectedColor?.npgoHex != ct.npgoHex {
            ctWell.selectedColor = ct
        }
        ctReset.isHidden = !values.bool("ct_color_custom")
    }

    @objc private func ctChanged() {
        send("ct_color", ctWell.selectedColor)
    }

    @objc private func ctResetTapped() {
        Haptics.light()
        pending["ct_color"]?.cancel()
        onChange?("ct_color_reset", .clear)
    }

    @objc private func mainChanged() {
        send("custom_theme_primary", mainWell.selectedColor)
    }

    @objc private func secondChanged() {
        send("custom_theme_secondary", secondWell.selectedColor)
    }

    /// A drag across the colour wheel changes the colour many times a second; only the
    /// settled value is saved.
    private func send(_ key: String, _ color: UIColor?) {
        guard let color else { return }
        pending[key]?.cancel()
        let work = DispatchWorkItem { [weak self] in
            self?.onChange?(key, color)
        }
        pending[key] = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.12, execute: work)
    }
}

final class ThemeTileCell: UICollectionViewCell {
    private let swatch = UIView()
    private let lightHalf = UIView()
    private let darkHalf = UIView()
    private let nameLabel = UILabel()
    private let check = UIImageView()
    private var chosen = false

    override init(frame: CGRect) {
        super.init(frame: frame)
        contentView.layer.cornerRadius = 16
        contentView.layer.cornerCurve = .continuous
        swatch.layer.cornerRadius = 9
        swatch.layer.cornerCurve = .continuous
        swatch.clipsToBounds = true
        swatch.addSubview(lightHalf)
        swatch.addSubview(darkHalf)
        nameLabel.font = UIFont.systemFont(ofSize: 12, weight: .semibold)
        nameLabel.textAlignment = .center
        nameLabel.numberOfLines = 2
        nameLabel.textColor = .label
        check.image = UIImage(systemName: "checkmark.circle.fill")
        check.backgroundColor = .white
        check.layer.cornerRadius = 9
        check.isHidden = true
        contentView.addSubview(swatch)
        contentView.addSubview(nameLabel)
        contentView.addSubview(check)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let bounds = contentView.bounds
        swatch.frame = CGRect(x: 10, y: 10, width: bounds.width - 20, height: 38)
        lightHalf.frame = CGRect(x: 0, y: 0, width: swatch.bounds.width / 2, height: swatch.bounds.height)
        darkHalf.frame = CGRect(
            x: swatch.bounds.width / 2, y: 0,
            width: swatch.bounds.width / 2, height: swatch.bounds.height
        )
        nameLabel.frame = CGRect(x: 6, y: 52, width: bounds.width - 12, height: bounds.height - 58)
        check.frame = CGRect(x: swatch.frame.maxX - 22, y: swatch.frame.minY + 4, width: 18, height: 18)
    }

    func configure(name: String, light: UIColor, dark: UIColor, selected: Bool, theme: NativeSettingsTheme) {
        nameLabel.text = name
        lightHalf.backgroundColor = light
        darkHalf.backgroundColor = dark
        chosen = selected
        check.isHidden = !selected
        applyStyle(theme)
    }

    func applyStyle(_ theme: NativeSettingsTheme) {
        check.tintColor = theme.primary
        contentView.backgroundColor = chosen ? theme.primary.withAlphaComponent(0.14) : theme.surface
        contentView.layer.borderWidth = chosen ? 2 : 1
        contentView.layer.borderColor = (chosen ? theme.primary : theme.divider).cgColor
    }
}
