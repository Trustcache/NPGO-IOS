import UIKit

// MARK: - Native Liquid Glass bottom bar
//
// The app UI is drawn by egui into a Metal surface. The bottom tab bar is drawn natively
// instead: a floating capsule of Liquid Glass (`UIGlassEffect`, iOS 26+) hosted above the
// egui view, so the real glass sees and refracts the content scrolling underneath it.
// Older iOS versions get a system blur capsule.
//
// Rust positions the bar every frame (`npgo_ios_set_native_nav`) and receives taps through
// `npgo_ios_on_nav_tap`.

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
    _ dark: Bool
) {
    let config = GlassNavBar.Config(
        visible: visible,
        frame: CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(width), height: CGFloat(height)),
        selected: Int(selected),
        unread: Int(unread),
        accent: glassColor(rgba: accent),
        dark: dark
    )
    _ = muted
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

final class GlassNavBar {
    static let shared = GlassNavBar()

    struct Config: Equatable {
        var visible: Bool
        var frame: CGRect
        var selected: Int
        var unread: Int
        var accent: UIColor
        var dark: Bool
    }

    private var bar: GlassNavBarView?
    private var applied: Config?

    func apply(_ config: Config) {
        guard config.visible,
              config.frame.width > 1,
              config.frame.height > 1,
              let host = LiquidGlass.hostView()
        else {
            // Hidden, or a full-screen sheet (sign-in, scanner) is covering the app.
            bar?.isHidden = true
            applied = nil
            return
        }
        let view = bar ?? makeBar()
        if view.superview !== host {
            host.addSubview(view)
            applied = nil
        } else if host.subviews.last !== view {
            host.bringSubviewToFront(view)
        }
        view.isHidden = false
        if applied == config {
            return
        }
        applied = config
        UIView.performWithoutAnimation {
            view.frame = config.frame
            view.layoutIfNeeded()
        }
        view.configure(
            selected: config.selected,
            unread: config.unread,
            accent: config.accent,
            dark: config.dark
        )
    }

    private func makeBar() -> GlassNavBarView {
        let view = GlassNavBarView()
        view.onTap = { index in
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            npgo_ios_on_nav_tap(Int32(index))
        }
        bar = view
        return view
    }
}

// MARK: - Bar view

private let glassTabs: [(title: String, symbol: String, selectedSymbol: String)] = [
    ("Home", "house", "house.fill"),
    ("Timetable", "calendar", "calendar"),
    ("Modules", "square.grid.2x2", "square.grid.2x2.fill"),
    ("Scan", "qrcode.viewfinder", "qrcode.viewfinder"),
    ("More", "ellipsis", "ellipsis"),
]

/// Tab that opens the scanner instead of becoming the selected page.
private let scanTabIndex = 3

private final class GlassNavBarView: UIView {
    var onTap: ((Int) -> Void)?

    private let effectView: UIVisualEffectView
    private let hasGlass: Bool
    private var nativeCorners = false
    private let lens = UIView()
    private var buttons: [GlassTabButton] = []
    private var selected = -1
    private var accent = UIColor.systemBlue
    private var dark = true
    private var laidOut = false
    private var lastLayoutSize = CGSize.zero

    private static let inset: CGFloat = 6

    init() {
        let glass = LiquidGlass.makeEffect()
        hasGlass = glass != nil
        effectView = UIVisualEffectView(effect: glass ?? UIBlurEffect(style: .systemThinMaterial))
        super.init(frame: .zero)
        backgroundColor = .clear
        isOpaque = false
        addSubview(effectView)

        if hasGlass {
            nativeCorners = LiquidGlass.applyNativeCapsule(to: effectView)
        }
        if !nativeCorners {
            // No iOS 26 corner configuration: mask the bar to a capsule ourselves.
            effectView.clipsToBounds = true
            effectView.layer.cornerCurve = .continuous
        }
        if !hasGlass {
            // Pre-iOS 26 fallback: a hairline and a soft shadow around the blurred capsule.
            effectView.layer.borderWidth = 0.5
            layer.shadowColor = UIColor.black.cgColor
            layer.shadowOpacity = 0.16
            layer.shadowRadius = 16
            layer.shadowOffset = CGSize(width: 0, height: 6)
        }

        // The "lens": a soft capsule behind the selected tab that slides between tabs.
        lens.isUserInteractionEnabled = false
        lens.layer.cornerCurve = .continuous
        lens.layer.borderWidth = 0.5
        effectView.contentView.addSubview(lens)

        for (index, tab) in glassTabs.enumerated() {
            let button = GlassTabButton(title: tab.title, symbol: tab.symbol, selectedSymbol: tab.selectedSymbol)
            button.tag = index
            button.addTarget(self, action: #selector(tapped(_:)), for: .touchUpInside)
            effectView.contentView.addSubview(button)
            buttons.append(button)
        }
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    @objc private func tapped(_ sender: GlassTabButton) {
        let index = sender.tag
        if index != scanTabIndex && index != selected {
            // Slide the lens right away; Rust confirms the page on the next frame.
            moveSelection(to: index, animated: true)
        }
        onTap?(index)
    }

    func configure(selected: Int, unread: Int, accent: UIColor, dark: Bool) {
        self.accent = accent
        self.dark = dark
        overrideUserInterfaceStyle = dark ? .dark : .light
        effectView.layer.borderColor = UIColor.separator.cgColor
        lens.backgroundColor = UIColor(white: dark ? 1 : 0, alpha: dark ? 0.15 : 0.09)
        lens.layer.borderColor = UIColor(white: dark ? 1 : 0, alpha: dark ? 0.22 : 0.10).cgColor
        let animate = laidOut && self.selected >= 0 && selected >= 0
        moveSelection(to: selected, animated: animate)
        for (index, button) in buttons.enumerated() {
            button.apply(
                selected: index == self.selected,
                badge: index == buttons.count - 1 ? unread : 0,
                accent: accent
            )
        }
    }

    private func moveSelection(to index: Int, animated: Bool) {
        let changed = index != selected
        selected = index
        for (position, button) in buttons.enumerated() {
            button.apply(selected: position == selected, badge: button.badge, accent: accent)
        }
        lens.isHidden = index < 0 || index >= buttons.count
        // Same tab as before: the lens is already there (or mid-slide), leave it alone.
        guard !lens.isHidden, changed else { return }
        let target = buttons[index].frame.insetBy(dx: 3, dy: 1)
        lens.layer.cornerRadius = target.height / 2
        guard animated else {
            lens.layer.removeAllAnimations()
            lens.transform = .identity
            lens.bounds = CGRect(origin: .zero, size: target.size)
            lens.center = CGPoint(x: target.midX, y: target.midY)
            return
        }
        lens.bounds = CGRect(origin: .zero, size: target.size)
        UIView.animate(
            withDuration: 0.5,
            delay: 0,
            usingSpringWithDamping: 0.74,
            initialSpringVelocity: 0.7,
            options: [.allowUserInteraction, .beginFromCurrentState]
        ) {
            self.lens.center = CGPoint(x: target.midX, y: target.midY)
        }
        // A brief stretch while it travels gives the lens its liquid feel.
        UIView.animateKeyframes(
            withDuration: 0.5,
            delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState]
        ) {
            UIView.addKeyframe(withRelativeStartTime: 0, relativeDuration: 0.4) {
                self.lens.transform = CGAffineTransform(scaleX: 1.2, y: 0.94)
            }
            UIView.addKeyframe(withRelativeStartTime: 0.4, relativeDuration: 0.6) {
                self.lens.transform = .identity
            }
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        effectView.frame = bounds
        if !nativeCorners {
            effectView.layer.cornerRadius = bounds.height / 2
        }
        if !hasGlass {
            layer.shadowPath = UIBezierPath(
                roundedRect: bounds,
                cornerRadius: bounds.height / 2
            ).cgPath
        }
        let inset = GlassNavBarView.inset
        let slot = max(1, (bounds.width - inset * 2) / CGFloat(max(1, buttons.count)))
        for (index, button) in buttons.enumerated() {
            button.frame = CGRect(
                x: inset + CGFloat(index) * slot,
                y: inset,
                width: slot,
                height: max(1, bounds.height - inset * 2)
            )
        }
        // Re-seat the lens only when the bar's size changed, so a layout pass never cuts
        // short a slide that is in flight.
        if bounds.size != lastLayoutSize, selected >= 0, selected < buttons.count {
            let target = buttons[selected].frame.insetBy(dx: 3, dy: 1)
            lens.layer.cornerRadius = target.height / 2
            lens.bounds = CGRect(origin: .zero, size: target.size)
            lens.center = CGPoint(x: target.midX, y: target.midY)
        }
        lastLayoutSize = bounds.size
        laidOut = bounds.width > 1
    }
}

// MARK: - Tab button

private final class GlassTabButton: UIControl {
    private let iconView = UIImageView()
    private let titleLabel = UILabel()
    private let badgeLabel = UILabel()
    private let symbol: String
    private let selectedSymbol: String
    private(set) var badge = 0
    private static let symbolConfig = UIImage.SymbolConfiguration(pointSize: 20, weight: .semibold)

    init(title: String, symbol: String, selectedSymbol: String) {
        self.symbol = symbol
        self.selectedSymbol = selectedSymbol
        super.init(frame: .zero)

        iconView.contentMode = .center
        iconView.isUserInteractionEnabled = false
        addSubview(iconView)

        titleLabel.text = title
        titleLabel.font = UIFont.systemFont(ofSize: 10, weight: .semibold)
        titleLabel.textAlignment = .center
        titleLabel.adjustsFontSizeToFitWidth = true
        titleLabel.minimumScaleFactor = 0.8
        titleLabel.isUserInteractionEnabled = false
        addSubview(titleLabel)

        badgeLabel.font = UIFont.systemFont(ofSize: 9.5, weight: .bold)
        badgeLabel.textColor = .white
        badgeLabel.backgroundColor = .systemRed
        badgeLabel.textAlignment = .center
        badgeLabel.layer.masksToBounds = true
        badgeLabel.isHidden = true
        badgeLabel.isUserInteractionEnabled = false
        addSubview(badgeLabel)

        isAccessibilityElement = true
        accessibilityLabel = title
        accessibilityTraits = .button
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func apply(selected: Bool, badge: Int, accent: UIColor) {
        self.badge = badge
        // Selected tabs take the app's accent; the rest use the system label colour so they
        // read like native tab bar items on glass.
        let color = selected ? accent : UIColor.label.withAlphaComponent(0.78)
        iconView.image = UIImage(
            systemName: selected ? selectedSymbol : symbol,
            withConfiguration: GlassTabButton.symbolConfig
        )
        iconView.tintColor = color
        titleLabel.textColor = color
        badgeLabel.isHidden = badge <= 0
        badgeLabel.text = badge > 9 ? "9+" : "\(badge)"
        accessibilityTraits = selected ? [.button, .selected] : .button
        accessibilityValue = badge > 0 ? "\(badge) unread" : nil
        setNeedsLayout()
    }

    override var isHighlighted: Bool {
        didSet {
            UIView.animate(
                withDuration: 0.22,
                delay: 0,
                usingSpringWithDamping: 0.65,
                initialSpringVelocity: 0.5,
                options: [.allowUserInteraction, .beginFromCurrentState]
            ) {
                let scale: CGFloat = self.isHighlighted ? 0.92 : 1.0
                self.transform = CGAffineTransform(scaleX: scale, y: scale)
            }
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let iconFrame = CGRect(x: (bounds.width - 28) / 2, y: 7, width: 28, height: 24)
        iconView.frame = iconFrame
        titleLabel.frame = CGRect(x: 2, y: iconFrame.maxY + 2, width: bounds.width - 4, height: 13)
        if !badgeLabel.isHidden {
            let text = badgeLabel.text ?? ""
            let width = max(15, CGFloat(text.count) * 6.5 + 8)
            badgeLabel.frame = CGRect(x: iconFrame.midX + 4, y: iconFrame.minY - 3, width: width, height: 15)
            badgeLabel.layer.cornerRadius = 7.5
        }
    }
}
