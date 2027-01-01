import UIKit

// MARK: - Haptics
//
// One switch for every tap and tick the app gives (Settings and More both have the toggle).
// The system controls (UISwitch, UIMenu) keep their own built-in feedback.

enum Haptics {
    static var enabled = true
    /// How strong the taps are, 0.1 to 1. Set from Settings; every tap in the app goes through
    /// here, so the slider changes all of them at once.
    static var strength: CGFloat = 0.6
    /// The pause between the two clicks of a hold, in seconds. Set from Settings → Developer Options.
    static var pairGap: Double = 0.055
    /// Rigid impacts: the crisp, tactile tap (the soft and medium styles feel mushy).
    private static let selectionGenerator = UIImpactFeedbackGenerator(style: .rigid)
    private static let lightGenerator = UIImpactFeedbackGenerator(style: .rigid)

    /// What the slider percentage means for the actual tap. The weakest setting is still a tap
    /// you can feel; the strongest is a full rigid impact.
    private static var intensity: CGFloat {
        0.3 + 0.7 * min(max(strength, 0.1), 1)
    }

    /// The tick of a selection changing: tabs, segments, slider steps.
    static func selection() {
        guard enabled else { return }
        selectionGenerator.impactOccurred(intensity: intensity * 0.85)
        selectionGenerator.prepare()
    }

    /// The "down" of a button that is held: a full click as the finger goes in.
    static func pressDown() {
        guard enabled else { return }
        lightGenerator.impactOccurred(intensity: min(intensity * 1.15, 1))
        lightGenerator.prepare()
    }

    /// The "up" of a held button: a second crisp click right after the first, so a hold feels
    /// like pressing a physical button, with its two clicks.
    static func pressUp() {
        guard enabled else { return }
        selectionGenerator.impactOccurred(intensity: min(intensity * 1.05, 1))
        selectionGenerator.prepare()
    }

    /// The two clicks of a held button, one right after the other: the pause between them is
    /// `pairGap` (what the Developer Options slider sets).
    static func pressPair() {
        pressDown()
        DispatchQueue.main.asyncAfter(deadline: .now() + pairGap) { pressUp() }
    }

    /// A tap: buttons and the end of a swipe.
    static func light() {
        guard enabled else { return }
        lightGenerator.impactOccurred(intensity: intensity)
        lightGenerator.prepare()
    }
}

/// A tick every time a finger dragging across a control passes onto another slot, so sliding the
/// glass lens over the tabs (or a segmented control) feels like a row of detents instead of one
/// click on release. It only watches: the control keeps handling the touch itself.
final class DragHaptics: NSObject, UIGestureRecognizerDelegate {
    private weak var view: UIView?
    private let slots: () -> Int
    private var lastSlot: Int?
    /// The slot that last ticked, and when, so the release (which selects it) does not tick again.
    private(set) var lastTick: (slot: Int, time: CFTimeInterval)?

    init(on view: UIView, slots: @escaping () -> Int) {
        self.view = view
        self.slots = slots
        super.init()
        let pan = UIPanGestureRecognizer(target: self, action: #selector(panned(_:)))
        pan.cancelsTouchesInView = false
        pan.delaysTouchesBegan = false
        pan.delaysTouchesEnded = false
        pan.delegate = self
        view.addGestureRecognizer(pan)
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool {
        true
    }

    /// True when the slot was already announced by a drag tick a moment ago.
    func justTicked(_ slot: Int) -> Bool {
        guard let last = lastTick else { return false }
        return last.slot == slot && CACurrentMediaTime() - last.time < 1.0
    }

    @objc private func panned(_ pan: UIPanGestureRecognizer) {
        guard let view else { return }
        let count = slots()
        guard count > 1, view.bounds.width > 1 else { return }
        let x = pan.location(in: view).x
        let slot = min(max(Int(x / view.bounds.width * CGFloat(count)), 0), count - 1)
        switch pan.state {
        case .began:
            lastSlot = slot
        case .changed:
            if let previous = lastSlot, previous != slot {
                Haptics.selection()
                lastTick = (slot, CACurrentMediaTime())
            }
            lastSlot = slot
        default:
            lastSlot = nil
        }
    }
}

@_cdecl("npgo_ios_set_haptics_enabled")
public func npgo_ios_set_haptics_enabled(_ enabled: Bool) {
    Haptics.enabled = enabled
}

@_cdecl("npgo_ios_set_haptics_strength")
public func npgo_ios_set_haptics_strength(_ percent: Int32) {
    Haptics.strength = CGFloat(min(max(percent, 10), 100)) / 100
}

/// The two preferences native code reads without the Settings screens being open: the pause between
/// the two clicks of the QR hold, and what the campus map plans by away from the campus.
@_cdecl("npgo_ios_set_ui_prefs")
public func npgo_ios_set_ui_prefs(_ pairGapMillis: Int32, _ mapDefaultMode: Int32, _ mapApp: Int32) {
    Haptics.pairGap = Double(min(max(pairGapMillis, 10), 300)) / 1000
    CampusPrefs.defaultMode = mapDefaultMode == 1 ? .transit : .car
    CampusPrefs.mapApp = MapApp(rawValue: Int(mapApp)) ?? .apple
}

@_cdecl("npgo_ios_haptic")
public func npgo_ios_haptic(_ kind: Int32) {
    let fire = {
        if kind == 0 {
            Haptics.selection()
        } else {
            Haptics.light()
        }
    }
    if Thread.isMainThread {
        fire()
    } else {
        DispatchQueue.main.async(execute: fire)
    }
}

// MARK: - Native glass buttons and menus ("pills")
//
// Text buttons (Replace, Use default, the - and + steppers) and menu buttons (the timetable's
// three dots) are Apple's own `UIButton` with the iOS 26 glass configuration, so pressing,
// holding and releasing animate exactly like the system's, and a button that owns a `UIMenu`
// opens the real morphing glass menu. Rust places each one every frame; taps arrive through
// `npgo_ios_on_glass_tap` and menu picks through `npgo_ios_on_glass_menu`.

@_cdecl("npgo_ios_set_glass_pills")
public func npgo_ios_set_glass_pills(
    _ pills: UnsafePointer<NpgoGlassPill>?,
    _ count: Int32,
    _ accent: UInt32,
    _ dark: Bool
) {
    // Copy everything out now: the buffer is only valid during this call.
    var specs: [GlassPillLayer.Spec] = []
    if let pills, count > 0 {
        for index in 0..<Int(count) {
            let raw = pills[index]
            specs.append(
                GlassPillLayer.Spec(
                    id: raw.id,
                    frame: CGRect(
                        x: CGFloat(raw.x),
                        y: CGFloat(raw.y),
                        width: CGFloat(raw.width),
                        height: CGFloat(raw.height)
                    ),
                    alpha: CGFloat(abs(raw.alpha)),
                    behind: raw.alpha < 0,
                    label: raw.label.map { String(cString: $0) } ?? "",
                    symbol: raw.symbol.map { String(cString: $0) } ?? "",
                    menu: raw.menu.map { String(cString: $0) } ?? "",
                    prominent: raw.prominent != 0
                )
            )
        }
    }
    let tint = glassColor(rgba: accent)
    if Thread.isMainThread {
        GlassPillLayer.shared.apply(specs, accent: tint, dark: dark)
    } else {
        DispatchQueue.main.async { GlassPillLayer.shared.apply(specs, accent: tint, dark: dark) }
    }
}

final class GlassPillLayer {
    static let shared = GlassPillLayer()

    struct Spec: Equatable {
        let id: UInt32
        let frame: CGRect
        let alpha: CGFloat
        let behind: Bool
        let label: String
        let symbol: String
        let menu: String
        let prominent: Bool
    }

    private var views: [UInt32: GlassPillView] = [:]
    private var lastSpecs: [Spec] = []
    private var lastDark: Bool?
    private var lastAccent: UIColor?
    private var lastClip: CGRect?
    private weak var lastHost: UIView?

    func apply(_ specs: [Spec], accent: UIColor, dark: Bool) {
        guard !specs.isEmpty, let host = LiquidGlass.hostView() else {
            // Nothing to show, or a full-screen sheet covers the app.
            for view in views.values {
                view.center = LiquidGlass.parkedCenter
            }
            lastSpecs = []
            lastHost = nil
            lastClip = nil
            return
        }
        // egui reports the same buttons every frame; only real changes touch the views.
        let touching = views.values.contains { $0.isPressed }
        if !touching, specs == lastSpecs, dark == lastDark, accent == lastAccent, host === lastHost, BehindClip.rect == lastClip {
            return
        }
        lastSpecs = touching ? [] : specs
        lastDark = dark
        lastAccent = accent
        lastHost = host
        lastClip = BehindClip.rect
        let wanted = Set(specs.map { $0.id })
        // Hidden, not destroyed: coming back to a tab reuses the view (see GlassButtons).
        let stale = views.keys.filter { !wanted.contains($0) }
        for id in stale {
            views[id]?.center = LiquidGlass.parkedCenter
        }
        if views.count > 48 {
            for id in stale {
                views[id]?.removeFromSuperview()
                views[id] = nil
            }
        }
        for spec in specs {
            let view: GlassPillView
            if let existing = views[spec.id] {
                view = existing
            } else {
                view = GlassPillView(id: spec.id)
                views[spec.id] = view
            }
            if view.superview !== host {
                host.addSubview(view)
            }
            if view.alpha != spec.alpha {
                view.alpha = spec.alpha
            }
            let interactive = spec.alpha > 0.3 && !spec.behind
            if view.isUserInteractionEnabled != interactive {
                view.isUserInteractionEnabled = interactive
            }
            // bounds + center (not frame) so a press-scale transform never skews placement.
            if view.bounds.size != spec.frame.size {
                view.bounds = CGRect(origin: .zero, size: spec.frame.size)
            }
            let center = CGPoint(x: spec.frame.midX, y: spec.frame.midY)
            if view.center != center {
                view.center = center
            }
            BehindClip.apply(to: view, behind: spec.behind, host: host)
            // A press in progress owns the button; never restyle it under the finger.
            if !view.isPressed {
                view.update(spec, accent: accent, dark: dark)
            }
        }
    }
}

final class GlassPillView: UIView {
    let id: UInt32
    private let button = UIButton(type: .system)
    private var appliedMenu = ""
    /// A menu with check marks opens as a popover that stays open (see TogglePopover), not as a
    /// system menu, which closes at every tap.
    private var opensPopover = false
    /// The stay-open popover needs a real bar button item: iOS 26 grows a popover out of one and
    /// shrinks it back, but draws it beside any other button. So on such a pill a bar of its own
    /// stands in for the button, holding the same kind of item as the map's ... button.
    private var bar: UINavigationBar?
    private var barItem: UIBarButtonItem?
    /// The pill size the bar was last lined up with.
    private var barPlaced: CGSize?
    private var barAttempts = 0

    var isPressed: Bool { button.isHighlighted || button.isTracking }

    init(id: UInt32) {
        self.id = id
        super.init(frame: .zero)
        addSubview(button)
        let identifier = id
        button.addAction(
            UIAction { [weak self] _ in
                if let self, self.opensPopover {
                    self.showPopover()
                    return
                }
                Haptics.light()
                npgo_ios_on_glass_tap(identifier)
            },
            for: .touchUpInside
        )
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    private func showPopover() {
        let identifier = id
        Haptics.light()
        TogglePopover.present(rows: TogglePopover.rows(from: appliedMenu), heading: "Filters", from: button) { index in
            npgo_ios_on_glass_menu(identifier, Int32(index))
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        button.frame = bounds
        placeBar()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil, bar != nil {
            setNeedsLayout()
        }
    }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let hit = super.hitTest(point, with: event)
        guard hit === self else { return hit }
        if let bar, !bar.isHidden {
            return bar
        }
        return button
    }

    private func showBar(symbol: String) {
        if bar == nil {
            let item = UIBarButtonItem(
                image: UIImage(systemName: symbol),
                style: .plain,
                target: self,
                action: #selector(showPopoverFromBar(_:))
            )
            item.tintColor = .label
            item.accessibilityLabel = Self.spokenName(for: symbol)
            let contents = UINavigationItem()
            contents.rightBarButtonItem = item
            let newBar = UINavigationBar()
            let clear = UINavigationBarAppearance()
            clear.configureWithTransparentBackground()
            newBar.standardAppearance = clear
            newBar.scrollEdgeAppearance = clear
            newBar.compactAppearance = clear
            newBar.setItems([contents], animated: false)
            addSubview(newBar)
            bar = newBar
            barItem = item
        }
        bar?.isHidden = false
        button.isHidden = true
        setNeedsLayout()
    }

    private func hideBar() {
        bar?.isHidden = true
        button.isHidden = false
    }

    /// Moves the bar so that its item sits exactly where the pill is. Done once per pill size:
    /// while the popover is open it stands in for the item, which must not move.
    private func placeBar() {
        guard let bar, let barItem, !bar.isHidden, bounds.width > 0, barPlaced != bounds.size else { return }
        let height = max(bar.sizeThatFits(bounds.size).height, bounds.height)
        let size = CGSize(width: bounds.width + 64, height: height)
        bar.bounds = CGRect(origin: .zero, size: size)
        // Until the item can be measured: the usual 16 point margin.
        bar.center = CGPoint(x: bounds.maxX + 16 - size.width / 2, y: bounds.midY)
        bar.layoutIfNeeded()
        guard #available(iOS 17.0, *), window != nil else { return }
        // nil until the bar has made a view for the item.
        if let item = barItem.frame(in: bar), !item.isNull, !item.isEmpty {
            bar.center = CGPoint(
                x: bounds.midX + size.width / 2 - item.midX,
                y: bounds.midY + size.height / 2 - item.midY
            )
            barPlaced = bounds.size
        } else if barAttempts < 5 {
            barAttempts += 1
            DispatchQueue.main.async { [weak self] in self?.setNeedsLayout() }
        }
    }

    @objc private func showPopoverFromBar(_ item: UIBarButtonItem) {
        let identifier = id
        Haptics.light()
        guard let presenter = TogglePopover.presenter(for: self) else { return }
        // The same call as the map's filter.
        TogglePopover.present(
            rows: TogglePopover.rows(from: appliedMenu), heading: "Filters", from: item, in: presenter
        ) { index in
            npgo_ios_on_glass_menu(identifier, Int32(index))
        }
    }

    /// What the button currently shows. Scrolling moves a pill every frame but never changes
    /// this, and rebuilding the glass configuration each frame was needless work.
    private struct Content: Equatable {
        let label: String
        let symbol: String
        let prominent: Bool
        let dark: Bool
        let accent: UIColor
        let compact: Bool
    }
    private var content: Content?

    func update(_ spec: GlassPillLayer.Spec, accent: UIColor, dark: Bool) {
        let style: UIUserInterfaceStyle = dark ? .dark : .light
        if overrideUserInterfaceStyle != style {
            overrideUserInterfaceStyle = style
        }
        // The month view's Today and arrow buttons are a size down from the 44pt ones.
        let compact = spec.frame.height < 40 && (spec.label == "Today" || spec.label == "Reconnect" || spec.symbol.hasPrefix("chevron."))
        if button.frame != bounds {
            button.frame = bounds
        }
        let wanted = Content(
            label: spec.label,
            symbol: spec.symbol,
            prominent: spec.prominent,
            dark: dark,
            accent: accent,
            compact: compact
        )
        applyMenu(spec.menu, symbol: spec.symbol)
        if content == wanted {
            return
        }
        content = wanted
        var config = Self.baseConfiguration(prominent: spec.prominent, accent: accent)
        config.cornerStyle = .capsule
        if !spec.label.isEmpty {
            config.title = spec.label
            // A label is one line: never split a word ("Ma" / "ps") when the pill is snug.
            config.titleLineBreakMode = .byClipping
            config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
                var outgoing = incoming
                outgoing.font = UIFont.systemFont(ofSize: compact ? 14 : 16, weight: .semibold)
                return outgoing
            }
        }
        if !spec.symbol.isEmpty {
            let symbolConfig = UIImage.SymbolConfiguration(pointSize: compact ? 14 : 17, weight: .semibold)
            config.image = UIImage(systemName: spec.symbol, withConfiguration: symbolConfig)
            config.imagePadding = spec.label.isEmpty ? 0 : 6
        }
        config.contentInsets = spec.label.isEmpty
            ? .zero
            : NSDirectionalEdgeInsets(top: compact ? 6 : 8, leading: compact ? 12 : 18, bottom: compact ? 6 : 8, trailing: compact ? 12 : 18)
        button.configuration = config
        button.accessibilityLabel = spec.label.isEmpty ? Self.spokenName(for: spec.symbol) : spec.label
    }

    /// Gives the button its system menu, or notes that it opens the stay-open popover.
    private func applyMenu(_ text: String, symbol: String) {
        guard text != appliedMenu else { return }
        appliedMenu = text
        opensPopover = TogglePopover.keepsOpen(text)
        if #available(iOS 26.0, *), opensPopover, !symbol.isEmpty {
            showBar(symbol: symbol)
        } else {
            hideBar()
        }
        if text.isEmpty || opensPopover {
            button.menu = nil
            button.showsMenuAsPrimaryAction = false
        } else {
            button.menu = Self.makeMenu(from: text, id: id)
            button.showsMenuAsPrimaryAction = true
        }
    }

    private static func spokenName(for symbol: String) -> String {
        switch symbol {
        case "ellipsis": return "More"
        case "minus": return "Decrease"
        case "plus": return "Increase"
        default: return symbol
        }
    }

    /// The iOS 26 glass button, or a plain tinted capsule before iOS 26 (or on an older SDK).
    private static func baseConfiguration(prominent: Bool, accent: UIColor) -> UIButton.Configuration {
        #if compiler(>=6.2)
        if #available(iOS 26.0, *) {
            var glass = UIButton.Configuration.glass()
            if prominent {
                glass.baseBackgroundColor = accent
                glass.baseForegroundColor = .white
            }
            return glass
        }
        #endif
        var fallback = prominent ? UIButton.Configuration.filled() : UIButton.Configuration.gray()
        if prominent {
            fallback.baseBackgroundColor = accent
            fallback.baseForegroundColor = .white
        }
        return fallback
    }

    /// Menu text: one entry per line, `A<TAB>title` (action), `0<TAB>title` / `1<TAB>title`
    /// (a toggle that is off / on) and `-` (start a new group).
    private static func makeMenu(from text: String, id: UInt32) -> UIMenu? {
        var groups: [[UIMenuElement]] = [[]]
        var picked = 0
        for line in text.split(separator: "\n", omittingEmptySubsequences: true) {
            if line == "-" {
                if let last = groups.last, !last.isEmpty {
                    groups.append([])
                }
                continue
            }
            let parts = line.split(separator: "\t", maxSplits: 1, omittingEmptySubsequences: false)
            guard parts.count == 2 else { continue }
            let index = picked
            picked += 1
            let action = UIAction(
                title: String(parts[1]),
                state: parts[0] == "1" ? .on : .off
            ) { _ in
                Haptics.light()
                npgo_ios_on_glass_menu(id, Int32(index))
            }
            groups[groups.count - 1].append(action)
        }
        let filled = groups.filter { !$0.isEmpty }
        guard !filled.isEmpty else { return nil }
        if filled.count == 1 {
            return UIMenu(children: filled[0])
        }
        return UIMenu(children: filled.map { UIMenu(title: "", options: .displayInline, children: $0) })
    }
}

// MARK: - Native sliders
//
// Sliders are Apple's own `UISlider`. Built against the iOS 26 SDK the thumb is the glass
// lens that grows when you press it, follows your finger and settles when you let go. Rust
// positions each slider every frame and receives values through `npgo_ios_on_glass_slider`.

@_cdecl("npgo_ios_set_glass_sliders")
public func npgo_ios_set_glass_sliders(
    _ sliders: UnsafePointer<NpgoGlassSlider>?,
    _ count: Int32,
    _ accent: UInt32,
    _ dark: Bool
) {
    // Copy everything out now: the buffer is only valid during this call.
    var specs: [GlassSliderLayer.Spec] = []
    if let sliders, count > 0 {
        for index in 0..<Int(count) {
            let raw = sliders[index]
            specs.append(
                GlassSliderLayer.Spec(
                    id: raw.id,
                    frame: CGRect(
                        x: CGFloat(raw.x),
                        y: CGFloat(raw.y),
                        width: CGFloat(raw.width),
                        height: CGFloat(raw.height)
                    ),
                    alpha: CGFloat(abs(raw.alpha)),
                    behind: raw.alpha < 0,
                    minimum: raw.min,
                    maximum: raw.max,
                    value: raw.value,
                    step: raw.step
                )
            )
        }
    }
    let tint = glassColor(rgba: accent)
    if Thread.isMainThread {
        GlassSliderLayer.shared.apply(specs, accent: tint, dark: dark)
    } else {
        DispatchQueue.main.async { GlassSliderLayer.shared.apply(specs, accent: tint, dark: dark) }
    }
}

final class GlassSliderLayer {
    static let shared = GlassSliderLayer()

    struct Spec: Equatable {
        let id: UInt32
        let frame: CGRect
        let alpha: CGFloat
        let behind: Bool
        let minimum: Float
        let maximum: Float
        let value: Float
        let step: Float
    }

    private var views: [UInt32: UISlider] = [:]
    private var steps: [UInt32: Float] = [:]
    /// When the user last moved each slider, so Rust's older value never drags it back.
    private var userChange: [UInt32: CFTimeInterval] = [:]
    private var lastSpecs: [Spec] = []
    private var lastDark: Bool?
    private var lastAccent: UIColor?
    private var lastClip: CGRect?
    private weak var lastHost: UIView?

    func apply(_ specs: [Spec], accent: UIColor, dark: Bool) {
        guard !specs.isEmpty, let host = LiquidGlass.hostView() else {
            // Nothing to show, or a full-screen sheet covers the app.
            for view in views.values {
                view.center = LiquidGlass.parkedCenter
            }
            lastSpecs = []
            lastHost = nil
            lastClip = nil
            return
        }
        // egui reports the same sliders every frame; only real changes touch the views.
        let touching = views.values.contains { $0.isTracking }
        if !touching, specs == lastSpecs, dark == lastDark, accent == lastAccent, host === lastHost, BehindClip.rect == lastClip {
            return
        }
        lastSpecs = touching ? [] : specs
        lastDark = dark
        lastAccent = accent
        lastHost = host
        lastClip = BehindClip.rect
        let wanted = Set(specs.map { $0.id })
        let stale = views.keys.filter { !wanted.contains($0) }
        for id in stale {
            views[id]?.center = LiquidGlass.parkedCenter
        }
        if views.count > 48 {
            for id in stale {
                views[id]?.removeFromSuperview()
                views[id] = nil
                steps[id] = nil
                userChange[id] = nil
            }
        }
        let now = CACurrentMediaTime()
        for spec in specs {
            let view: UISlider
            if let existing = views[spec.id] {
                view = existing
            } else {
                view = makeSlider(id: spec.id)
                views[spec.id] = view
            }
            if view.superview !== host {
                host.addSubview(view)
            }
            if view.alpha != spec.alpha {
                view.alpha = spec.alpha
            }
            // A touch in progress owns the slider; never move or restyle it under the finger.
            if view.isTracking {
                continue
            }
            let style: UIUserInterfaceStyle = dark ? .dark : .light
            if view.overrideUserInterfaceStyle != style {
                view.overrideUserInterfaceStyle = style
            }
            if view.minimumTrackTintColor != accent {
                view.minimumTrackTintColor = accent
            }
            steps[spec.id] = spec.step
            if view.minimumValue != spec.minimum { view.minimumValue = spec.minimum }
            if view.maximumValue != spec.maximum { view.maximumValue = spec.maximum }
            let recentlyMoved = (userChange[spec.id]).map { now - $0 < 0.5 } ?? false
            if abs(view.value - spec.value) > 0.001, !recentlyMoved {
                view.setValue(spec.value, animated: false)
            }
            // Full slot width, centred in the slot at the slider's natural height.
            let natural = max(view.intrinsicContentSize.height, 34)
            if view.bounds.size != CGSize(width: spec.frame.width, height: natural) {
                view.bounds = CGRect(x: 0, y: 0, width: spec.frame.width, height: natural)
            }
            let center = CGPoint(x: spec.frame.midX, y: spec.frame.midY)
            if view.center != center {
                view.center = center
            }
            if view.isUserInteractionEnabled == spec.behind {
                view.isUserInteractionEnabled = !spec.behind
            }
            BehindClip.apply(to: view, behind: spec.behind, host: host)
        }
    }

    private func makeSlider(id: UInt32) -> UISlider {
        let slider = UISlider()
        slider.isContinuous = true
        var lastTick: Float?
        slider.addAction(
            UIAction { [weak self, weak slider] _ in
                guard let self, let slider else { return }
                var value = slider.value
                if let step = self.steps[id], step > 0 {
                    value = (value / step).rounded() * step
                    value = min(max(value, slider.minimumValue), slider.maximumValue)
                    if lastTick != value {
                        if lastTick != nil {
                            Haptics.selection()
                        }
                        lastTick = value
                    }
                }
                self.userChange[id] = CACurrentMediaTime()
                npgo_ios_on_glass_slider(id, value)
            },
            for: .valueChanged
        )
        slider.addAction(
            UIAction { _ in lastTick = nil },
            for: [.touchUpInside, .touchUpOutside, .touchCancel]
        )
        return slider
    }
}

// MARK: - Blurred backdrop behind dialogs
//
// A dialog is drawn by egui, so the blur cannot sit behind it. Instead one native blur view
// covers the whole screen except the dialog's own rect (a rounded hole in its mask), which is
// how iOS alerts blur the page behind them. The dialog stays sharp and egui keeps all touches.

@_cdecl("npgo_ios_set_glass_backdrop")
public func npgo_ios_set_glass_backdrop(
    _ visible: Bool,
    _ x: Float,
    _ y: Float,
    _ width: Float,
    _ height: Float,
    _ radius: Float,
    _ dark: Bool
) {
    let hole = CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(width), height: CGFloat(height))
    let corner = CGFloat(radius)
    let run = { GlassBackdropLayer.shared.apply(visible: visible, hole: hole, radius: corner, dark: dark) }
    if Thread.isMainThread { run() } else { DispatchQueue.main.async { run() } }
}

final class GlassBackdropLayer {
    static let shared = GlassBackdropLayer()

    // The page behind a sheet is only dimmed, like Apple's own sheets: one vector layer with the
    // sheet cut out of it. There is deliberately no blur; a live blur behind a moving sheet
    // costs far more than the whole rest of the screen.
    private let dim = CAShapeLayer()
    private var shown = false

    func apply(visible: Bool, hole: CGRect, radius: CGFloat, dark: Bool) {
        if !visible {
            hide()
            return
        }
        guard let host = LiquidGlass.hostView() else { return }
        let screen = host.bounds
        if dim.superlayer !== host.layer {
            host.layer.addSublayer(dim)
        }
        // Always above the page's glass controls, whatever order the views were added in.
        dim.zPosition = 501
        dim.fillRule = .evenOdd
        dim.fillColor = UIColor.black.withAlphaComponent(dark ? 0.42 : 0.2).cgColor
        let path = UIBezierPath(rect: CGRect(origin: .zero, size: screen.size))
        path.append(UIBezierPath(roundedRect: hole, cornerRadius: radius))
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        dim.frame = CGRect(origin: .zero, size: screen.size)
        dim.path = path.cgPath
        CATransaction.commit()
        if !shown {
            shown = true
            dim.removeAllAnimations()
            dim.opacity = 1
            let fade = CABasicAnimation(keyPath: "opacity")
            fade.fromValue = 0
            fade.toValue = 1
            fade.duration = 0.25
            fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
            dim.add(fade, forKey: "fade")
        }
    }

    private func hide() {
        guard shown else { return }
        shown = false
        CATransaction.begin()
        CATransaction.setCompletionBlock { [weak self] in
            if self?.shown == false { self?.dim.removeFromSuperlayer() }
        }
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = dim.presentation()?.opacity ?? 1
        fade.toValue = 0
        fade.duration = 0.25
        fade.timingFunction = CAMediaTimingFunction(name: .easeIn)
        dim.opacity = 0
        dim.add(fade, forKey: "fade")
        CATransaction.commit()
    }
}
