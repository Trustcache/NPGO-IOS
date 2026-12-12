import UIKit

// MARK: - Native Liquid Glass bottom bar
//
// The app UI is drawn by egui into a Metal surface. The bottom tab bar is the one piece
// that is drawn natively instead: a floating capsule of Liquid Glass (`UIGlassEffect`,
// iOS 26+) hosted above the egui view, so the real glass lens sees and refracts the egui
// content that scrolls underneath it. Older iOS versions get a system blur material.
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
        muted: glassColor(rgba: muted),
        dark: dark
    )
    if Thread.isMainThread {
        GlassNavBar.shared.apply(config)
    } else {
        DispatchQueue.main.async { GlassNavBar.shared.apply(config) }
    }
}

private func glassColor(rgba: UInt32) -> UIColor {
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
        var muted: UIColor
        var dark: Bool
    }

    private var bar: GlassNavBarView?
    private var applied: Config?

    func apply(_ config: Config) {
        guard config.visible,
              config.frame.width > 1,
              config.frame.height > 1,
              let root = activeKeyWindow()?.rootViewController,
              root.presentedViewController == nil
        else {
            // Hidden, or a full-screen sheet (sign-in, scanner) is covering the app.
            bar?.isHidden = true
            applied = nil
            return
        }
        let host: UIView = root.view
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
            muted: config.muted,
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

private final class GlassNavBarView: UIView {
    var onTap: ((Int) -> Void)?

    private let effectView: UIVisualEffectView
    private let isGlass: Bool
    private let indicator = UIView()
    private var buttons: [GlassTabButton] = []
    private var selected = -1
    private var laidOut = false

    private static let inset: CGFloat = 6

    init() {
        let glass = GlassNavBarView.makeGlassEffect()
        isGlass = glass != nil
        effectView = UIVisualEffectView(effect: glass ?? UIBlurEffect(style: .systemThinMaterial))
        super.init(frame: .zero)
        isOpaque = false
        backgroundColor = .clear
        addSubview(effectView)

        indicator.isUserInteractionEnabled = false
        effectView.contentView.addSubview(indicator)

        for (index, tab) in glassTabs.enumerated() {
            let button = GlassTabButton(title: tab.title, symbol: tab.symbol, selectedSymbol: tab.selectedSymbol)
            button.tag = index
            button.addTarget(self, action: #selector(tapped(_:)), for: .touchUpInside)
            effectView.contentView.addSubview(button)
            buttons.append(button)
        }

        if !isGlass {
            // Pre-iOS 26 fallback: a blurred capsule with a hairline and a soft shadow.
            effectView.clipsToBounds = true
            effectView.layer.cornerCurve = .continuous
            effectView.layer.borderWidth = 0.5
            effectView.layer.borderColor = UIColor.separator.cgColor
            layer.shadowColor = UIColor.black.cgColor
            layer.shadowOpacity = 0.14
            layer.shadowRadius = 14
            layer.shadowOffset = CGSize(width: 0, height: 5)
        }
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    /// `UIGlassEffect` exists from iOS 26. It is looked up at runtime so the app still
    /// builds with an older Xcode and simply falls back to a blur on older systems.
    private static func makeGlassEffect() -> UIVisualEffect? {
        guard let type = NSClassFromString("UIGlassEffect") as? NSObject.Type else {
            return nil
        }
        return type.init() as? UIVisualEffect
    }

    @objc private func tapped(_ sender: GlassTabButton) {
        onTap?(sender.tag)
    }

    func configure(selected: Int, unread: Int, accent: UIColor, muted: UIColor, dark: Bool) {
        overrideUserInterfaceStyle = dark ? .dark : .light
        let previous = self.selected
        let changed = selected != previous
        self.selected = selected
        for (index, button) in buttons.enumerated() {
            button.apply(
                selected: index == selected,
                badge: index == buttons.count - 1 ? unread : 0,
                accent: accent,
                muted: muted
            )
        }
        indicator.backgroundColor = accent.withAlphaComponent(dark ? 0.24 : 0.15)
        indicator.isHidden = selected < 0 || selected >= buttons.count
        // Slide the selection lens only between two real tabs, never in from nowhere.
        if changed && laidOut && previous >= 0 && selected >= 0 {
            UIView.animate(
                withDuration: 0.42,
                delay: 0,
                usingSpringWithDamping: 0.78,
                initialSpringVelocity: 0.5,
                options: [.allowUserInteraction, .beginFromCurrentState]
            ) {
                self.layoutIndicator()
            }
        } else {
            layoutIndicator()
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        effectView.frame = bounds
        if !isGlass {
            effectView.layer.cornerRadius = bounds.height / 2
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
        layoutIndicator()
        laidOut = bounds.width > 1
    }

    private func layoutIndicator() {
        guard selected >= 0, selected < buttons.count else { return }
        let target = buttons[selected].frame.insetBy(dx: 2, dy: 0)
        indicator.frame = target
        indicator.layer.cornerRadius = target.height / 2
        indicator.layer.cornerCurve = .continuous
    }
}

// MARK: - Tab button

private final class GlassTabButton: UIControl {
    private let iconView = UIImageView()
    private let titleLabel = UILabel()
    private let badgeLabel = UILabel()
    private let symbol: String
    private let selectedSymbol: String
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

    func apply(selected: Bool, badge: Int, accent: UIColor, muted: UIColor) {
        let color = selected ? accent : muted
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
            UIView.animate(withDuration: 0.12) {
                self.alpha = self.isHighlighted ? 0.55 : 1.0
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
