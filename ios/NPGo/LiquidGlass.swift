import UIKit
import QuartzCore

// MARK: - Liquid Glass helpers
//
// `UIGlassEffect` (iOS 26+) is looked up at runtime so the app still builds with an older
// Xcode and falls back to a system blur on older iOS versions.

enum LiquidGlass {
    /// A `UIGlassEffect`, or nil before iOS 26. `tint` colours the glass lightly.
    /// `interactive` asks the system glass to react to touches by itself (the iOS 26 press
    /// bounce and shimmer).
    static func makeEffect(tint: UIColor? = nil, interactive: Bool = false) -> UIVisualEffect? {
        guard let type = NSClassFromString("UIGlassEffect") as? NSObject.Type else {
            return nil
        }
        let object = type.init()
        if let tint, object.responds(to: NSSelectorFromString("setTintColor:")) {
            object.setValue(tint, forKey: "tintColor")
        }
        if interactive, object.responds(to: NSSelectorFromString("setInteractive:")) {
            object.setValue(true, forKey: "interactive")
        }
        return object as? UIVisualEffect
    }

    /// Give `view` a capsule outline (a circle when it is square) through iOS 26's corner
    /// configuration. Returns false when that API is unavailable, in which case the caller
    /// masks the view with a corner radius instead.
    static func applyNativeCapsule(to view: UIView) -> Bool {
        let setter = NSSelectorFromString("setCornerConfiguration:")
        let factory = NSSelectorFromString("capsuleConfiguration")
        guard view.responds(to: setter),
              let configClass = NSClassFromString("UICornerConfiguration"),
              (configClass as AnyObject).responds(to: factory),
              let config = (configClass as AnyObject).perform(factory)?.takeUnretainedValue()
        else {
            return false
        }
        view.setValue(config, forKey: "cornerConfiguration")
        return view.value(forKey: "cornerConfiguration") != nil
    }

    /// The view the native glass controls float over: the app's main (egui) view, or nil
    /// while a full-screen sheet such as sign-in or the scanner covers it.
    private static weak var cachedRoot: UIViewController?

    /// A system pop-up menu (a pill's ⋯ menu) is presented by UIKit over the root, but it is not
    /// a full-screen sheet: the controls under it stay where they are.
    private static func coversRoot(_ root: UIViewController) -> Bool {
        guard let presented = root.presentedViewController else { return false }
        // The filter popover (TogglePopover) floats over the controls too.
        if presented is TogglePopover { return false }
        let name = String(describing: type(of: presented))
        return !(name.contains("ContextMenu") || name.contains("UIMenu"))
    }

    /// While a sheet hides the controls, check back often; the moment the root is free again, wake
    /// the UI so it re-sends every control (nothing else would, when the UI is idle).
    private static var waiter: Timer?
    private static func wakeWhenFree() {
        guard waiter == nil else { return }
        waiter = Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { timer in
            guard let root = activeKeyWindow()?.rootViewController, !coversRoot(root) else { return }
            timer.invalidate()
            waiter = nil
            npgo_ios_on_insets_or_theme_changed()
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.08) {
                npgo_ios_on_insets_or_theme_changed()
            }
        }
    }

    static func hostView() -> UIView? {
        // Every glass layer asks for the host several times per frame; remember it.
        if let root = cachedRoot, root.view.window != nil {
            MetalSync.keepDrawableTimeout()
            if coversRoot(root) {
                wakeWhenFree()
                return nil
            }
            return root.view
        }
        guard let root = activeKeyWindow()?.rootViewController else {
            return nil
        }
        if coversRoot(root) {
            wakeWhenFree()
            return nil
        }
        cachedRoot = root
        MetalSync.ensure(root.view)
        return root.view
    }

    /// Where a glass view waits while its control is not on screen. Moving it out of sight keeps
    /// the view alive and visible to the system, so it never has to fade or materialise again
    /// (the blob that used to bloom when a hidden glass view came back).
    static let parkedCenter = CGPoint(x: -10_000, y: -10_000)
}

// MARK: - Clipping the page behind
//
// While one page slides over another (a push, a swipe back, a sheet) the page behind keeps its
// real glass controls. A native view cannot be cut by egui's page edge, so Rust sends the
// uncovered part of the screen each frame and every control that belongs to the page behind
// is masked to it: a full-width control stays whole, and only the part under the sliding page
// disappears, like everything egui draws.

@_cdecl("npgo_ios_set_glass_behind_clip")
public func npgo_ios_set_glass_behind_clip(
    _ active: Bool,
    _ left: Float,
    _ top: Float,
    _ right: Float,
    _ bottom: Float
) {
    let rect: CGRect? = active
        ? CGRect(
            x: CGFloat(left),
            y: CGFloat(top),
            width: CGFloat(max(0, right - left)),
            height: CGFloat(max(0, bottom - top))
        )
        : nil
    if Thread.isMainThread {
        BehindClip.rect = rect
    } else {
        DispatchQueue.main.async { BehindClip.rect = rect }
    }
}

enum BehindClip {
    /// The uncovered part of the screen in host coordinates, nil when nothing is behind.
    static var rect: CGRect?

    /// Clip `view` (a child of `host`) to the uncovered part when it belongs to the page
    /// behind; remove any clip otherwise. Cheap when nothing changes.
    static func apply(to view: UIView, behind: Bool, host: UIView) {
        guard behind, let rect else {
            if view.layer.mask != nil {
                view.layer.mask = nil
            }
            return
        }
        // A mask on a glass view makes the system render it in an extra offscreen pass every
        // frame. Only a control the page edge (or a sheet's top edge) actually cuts needs one.
        if rect.contains(view.frame) {
            if view.layer.mask != nil {
                view.layer.mask = nil
            }
            return
        }
        let local = view.convert(rect, from: host)
        let mask: CALayer
        if let existing = view.layer.mask {
            mask = existing
        } else {
            mask = CALayer()
            mask.backgroundColor = UIColor.black.cgColor
            view.layer.mask = mask
        }
        if mask.frame != local {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            mask.frame = local
            CATransaction.commit()
        }
    }
}

// MARK: - Keeping the native glass and egui in the same frame
//
// egui draws into a CAMetalLayer; the glass controls are UIKit views. Presented the usual way a
// Metal frame reaches the screen a frame or two after UIKit's own changes, so during a swipe
// the glass drifted off the page it belongs to. `presentsWithTransaction` makes the drawable
// appear in the very same Core Animation transaction as the glass views moved in that frame.

enum MetalSync {
    private static var done = false
    private static weak var layer: CAMetalLayer?
    private static var observing = false

    static func ensure(_ view: UIView) {
        if done { return }
        if let metal = metalLayer(in: view.layer) {
            layer = metal
            // Rust chooses per frame (see `setSyncPresent`); start on the ordinary path.
            metal.presentsWithTransaction = false
            metal.allowsNextDrawableTimeout = true
            done = true
            observeLifecycle()
            GlassWarmUp.schedule(on: view)
        }
    }

    /// The graphics library switches `allowsNextDrawableTimeout` off whenever it (re)configures the
    /// surface, which makes the next frame wait for a drawable with no time limit. When the screen
    /// is locked or the app is in the background no drawable comes back, so that wait never ends:
    /// the app freezes until the system gives up on it and closes it. With the limit on, a missing
    /// drawable only costs a skipped frame.
    static func keepDrawableTimeout() {
        guard let metal = layer else { return }
        if !metal.allowsNextDrawableTimeout {
            metal.allowsNextDrawableTimeout = true
        }
    }

    private static var syncHoldOffUntil: CFTimeInterval = 0

    /// Frames that must move in step with the native glass views (a page sliding, a scroll, a
    /// finger down) are presented inside the Core Animation transaction, which makes the CPU wait
    /// for the GPU. Resting frames use the ordinary non-blocking path: a display that stops
    /// handing out drawables can then never hold the app up while nothing is moving.
    static func setSyncPresent(_ on: Bool) {
        guard let metal = layer else { return }
        let want = on && CACurrentMediaTime() >= syncHoldOffUntil
        if metal.presentsWithTransaction != want {
            metal.presentsWithTransaction = want
        }
        keepDrawableTimeout()
    }

    /// The display did not return a drawable in time: stay on the ordinary path for a few seconds.
    static func drawableStalled() {
        syncHoldOffUntil = CACurrentMediaTime() + 3
        layer?.presentsWithTransaction = false
    }

    private static func observeLifecycle() {
        if observing { return }
        observing = true
        let center = NotificationCenter.default
        for name in [
            UIApplication.willEnterForegroundNotification,
            UIApplication.didBecomeActiveNotification,
            UIApplication.willResignActiveNotification,
        ] {
            center.addObserver(forName: name, object: nil, queue: .main) { _ in
                keepDrawableTimeout()
            }
        }
    }

    private static func metalLayer(in layer: CALayer) -> CAMetalLayer? {
        if let metal = layer as? CAMetalLayer { return metal }
        for sub in layer.sublayers ?? [] {
            if let found = metalLayer(in: sub) { return found }
        }
        return nil
    }
}

// MARK: - Warming up the native controls
//
// The first time a glass switch, slider, segmented control or button is shown, UIKit builds it
// and the system compiles its glass shaders: a hitch of several frames, which used to land on
// the first visit to Settings. A moment after launch one of each is shown, nearly invisible and
// out of reach of touches, so that cost is paid while nothing is moving.

enum GlassWarmUp {
    private static var started = false

    static func schedule(on host: UIView) {
        if started { return }
        started = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak host] in
            guard let host else { return }
            let slider = UISlider()
            let segments = UISegmentedControl(items: ["A", "B"])
            let pill = GlassPillView(id: 0xFFFF_FFF0)
            let views: [UIView] = [UISwitch(), slider, segments, pill]
            for (index, view) in views.enumerated() {
                if !(view is UISwitch) {
                    view.bounds = CGRect(x: 0, y: 0, width: 96, height: 44)
                }
                view.center = CGPoint(x: host.bounds.midX, y: host.bounds.midY + CGFloat(index) * 56)
                view.alpha = 0.02
                view.isUserInteractionEnabled = false
                host.addSubview(view)
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) {
                for view in views {
                    view.removeFromSuperview()
                }
            }
            // Spare switches and segmented controls, a few per run-loop turn so no single frame
            // is held up: enough for the Settings page.
            func stock(_ round: Int) {
                GlassSwitchLayer.shared.prepareSpares(min(12, round * 3))
                GlassSegmentLayer.shared.prepareSpares(min(4, round))
                if round < 4 {
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { stock(round + 1) }
                }
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) { stock(1) }
        }
    }
}

@_cdecl("npgo_ios_set_sync_present")
public func npgo_ios_set_sync_present(_ on: Bool) {
    if Thread.isMainThread {
        MetalSync.setSyncPresent(on)
    } else {
        DispatchQueue.main.async { MetalSync.setSyncPresent(on) }
    }
}

@_cdecl("npgo_ios_drawable_stalled")
public func npgo_ios_drawable_stalled() {
    if Thread.isMainThread {
        MetalSync.drawableStalled()
    } else {
        DispatchQueue.main.async { MetalSync.drawableStalled() }
    }
}
