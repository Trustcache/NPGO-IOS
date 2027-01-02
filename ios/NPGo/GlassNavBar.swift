import UIKit

// MARK: - Native tab bar
//
// The bottom bar is Apple's own `UITabBar`. Built against the iOS 26 SDK it is the real
// Liquid Glass tab bar: a floating glass capsule, the glass lens that bubbles up when you press
// and hold, drag, and the natural refraction fringing at its edge. Nothing of that is
// imitated by hand any more, so it behaves exactly like the tab bars of other iOS 26 apps.
//
// The app UI is drawn by egui into a Metal view. The tab bar floats above that view and is
// told by Rust each frame which tab is selected (`npgo_ios_set_native_nav`). Taps go back
// through `npgo_ios_on_nav_tap`.

@_cdecl("npgo_ios_set_native_nav")
public func npgo_ios_set_native_nav(
    _ visible: Bool,
    _ x: Float,
    _ y: Float,
    _ width: Float,
    _ height: Float,
    _ selected: Int32,
    _ unread: Int32,
    _ accent: UInt32,
    _ muted: UInt32,
    _ dark: Bool,
    _ clipY: Float
) {
    // The system sizes and places the bar itself. A rect taller than it is wide asks for the
    // iPad sidebar instead, and that is placed where Rust says.
    _ = muted
    let rail = height > width
        ? CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(width), height: CGFloat(height))
        : nil
    let config = GlassNavBar.Config(
        visible: visible,
        selected: Int(selected),
        unread: Int(unread),
        accent: glassColor(rgba: accent),
        dark: dark,
        clipY: CGFloat(clipY),
        rail: rail
    )
    if Thread.isMainThread {
        GlassNavBar.shared.apply(config)
    } else {
        DispatchQueue.main.async { GlassNavBar.shared.apply(config) }
    }
}

func glassColor(rgba: UInt32) -> UIColor {
    UIColor(
        red: CGFloat((rgba >> 24) & 0xFF) / 255.0,
        green: CGFloat((rgba >> 16) & 0xFF) / 255.0,
        blue: CGFloat((rgba >> 8) & 0xFF) / 255.0,
        alpha: CGFloat(rgba & 0xFF) / 255.0
    )
}

let tabDefinitions: [(title: String, symbol: String, selectedSymbol: String)] = [
    ("Home", "house", "house.fill"),
    ("Timetable", "calendar", "calendar"),
    ("Modules", "checklist", "checklist"),
    ("Library", "books.vertical", "books.vertical.fill"),
    ("More", "ellipsis", "ellipsis"),
]

final class GlassNavBar: NSObject, UITabBarDelegate, UIGestureRecognizerDelegate {
    static let shared = GlassNavBar()

    struct Config: Equatable {
        var visible: Bool
        var selected: Int
        var unread: Int
        var accent: UIColor
        var dark: Bool
        /// Screen y of the top edge of a sheet lying over the bottom of the screen. The bar is
        /// cut off below it, so the sheet covers it as it rises and uncovers it as it falls.
        var clipY: CGFloat = 100_000
        /// Where the iPad sidebar goes, instead of the bottom bar.
        var rail: CGRect?
    }

    private var rail: GlassRail?
    /// How much of the left edge the iPad sidebar takes; 0 with the bottom bar.
    private(set) var leftInset: CGFloat = 0

    private var bar: UITabBar?
    private var dragHaptics: DragHaptics?
    private var items: [UITabBarItem] = []
    private var applied: Config?
    /// The tab Rust last asked to show as selected (-1 for none).
    private var wantedSelection = -1

    func apply(_ config: Config) {
        guard config.visible, let host = LiquidGlass.hostView() else {
            // Hidden, or a full-screen sheet (sign-in, scanner) covers the app.
            fadeOut()
            fadeRail()
            applied = nil
            return
        }
        if let frame = config.rail {
            applyRail(config, frame: frame, in: host)
            return
        }
        if leftInset > 0 {
            // Turned back upright: the bar again.
            leftInset = 0
            rail?.removeFromSuperview()
            applied = nil
        }
        let view = bar ?? makeBar()
        if cover.superview !== host || view.superview !== cover {
            install(view, in: host)
            applied = nil
        } else if host.subviews.last !== cover {
            // Keep the bar above every other native control.
            host.bringSubviewToFront(cover)
        }
        fadeIn(view)
        // A sheet lies over the bar: it is cut off at the sheet's top edge.
        applyCover(config.clipY, to: view, host: host)
        // The native Settings screens sit just under the bar and scroll clear of it.
        let barTop = view.convert(view.bounds, to: host).minY
        NativeSettings.shared.keepBelow(cover, in: host, barTop: barTop)
        NativeLibrary.shared.keepBelow(cover, in: host, barTop: barTop)
        // The cover moves every frame of a sheet; it must not re-run the work below.
        var stable = config
        stable.clipY = 0
        if applied == stable {
            return
        }
        applied = stable
        view.overrideUserInterfaceStyle = config.dark ? .dark : .light
        view.tintColor = config.accent
        if let more = items.last {
            let badge: String? = config.unread > 0 ? (config.unread > 9 ? "9+" : String(config.unread)) : nil
            if more.badgeValue != badge {
                more.badgeValue = badge
            }
        }
        wantedSelection = config.selected
        showWantedSelection(on: view)
    }

    private func applyRail(_ config: Config, frame: CGRect, in host: UIView) {
        bar?.isHidden = true
        fadingOut = false
        tucked = false
        let view = rail ?? GlassRail(frame: frame)
        rail = view
        if cover.superview !== host {
            host.addSubview(cover)
        } else if host.subviews.last !== cover {
            host.bringSubviewToFront(cover)
        }
        cover.layer.removeAllAnimations()
        cover.isHidden = false
        cover.alpha = 1
        cover.frame = host.bounds
        if view.superview !== cover {
            cover.addSubview(view)
            view.alpha = 0
        }
        if view.frame != frame {
            view.frame = frame
        }
        leftInset = frame.maxX + 8
        // A sheet rising over the sidebar's lower edge covers it: it steps aside.
        let covered = config.clipY < frame.maxY
        view.isUserInteractionEnabled = !covered
        let alpha: CGFloat = covered ? 0 : 1
        if view.isHidden || view.alpha != alpha {
            view.isHidden = false
            UIView.animate(withDuration: 0.2, delay: 0, options: [.beginFromCurrentState, .allowUserInteraction]) {
                view.alpha = alpha
            }
        }
        // The native pages keep clear of the left edge, not of a bar along the bottom.
        let floor = host.bounds.height - host.safeAreaInsets.bottom
        NativeSettings.shared.keepBelow(cover, in: host, barTop: floor)
        NativeLibrary.shared.keepBelow(cover, in: host, barTop: floor)
        var stable = config
        stable.clipY = 0
        if applied == stable {
            return
        }
        applied = stable
        view.update(selected: config.selected, unread: config.unread, accent: config.accent, dark: config.dark)
    }

    private func fadeRail() {
        guard let view = rail, view.superview != nil, !view.isHidden, view.alpha > 0 else { return }
        view.isUserInteractionEnabled = false
        UIView.animate(withDuration: 0.18, delay: 0, options: [.curveEaseIn]) {
            view.alpha = 0
        }
    }

    /// Where the bar's top edge is in `host`, or nil while it is not showing.
    func barTop(in host: UIView) -> CGFloat? {
        guard let bar, bar.superview != nil, !bar.isHidden else { return nil }
        let frame = bar.convert(bar.bounds, to: host)
        return frame.height > 0 ? frame.minY : nil
    }

    /// The bar lives inside this plain view, which cuts it off at the top edge of a sheet lying
    /// over it. A rectangular clip is done by the compositor for free, unlike a layer mask,
    /// which would make the glass bar render offscreen on every frame a sheet is up.
    private let cover = CoverView()
    /// A sheet is over the bar: the bar has been eased away.
    private var tucked = false

    private func applyCover(_ clipY: CGFloat, to view: UITabBar, host: UIView) {
        let barFrame = view.convert(view.bounds, to: host)
        guard barFrame.height > 0 else { return }
        let visible = clipY - barFrame.minY
        // The bar does not track the sheet's edge as it comes down (that follows the sheet a
        // frame late and looks choppy): it eases away when the sheet reaches it, and eases back
        // in once the sheet has cleared it, with UIKit animating both.
        let overlapped = visible < barFrame.height
        if overlapped != tucked {
            tucked = overlapped
            if overlapped {
                UIView.animate(
                    withDuration: 0.14, delay: 0,
                    options: [.curveEaseIn, .beginFromCurrentState, .allowUserInteraction]
                ) { self.cover.alpha = 0 }
            } else {
                cover.isHidden = false
                UIView.animate(
                    withDuration: 0.3, delay: 0.03,
                    options: [.curveEaseOut, .beginFromCurrentState, .allowUserInteraction]
                ) { self.cover.alpha = 1 }
            }
        }
        // Fully covered: nothing of the bar is drawn at all.
        let covered = visible <= 0.5
        if cover.isHidden != covered {
            cover.isHidden = covered
        }
        if covered {
            return
        }
        let top = max(barFrame.minY - 300, 0)
        let height = visible >= barFrame.height
            ? host.bounds.height - top + 200
            : max(clipY - top, 0)
        let frame = CGRect(x: 0, y: top, width: host.bounds.width, height: height)
        if cover.frame != frame {
            cover.frame = frame
        }
        let interactive = visible >= barFrame.height
        if view.isUserInteractionEnabled != interactive {
            view.isUserInteractionEnabled = interactive
        }
    }

    /// The bar eases away (a sheet or dialog opening) instead of vanishing in one frame.
    private var fadingOut = false

    private func fadeOut() {
        guard let view = bar, !view.isHidden, !fadingOut else { return }
        fadingOut = true
        UIView.animate(
            withDuration: 0.18, delay: 0, options: [.curveEaseIn, .allowUserInteraction],
            animations: { view.alpha = 0 },
            completion: { [weak self] _ in
                guard let self, self.fadingOut else { return }
                self.fadingOut = false
                view.isHidden = true
            }
        )
    }

    private func fadeIn(_ view: UITabBar) {
        if fadingOut {
            fadingOut = false
            view.layer.removeAllAnimations()
        }
        if view.isHidden {
            view.alpha = 0
            view.isHidden = false
        }
        if view.alpha < 1 {
            UIView.animate(withDuration: 0.22, delay: 0, options: [.curveEaseOut, .allowUserInteraction]) {
                view.alpha = 1
            }
        }
    }

    private func makeBar() -> UITabBar {
        let view = UITabBar()
        view.translatesAutoresizingMaskIntoConstraints = false
        var created: [UITabBarItem] = []
        for (index, tab) in tabDefinitions.enumerated() {
            // Modules carries a small QR mark: press and hold it to scan.
            let marked = index == GlassNavBar.modulesIndex
            let item = UITabBarItem(
                title: tab.title,
                image: marked ? scanMarkedIcon(tab.symbol) : UIImage(systemName: tab.symbol),
                selectedImage: marked ? scanMarkedIcon(tab.selectedSymbol) : UIImage(systemName: tab.selectedSymbol)
            )
            item.tag = index
            created.append(item)
        }
        items = created
        view.items = created
        view.delegate = self
        dragHaptics = DragHaptics(on: view) { [weak self] in self?.items.count ?? 0 }
        // Press and hold Modules: the QR scanner opens (a hidden shortcut, so the bar stays clean).
        let hold = UILongPressGestureRecognizer(target: self, action: #selector(modulesHeld(_:)))
        hold.minimumPressDuration = 0.4
        hold.allowableMovement = 12
        hold.cancelsTouchesInView = false
        hold.delaysTouchesBegan = false
        hold.delaysTouchesEnded = false
        hold.delegate = self
        view.addGestureRecognizer(hold)
        bar = view
        return view
    }

    private func install(_ view: UITabBar, in host: UIView) {
        view.removeFromSuperview()
        view.isHidden = false
        cover.removeFromSuperview()
        cover.clipsToBounds = true
        cover.isHidden = false
        cover.frame = host.bounds
        host.addSubview(cover)
        cover.addSubview(view)
        NSLayoutConstraint.activate([
            view.leadingAnchor.constraint(equalTo: host.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: host.trailingAnchor),
            view.bottomAnchor.constraint(equalTo: host.bottomAnchor),
        ])
    }

    private func showWantedSelection(on view: UITabBar) {
        let target: UITabBarItem? =
            (wantedSelection >= 0 && wantedSelection < items.count) ? items[wantedSelection] : nil
        if view.selectedItem !== target {
            view.selectedItem = target
        }
    }

    // MARK: Press and hold on Modules

    /// The Modules slot, counted the same way the drag ticks count the slots.
    private static let modulesIndex = 2
    /// A hold on Modules is in progress or has only just ended: the release that follows it must
    /// not also select the tab.
    private var holdActive = false
    private var holdEndedAt: CFTimeInterval = 0

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool {
        true
    }

    @objc private func modulesHeld(_ press: UILongPressGestureRecognizer) {
        switch press.state {
        case .began:
            guard let view = bar, view.bounds.width > 1, !items.isEmpty else { return }
            let x = press.location(in: view).x
            let slot = min(max(Int(x / view.bounds.width * CGFloat(items.count)), 0), items.count - 1)
            guard slot == GlassNavBar.modulesIndex else { return }
            holdActive = true
            // Two crisp clicks close together, like a physical button going down and coming up,
            // at the moment the hold is recognised (not when the finger finally lifts).
            Haptics.pressPair()
            // The same request a widget's Scan button makes: the app opens the scanner as soon
            // as it is signed in.
            npgo_ios_on_open_url("com.apprewrite.npgo://scan")
        case .ended, .cancelled, .failed:
            if holdActive {
                holdActive = false
                holdEndedAt = CACurrentMediaTime()
            }
        default:
            break
        }
    }

    // MARK: UITabBarDelegate

    func tabBar(_ tabBar: UITabBar, didSelect item: UITabBarItem) {
        let index = item.tag
        guard index >= 0, index < items.count else { return }
        // Letting go after a hold on Modules opened the scanner; it is not a tap on the tab, and
        // the bar goes back to showing the page that is really open.
        if holdActive || CACurrentMediaTime() - holdEndedAt < 0.4 {
            showWantedSelection(on: tabBar)
            return
        }
        // One tick for every tab: a tap ticks here, a slide already ticked on each tab it crossed.
        if dragHaptics?.justTicked(index) != true {
            Haptics.selection()
        }
        npgo_ios_on_nav_tap(Int32(index))
    }
}

/// Holds the tab bar. Touches that miss the bar fall through to the app underneath.
private final class CoverView: UIView {
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let hit = super.hitTest(point, with: event)
        return hit === self ? nil : hit
    }
}

/// A tab icon with a small QR-viewfinder mark at its top right corner, cut out of the icon so the
/// two stay apart. Drawn as a template image, so the bar tints it like every other icon.
func scanMarkedIcon(_ symbol: String) -> UIImage? {
    let size = CGSize(width: 32, height: 27)
    let base = UIImage(systemName: symbol)?.withTintColor(.black, renderingMode: .alwaysOriginal)
    let mark = UIImage(
        systemName: "qrcode.viewfinder",
        withConfiguration: UIImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
    )?.withTintColor(.black, renderingMode: .alwaysOriginal)
    guard let base, let mark else { return UIImage(systemName: symbol) }
    let image = UIGraphicsImageRenderer(size: size).image { renderer in
        let context = renderer.cgContext
        base.draw(in: CGRect(x: 0, y: 3, width: 24, height: 24))
        // Clear a rounded patch behind the mark, then draw it.
        let patch = CGRect(x: 17.5, y: -0.5, width: 15, height: 15)
        context.saveGState()
        context.setBlendMode(.clear)
        UIBezierPath(roundedRect: patch, cornerRadius: 5).fill()
        context.restoreGState()
        let markSize = CGSize(width: 12, height: 12)
        mark.draw(in: CGRect(
            x: patch.midX - markSize.width / 2,
            y: patch.midY - markSize.height / 2,
            width: markSize.width,
            height: markSize.height
        ))
    }
    return image.withRenderingMode(.alwaysTemplate)
}
