import UIKit

// MARK: - iPad sidebar
//
// An iPad held sideways has plenty of width and not much height, so the tabs stand in a glass
// column at the left edge instead of the bar along the bottom. Rust says where it goes (the
// rect it passes is taller than it is wide), and everything else works as on the bar: the same
// tabs, the same badge, and press and hold on Modules to scan.

final class GlassRail: UIView {
    static let width: CGFloat = 84

    private let background = UIVisualEffectView()
    private var buttons: [UIButton] = []
    private let badge = UILabel()
    private var selected = -1
    private var accent = UIColor.systemBlue
    private var shownDark: Bool?
    private var heldAt: CFTimeInterval = 0

    /// The Modules slot.
    private static let modulesIndex = 2

    override init(frame: CGRect) {
        super.init(frame: frame)
        background.effect = LiquidGlass.makeEffect() ?? UIBlurEffect(style: .systemMaterial)
        background.layer.cornerRadius = 30
        background.layer.cornerCurve = .continuous
        background.clipsToBounds = true
        addSubview(background)
        for (index, tab) in tabDefinitions.enumerated() {
            let button = UIButton(type: .system)
            button.tag = index
            button.accessibilityLabel = tab.title
            button.addTarget(self, action: #selector(tapped(_:)), for: .touchUpInside)
            if index == GlassRail.modulesIndex {
                let hold = UILongPressGestureRecognizer(target: self, action: #selector(held(_:)))
                hold.minimumPressDuration = 0.4
                button.addGestureRecognizer(hold)
            }
            background.contentView.addSubview(button)
            buttons.append(button)
        }
        badge.font = .systemFont(ofSize: 11, weight: .bold)
        badge.textColor = .white
        badge.backgroundColor = .systemRed
        badge.textAlignment = .center
        badge.layer.cornerRadius = 9
        badge.clipsToBounds = true
        badge.isHidden = true
        background.contentView.addSubview(badge)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func update(selected: Int, unread: Int, accent: UIColor, dark: Bool) {
        let restyle = selected != self.selected || accent != self.accent || shownDark != dark
        self.selected = selected
        self.accent = accent
        shownDark = dark
        overrideUserInterfaceStyle = dark ? .dark : .light
        if restyle {
            for button in buttons {
                style(button, on: button.tag == selected)
            }
        }
        badge.isHidden = unread <= 0
        badge.text = unread > 9 ? "9+" : String(unread)
        setNeedsLayout()
    }

    private func style(_ button: UIButton, on: Bool) {
        let tab = tabDefinitions[button.tag]
        let name = on ? tab.selectedSymbol : tab.symbol
        var config = UIButton.Configuration.plain()
        config.image = button.tag == GlassRail.modulesIndex
            ? scanMarkedIcon(name)
            : UIImage(systemName: name, withConfiguration: UIImage.SymbolConfiguration(pointSize: 20, weight: .medium))
        config.title = tab.title
        config.imagePlacement = .top
        config.imagePadding = 4
        config.contentInsets = .zero
        config.titleLineBreakMode = .byClipping
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var outgoing = incoming
            outgoing.font = UIFont.systemFont(ofSize: 11, weight: .semibold)
            return outgoing
        }
        config.baseForegroundColor = on ? accent : .label
        config.background.backgroundColor = on ? UIColor.label.withAlphaComponent(0.10) : .clear
        config.background.cornerRadius = 22
        button.configuration = config
        button.accessibilityTraits = on ? [.button, .selected] : .button
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        background.frame = bounds
        guard !buttons.isEmpty else { return }
        let inset: CGFloat = 6
        let slot = (bounds.height - inset * 2) / CGFloat(buttons.count)
        for (index, button) in buttons.enumerated() {
            button.frame = CGRect(
                x: inset,
                y: inset + CGFloat(index) * slot + 1,
                width: bounds.width - inset * 2,
                height: slot - 2
            )
        }
        // The unread count belongs to the last tab, More.
        if let more = buttons.last {
            let width = max(badge.intrinsicContentSize.width + 10, 18)
            badge.frame = CGRect(x: more.frame.midX + 6, y: more.frame.minY + 6, width: width, height: 18)
            background.contentView.bringSubviewToFront(badge)
        }
    }

    @objc private func tapped(_ button: UIButton) {
        // Letting go after a hold on Modules opened the scanner; it is not a tap on the tab.
        if button.tag == GlassRail.modulesIndex, CACurrentMediaTime() - heldAt < 0.4 {
            return
        }
        Haptics.selection()
        npgo_ios_on_nav_tap(Int32(button.tag))
    }

    @objc private func held(_ press: UILongPressGestureRecognizer) {
        switch press.state {
        case .began:
            heldAt = CACurrentMediaTime()
            Haptics.pressPair()
            npgo_ios_on_open_url("com.apprewrite.npgo://scan")
        case .ended, .cancelled, .failed:
            heldAt = CACurrentMediaTime()
        default:
            break
        }
    }
}
