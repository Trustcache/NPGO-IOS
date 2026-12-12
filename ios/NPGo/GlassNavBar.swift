import UIKit

// MARK: - Native Liquid Glass bottom bar
//
// The app UI is drawn by egui into a Metal surface. The bottom tab bar is drawn natively
// instead: a floating capsule of Liquid Glass (`UIGlassEffect`, iOS 26+) hosted above the
// egui view, so the real glass sees and refracts the content scrolling underneath it.
// Press and hold pops a glass lens out of the bar that can be dragged between tabs (see
// `GlassTrackView`). Older iOS versions get a system blur capsule.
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
            // Keep the bar above every other native glass control.
            host.bringSubviewToFront(view)
        }
        view.isHidden = false
        if applied == config {
            return
        }
        applied = config
        // While the lens is being dragged the bar must not be moved or restyled under the
        // finger; the next config after the drag ends brings it up to date.
        if view.isDragging {
            applied = nil
            return
        }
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
        view.onSelect = { index in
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

private final class GlassNavBarView: GlassTrackView {
    override init() {
        super.init()
        actionOnlyItems = [scanTabIndex]
        setItems(
            glassTabs.map {
                GlassTabItem(title: $0.title, symbol: $0.symbol, selectedSymbol: $0.selectedSymbol)
            }
        )
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(selected: Int, unread: Int, accent: UIColor, dark: Bool) {
        style(accent: accent, dark: dark)
        (items.last as? GlassTabItem)?.setBadge(unread)
        applySelection(selected)
    }
}

// MARK: - Tab item

private final class GlassTabItem: GlassTrackItem {
    private let iconView = UIImageView()
    private let titleLabel = UILabel()
    private let badgeLabel = UILabel()
    private let symbol: String
    private let selectedSymbol: String
    private var badge = 0
    private var lastSelected = false
    private var lastAccent = UIColor.systemBlue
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

    func setBadge(_ count: Int) {
        badge = count
        apply(selected: lastSelected, accent: lastAccent)
    }

    override func apply(selected: Bool, accent: UIColor) {
        lastSelected = selected
        lastAccent = accent
        // Selected tabs take the app's accent; the rest use the system label colour so they
        // read like native tab bar items on glass.
        let color = selected ? accent : UIColor.label.withAlphaComponent(0.78)
        iconView.image = UIImage(
            systemName: selected ? selectedSymbol : symbol,
            withConfiguration: GlassTabItem.symbolConfig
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
                self.alpha = self.isHighlighted ? 0.6 : 1.0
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
