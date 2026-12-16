import UIKit

// MARK: - Native glass header buttons
//
// The circular header buttons (back, refresh, menu, notifications) are real Liquid Glass
// circles floated over the egui view, positioned by Rust every frame so they follow the
// page as it scrolls. Taps go back to Rust through `npgo_ios_on_glass_tap`.

@_cdecl("npgo_ios_set_glass_buttons")
public func npgo_ios_set_glass_buttons(
    _ buttons: UnsafePointer<NpgoGlassButton>?,
    _ count: Int32,
    _ dark: Bool
) {
    // Copy everything out now: the buffer is only valid during this call.
    var specs: [GlassButtonLayer.Spec] = []
    if let buttons, count > 0 {
        for index in 0..<Int(count) {
            let raw = buttons[index]
            guard let symbol = raw.symbol else { continue }
            specs.append(
                GlassButtonLayer.Spec(
                    id: raw.id,
                    frame: CGRect(
                        x: CGFloat(raw.x),
                        y: CGFloat(raw.y),
                        width: CGFloat(raw.width),
                        height: CGFloat(raw.height)
                    ),
                    symbol: String(cString: symbol),
                    badge: Int(raw.badge),
                    alpha: CGFloat(abs(raw.alpha)),
                    behind: raw.alpha < 0
                )
            )
        }
    }
    if Thread.isMainThread {
        GlassButtonLayer.shared.apply(specs, dark: dark)
    } else {
        DispatchQueue.main.async { GlassButtonLayer.shared.apply(specs, dark: dark) }
    }
}

final class GlassButtonLayer {
    static let shared = GlassButtonLayer()

    struct Spec: Equatable {
        let id: UInt32
        let frame: CGRect
        let symbol: String
        let badge: Int
        let alpha: CGFloat
        /// Under a sheet: kept in place but cannot be touched.
        let behind: Bool
    }

    private var views: [UInt32: any GlassHeaderButton] = [:]
    private var lastSpecs: [Spec] = []
    private var lastDark: Bool?
    private weak var lastHost: UIView?

    func apply(_ specs: [Spec], dark: Bool) {
        guard !specs.isEmpty, let host = LiquidGlass.hostView() else {
            // Nothing to show, or a full-screen sheet covers the app.
            for view in views.values {
                view.alpha = 0
            }
            lastSpecs = []
            lastHost = nil
            return
        }
        // egui reports the same buttons every frame; only real changes touch the views.
        if specs == lastSpecs, dark == lastDark, host === lastHost {
            return
        }
        lastSpecs = specs
        lastDark = dark
        lastHost = host
        let wanted = Set(specs.map { $0.id })
        let stale = views.keys.filter { !wanted.contains($0) }
        // Views of other pages stay around hidden, so coming back to a tab reuses them instead of
        // building (expensive) glass views again. Only a long tail is pruned.
        for id in stale {
            views[id]?.alpha = 0
        }
        if views.count > 48 {
            for id in stale {
                views[id]?.removeFromSuperview()
                views[id] = nil
            }
        }
        for spec in specs {
            let view: any GlassHeaderButton
            if let existing = views[spec.id] {
                view = existing
            } else {
                view = makeHeaderButton(id: spec.id)
                view.onTap = { id in
                    Haptics.light()
                    npgo_ios_on_glass_tap(id)
                }
                views[spec.id] = view
            }
            if view.superview !== host {
                host.addSubview(view)
            }
            // Only what changed is written: a page scrolling under a finger reports new
            // positions every frame, and untouched properties cost UIKit layout passes.
            if view.alpha != spec.alpha {
                view.alpha = spec.alpha
            }
            if view.isUserInteractionEnabled == spec.behind {
                view.isUserInteractionEnabled = !spec.behind
            }
            // bounds + center (not frame) so a press-scale transform never skews placement.
            if view.bounds.size != spec.frame.size {
                view.bounds = CGRect(origin: .zero, size: spec.frame.size)
            }
            let center = CGPoint(x: spec.frame.midX, y: spec.frame.midY)
            if view.center != center {
                view.center = center
            }
            view.update(symbol: spec.symbol, badge: spec.badge, dark: dark)
        }
    }
}

// MARK: - Header button views

/// A circular header button floated over the egui view.
protocol GlassHeaderButton: UIView {
    var onTap: ((UInt32) -> Void)? { get set }
    func update(symbol: String, badge: Int, dark: Bool)
}

/// The scan button on the Home class card is a pill: the system QR symbol with the word "Scan"
/// beside it. Every other header button is a plain circle with a symbol.
private let scanSymbol = "qrcode.viewfinder"
private let scanTitle = "Scan"
private let scanFont = UIFont.systemFont(ofSize: 16, weight: .semibold)

private func glassSymbolConfig(for symbol: String) -> UIImage.SymbolConfiguration {
    UIImage.SymbolConfiguration(pointSize: symbol == scanSymbol ? 20 : 18, weight: .semibold)
}

private func glassButtonLabel(for symbol: String) -> String {
    switch symbol {
    case "chevron.left": return "Back"
    case "arrow.clockwise": return "Refresh"
    case "bell": return "Notifications"
    case "xmark": return "Close"
    case "qrcode.viewfinder": return "Scan attendance QR code"
    default: return "More"
    }
}

/// The system glass button on iOS 26 (Apple handles the press, hold and release animation
/// completely), or the hand-made blur circle on older iOS.
private func makeHeaderButton(id: UInt32) -> any GlassHeaderButton {
    #if compiler(>=6.2)
    if #available(iOS 26.0, *) {
        return SystemGlassCircleButton(id: id)
    }
    #endif
    return LegacyGlassCircleButton(id: id)
}

#if compiler(>=6.2)
@available(iOS 26.0, *)
private final class SystemGlassCircleButton: UIView, GlassHeaderButton {
    let id: UInt32
    var onTap: ((UInt32) -> Void)?

    private let button = UIButton(type: .system)
    private let badgeLabel = UILabel()
    private var symbol = ""
    private var shownBadge = -1

    init(id: UInt32) {
        self.id = id
        super.init(frame: .zero)
        backgroundColor = .clear

        var configuration = UIButton.Configuration.glass()
        configuration.cornerStyle = .capsule
        configuration.contentInsets = .zero
        configuration.baseForegroundColor = .label
        button.configuration = configuration
        button.addAction(
            UIAction { [weak self] _ in
                guard let self else { return }
                self.onTap?(self.id)
            },
            for: .touchUpInside
        )
        addSubview(button)

        badgeLabel.font = UIFont.systemFont(ofSize: 9.5, weight: .bold)
        badgeLabel.textColor = .white
        badgeLabel.backgroundColor = .systemRed
        badgeLabel.textAlignment = .center
        badgeLabel.layer.masksToBounds = true
        badgeLabel.isHidden = true
        badgeLabel.isUserInteractionEnabled = false
        addSubview(badgeLabel)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func update(symbol: String, badge: Int, dark: Bool) {
        let style: UIUserInterfaceStyle = dark ? .dark : .light
        if overrideUserInterfaceStyle != style {
            overrideUserInterfaceStyle = style
        }
        if symbol != self.symbol {
            self.symbol = symbol
            var configuration = button.configuration ?? UIButton.Configuration.glass()
            configuration.image = UIImage(
                systemName: symbol,
                withConfiguration: glassSymbolConfig(for: symbol)
            )
            if symbol == scanSymbol {
                // The symbol with the word beside it, centred in the pill.
                configuration.imagePlacement = .leading
                configuration.imagePadding = 6
                configuration.title = scanTitle
                configuration.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
                    var outgoing = incoming
                    outgoing.font = scanFont
                    return outgoing
                }
            } else {
                configuration.title = nil
            }
            button.configuration = configuration
            button.accessibilityLabel = glassButtonLabel(for: symbol)
        }
        if badge != shownBadge {
            shownBadge = badge
            badgeLabel.isHidden = badge <= 0
            badgeLabel.text = badge > 9 ? "9+" : "\(badge)"
            accessibilityValue = badge > 0 ? "\(badge) unread" : nil
            setNeedsLayout()
        }
    }

    // A little more reach than the circle itself, matching the 48pt touch square.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        bounds.insetBy(dx: -4, dy: -4).contains(point)
    }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        guard !isHidden, isUserInteractionEnabled, alpha > 0.01, self.point(inside: point, with: event) else { return nil }
        return button
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        button.frame = bounds
        if !badgeLabel.isHidden {
            let text = badgeLabel.text ?? ""
            let width = max(15, CGFloat(text.count) * 6.5 + 8)
            badgeLabel.frame = CGRect(x: bounds.maxX - width + 3, y: -3, width: width, height: 15)
            badgeLabel.layer.cornerRadius = 7.5
        }
    }
}
#endif

// MARK: - Fallback glass button for iOS before 26

private final class LegacyGlassCircleButton: UIControl, GlassHeaderButton {
    let id: UInt32
    var onTap: ((UInt32) -> Void)?

    private let effectView: UIVisualEffectView
    private let restEffect: UIVisualEffect
    private let pressedEffect: UIVisualEffect
    private let hasGlass: Bool
    private var nativeCorners = false
    private let iconView = UIImageView()
    private let titleLabel = UILabel()
    private let badgeLabel = UILabel()
    private var symbol = ""

    init(id: UInt32) {
        self.id = id
        let glass = LiquidGlass.makeEffect(interactive: true)
        hasGlass = glass != nil
        let rest: UIVisualEffect = glass ?? UIBlurEffect(style: .systemThinMaterial)
        restEffect = rest
        // Pressed: the glass brightens, like the iOS 26 buttons that bloom under a finger.
        pressedEffect = LiquidGlass.makeEffect(
            tint: UIColor.white.withAlphaComponent(0.30),
            interactive: true
        ) ?? UIBlurEffect(style: .systemThickMaterial)
        effectView = UIVisualEffectView(effect: rest)
        super.init(frame: .zero)
        backgroundColor = .clear

        effectView.isUserInteractionEnabled = false
        addSubview(effectView)
        if hasGlass {
            nativeCorners = LiquidGlass.applyNativeCapsule(to: effectView)
        }
        if !nativeCorners {
            effectView.clipsToBounds = true
            effectView.layer.cornerCurve = .continuous
        }
        if !hasGlass {
            effectView.layer.borderWidth = 0.5
            layer.shadowColor = UIColor.black.cgColor
            layer.shadowOpacity = 0.14
            layer.shadowRadius = 8
            layer.shadowOffset = CGSize(width: 0, height: 3)
        }

        iconView.contentMode = .center
        iconView.isUserInteractionEnabled = false
        addSubview(iconView)

        titleLabel.font = scanFont
        titleLabel.textColor = .label
        titleLabel.isHidden = true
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
        accessibilityTraits = .button
        addTarget(self, action: #selector(tapped), for: .touchUpInside)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    @objc private func tapped() {
        onTap?(id)
    }

    func update(symbol: String, badge: Int, dark: Bool) {
        overrideUserInterfaceStyle = dark ? .dark : .light
        if symbol != self.symbol {
            self.symbol = symbol
            iconView.image = UIImage(
                systemName: symbol,
                withConfiguration: glassSymbolConfig(for: symbol)
            )
            accessibilityLabel = glassButtonLabel(for: symbol)
            titleLabel.text = symbol == scanSymbol ? scanTitle : nil
            titleLabel.isHidden = symbol != scanSymbol
            setNeedsLayout()
        }
        iconView.tintColor = .label
        effectView.layer.borderColor = UIColor.separator.cgColor
        badgeLabel.isHidden = badge <= 0
        badgeLabel.text = badge > 9 ? "9+" : "\(badge)"
        accessibilityValue = badge > 0 ? "\(badge) unread" : nil
        setNeedsLayout()
    }

    // A little more reach than the circle itself, matching the 48pt touch square.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        bounds.insetBy(dx: -4, dy: -4).contains(point)
    }

    // Pressing blooms the button: it swells, brightens and settles back with a spring,
    // as the glass buttons do on iOS 26.
    override var isHighlighted: Bool {
        didSet {
            guard isHighlighted != oldValue else { return }
            let pressed = isHighlighted
            UIView.animate(
                withDuration: pressed ? 0.38 : 0.55,
                delay: 0,
                usingSpringWithDamping: pressed ? 0.6 : 0.68,
                initialSpringVelocity: 0.9,
                options: [.allowUserInteraction, .beginFromCurrentState]
            ) {
                let scale: CGFloat = pressed ? 1.18 : 1.0
                self.transform = CGAffineTransform(scaleX: scale, y: scale)
                self.effectView.effect = pressed ? self.pressedEffect : self.restEffect
            }
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        effectView.frame = bounds
        if !nativeCorners {
            effectView.layer.cornerRadius = min(bounds.width, bounds.height) / 2
        }
        if !hasGlass {
            layer.shadowPath = UIBezierPath(ovalIn: bounds).cgPath
        }
        if titleLabel.isHidden {
            iconView.frame = bounds
        } else {
            // Symbol and word side by side, together in the middle of the pill.
            let icon: CGFloat = 22
            let gap: CGFloat = 6
            titleLabel.sizeToFit()
            let total = icon + gap + titleLabel.bounds.width
            let left = (bounds.width - total) / 2
            iconView.frame = CGRect(x: left, y: (bounds.height - icon) / 2, width: icon, height: icon)
            titleLabel.frame = CGRect(
                x: left + icon + gap,
                y: (bounds.height - titleLabel.bounds.height) / 2,
                width: titleLabel.bounds.width,
                height: titleLabel.bounds.height
            )
        }
        if !badgeLabel.isHidden {
            let text = badgeLabel.text ?? ""
            let width = max(15, CGFloat(text.count) * 6.5 + 8)
            badgeLabel.frame = CGRect(x: bounds.maxX - width + 3, y: -3, width: width, height: 15)
            badgeLabel.layer.cornerRadius = 7.5
        }
    }
}
