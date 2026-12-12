import UIKit

// MARK: - Glass track with a draggable lens
//
// The tab bar and the segmented controls share this behaviour, modelled on the iOS 26 tab
// bar: a capsule of Liquid Glass holds the items, a soft "lens" rests behind the selected
// one, and pressing and holding pops a real glass slab out of the track. The slab can be
// dragged along the items, refracting the labels and the page behind it, and settles on the
// nearest item when released.

/// One selectable item inside a glass track (a tab or a segment).
class GlassTrackItem: UIControl {
    /// Colour the item for its selected or unselected state.
    func apply(selected: Bool, accent: UIColor) {}

    /// How much the item grows while the popped lens is over it.
    var magnifiedScale: CGFloat { GlassRefraction.itemScale }

    func setMagnified(_ magnified: Bool) {
        UIView.animate(
            withDuration: 0.25,
            delay: 0,
            usingSpringWithDamping: 0.7,
            initialSpringVelocity: 0.4,
            options: [.allowUserInteraction, .beginFromCurrentState]
        ) {
            let scale: CGFloat = magnified ? self.magnifiedScale : 1.0
            self.transform = CGAffineTransform(scaleX: scale, y: scale)
        }
    }
}

class GlassTrackView: UIView {
    /// Called with the chosen item index after a tap or after a drag is released.
    var onSelect: ((Int) -> Void)?
    /// Items that trigger an action but never become the selected one (the Scan tab).
    var actionOnlyItems: Set<Int> = []

    private let effectView: UIVisualEffectView
    private let hasGlass: Bool
    private var nativeCorners = false
    private let restLens = UIView()
    private let popLens: UIVisualEffectView
    private let popHasGlass: Bool
    private var popNativeCorners = false
    private let magnifier = GlassMagnifier()
    private var displayLink: CADisplayLink?
    private var lensTint: UIColor?
    private(set) var items: [GlassTrackItem] = []
    private(set) var selected = -1
    private(set) var accent = UIColor.systemBlue
    private var laidOut = false
    private var lastLayoutSize = CGSize.zero
    private var dragging = false
    private var dragIndex = -1
    private var grabOffset: CGFloat = 0
    private var lastDragX: CGFloat = 0
    private var lastDragTime: CFTimeInterval = 0
    private var dragVelocity: CGFloat = 0
    private let selectionHaptic = UISelectionFeedbackGenerator()
    private let impactHaptic = UIImpactFeedbackGenerator(style: .soft)

    // Geometry knobs for subclasses.
    /// Space between the track edge and its items.
    var edgeInset: CGFloat { 6 }
    /// How far the resting lens is pulled in from its item's edges.
    var lensInset: CGSize { CGSize(width: 3, height: 1) }
    /// How much larger than resting the popped lens is.
    var lensGrowth: CGSize { CGSize(width: 16, height: 16) }

    var isDragging: Bool { dragging }

    init() {
        let glass = LiquidGlass.makeEffect()
        hasGlass = glass != nil
        effectView = UIVisualEffectView(effect: glass ?? UIBlurEffect(style: .systemThinMaterial))
        let lensGlass = LiquidGlass.makeEffect()
        popHasGlass = lensGlass != nil
        popLens = UIVisualEffectView(effect: lensGlass ?? UIBlurEffect(style: .systemUltraThinMaterial))
        super.init(frame: .zero)
        backgroundColor = .clear
        isOpaque = false
        addSubview(effectView)

        if hasGlass {
            nativeCorners = LiquidGlass.applyNativeCapsule(to: effectView)
        }
        if !nativeCorners {
            // No iOS 26 corner configuration: mask the track to a capsule ourselves.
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

        // The resting lens: a soft capsule behind the selected item.
        restLens.isUserInteractionEnabled = false
        restLens.layer.cornerCurve = .continuous
        restLens.layer.borderWidth = 0.5
        effectView.contentView.addSubview(restLens)

        // The popped lens: real glass, above the items so it refracts them.
        configurePopLens()
        addSubview(popLens)
        insertSubview(magnifier, belowSubview: popLens)

        let press = UILongPressGestureRecognizer(target: self, action: #selector(handlePress(_:)))
        press.minimumPressDuration = 0.12
        // Keep following the finger however far it travels while held.
        press.allowableMovement = 10_000
        addGestureRecognizer(press)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    private func configurePopLens() {
        popLens.isUserInteractionEnabled = false
        popLens.isHidden = true
        popLens.alpha = 0
        popNativeCorners = popHasGlass ? LiquidGlass.applyNativeCapsule(to: popLens) : false
        if !popNativeCorners {
            popLens.clipsToBounds = true
            popLens.layer.cornerCurve = .continuous
        }
        if !popHasGlass {
            popLens.layer.borderWidth = 0.5
            popLens.layer.borderColor = UIColor.separator.cgColor
        }
    }

    // MARK: Items

    func setItems(_ newItems: [GlassTrackItem]) {
        for item in items {
            item.removeFromSuperview()
        }
        items = newItems
        for (index, item) in newItems.enumerated() {
            item.tag = index
            item.addTarget(self, action: #selector(itemTapped(_:)), for: .touchUpInside)
            effectView.contentView.addSubview(item)
        }
        setNeedsLayout()
        refreshItemStates()
    }

    private func refreshItemStates() {
        for (index, item) in items.enumerated() {
            item.apply(selected: index == selected, accent: accent)
        }
    }

    // MARK: Styling

    func style(accent: UIColor, dark: Bool) {
        let accentChanged = accent != self.accent
        self.accent = accent
        overrideUserInterfaceStyle = dark ? .dark : .light
        effectView.layer.borderColor = UIColor.separator.cgColor
        restLens.backgroundColor = UIColor(white: dark ? 1 : 0, alpha: dark ? 0.15 : 0.09)
        restLens.layer.borderColor = UIColor(white: dark ? 1 : 0, alpha: dark ? 0.22 : 0.10).cgColor
        if accentChanged, popHasGlass, !dragging {
            // Tint the popped glass lightly with the app's accent colour.
            let tint = accent.withAlphaComponent(0.10 + 0.12 * GlassRefraction.strength)
            if let tinted = LiquidGlass.makeEffect(tint: tint) {
                popLens.effect = tinted
            }
        }
        if !dragging {
            refreshItemStates()
        }
    }

    // MARK: Selection

    /// Select `index` (from Rust or a tap). Ignored while a drag is in progress.
    func applySelection(_ index: Int) {
        guard !dragging else { return }
        select(index, animated: laidOut && selected >= 0 && index >= 0)
    }

    private func select(_ index: Int, animated: Bool) {
        guard index != selected else { return }
        let previous = selected
        selected = index
        refreshItemStates()
        guard index >= 0, index < items.count else {
            restLens.isHidden = true
            return
        }
        restLens.isHidden = false
        restLens.alpha = 1
        let rest = restLensRect(for: index)
        restLens.layer.cornerRadius = rest.height / 2
        guard animated, previous >= 0, !dragging else {
            placeRestLens(at: index)
            return
        }
        restLens.bounds = CGRect(origin: .zero, size: rest.size)
        UIView.animate(
            withDuration: 0.5,
            delay: 0,
            usingSpringWithDamping: 0.74,
            initialSpringVelocity: 0.7,
            options: [.allowUserInteraction, .beginFromCurrentState]
        ) {
            self.restLens.center = CGPoint(x: rest.midX, y: rest.midY)
        }
        // A brief stretch while it travels gives the lens its liquid feel.
        UIView.animateKeyframes(
            withDuration: 0.5,
            delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState]
        ) {
            UIView.addKeyframe(withRelativeStartTime: 0, relativeDuration: 0.4) {
                self.restLens.transform = CGAffineTransform(scaleX: 1.2, y: 0.94)
            }
            UIView.addKeyframe(withRelativeStartTime: 0.4, relativeDuration: 0.6) {
                self.restLens.transform = .identity
            }
        }
    }

    @objc private func itemTapped(_ sender: GlassTrackItem) {
        let index = sender.tag
        if actionOnlyItems.contains(index) {
            onSelect?(index)
            return
        }
        guard index != selected else { return }
        select(index, animated: true)
        onSelect?(index)
    }

    // MARK: Geometry

    private func slotWidth() -> CGFloat {
        max(1, (bounds.width - edgeInset * 2) / CGFloat(max(1, items.count)))
    }

    private func itemRect(_ index: Int) -> CGRect {
        let slot = slotWidth()
        return CGRect(
            x: edgeInset + CGFloat(index) * slot,
            y: edgeInset,
            width: slot,
            height: max(1, bounds.height - edgeInset * 2)
        )
    }

    private func restLensRect(for index: Int) -> CGRect {
        itemRect(index).insetBy(dx: lensInset.width, dy: lensInset.height)
    }

    private func poppedLensSize(for index: Int) -> CGSize {
        let rest = restLensRect(for: index).size
        let growth = GlassRefraction.growth
        return CGSize(
            width: rest.width + lensGrowth.width * growth,
            height: rest.height + lensGrowth.height * growth
        )
    }

    private func nearestIndex(forX x: CGFloat) -> Int {
        guard !items.isEmpty else { return -1 }
        let slot = slotWidth()
        let raw = Int(((x - edgeInset) / slot).rounded(.down))
        return min(max(raw, 0), items.count - 1)
    }

    private func placeRestLens(at index: Int) {
        guard index >= 0, index < items.count else { return }
        let rest = restLensRect(for: index)
        restLens.layer.removeAllAnimations()
        restLens.transform = .identity
        restLens.layer.cornerRadius = rest.height / 2
        restLens.bounds = CGRect(origin: .zero, size: rest.size)
        restLens.center = CGPoint(x: rest.midX, y: rest.midY)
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
        for (index, item) in items.enumerated() {
            let rect = itemRect(index)
            // bounds + center (not frame) so a magnify transform never skews placement.
            item.bounds = CGRect(origin: .zero, size: rect.size)
            item.center = CGPoint(x: rect.midX, y: rect.midY)
        }
        // Re-seat the lens only when the track's size changed, so a layout pass never cuts
        // short a slide that is in flight.
        if !dragging, bounds.size != lastLayoutSize {
            placeRestLens(at: selected)
        }
        lastLayoutSize = bounds.size
        laidOut = bounds.width > 1
    }

    // MARK: Magnifier

    private func startMagnifying() {
        stopMagnifying()
        let link = CADisplayLink(target: self, selector: #selector(magnifyTick))
        link.preferredFramesPerSecond = 30
        link.add(to: .main, forMode: .common)
        displayLink = link
        refreshMagnifier()
    }

    private func stopMagnifying() {
        displayLink?.invalidate()
        displayLink = nil
    }

    @objc private func magnifyTick() {
        guard dragging, window != nil else {
            stopMagnifying()
            return
        }
        refreshMagnifier()
    }

    /// Re-take the picture the lens magnifies: the live app under the lens, enlarged.
    private func refreshMagnifier() {
        guard dragging, !magnifier.isHidden, let host = LiquidGlass.hostView() else { return }
        let center = convert(popLens.center, to: host)
        let picture = GlassMagnifier.capture(
            host: host,
            center: center,
            size: magnifier.bounds.size,
            magnification: GlassRefraction.magnification,
            hiding: [popLens, magnifier]
        )
        magnifier.show(snapshot: picture)
    }

    // MARK: Press and drag

    @objc private func handlePress(_ gesture: UILongPressGestureRecognizer) {
        let location = gesture.location(in: self)
        switch gesture.state {
        case .began:
            beginDrag(at: location)
        case .changed:
            updateDrag(at: location)
        case .ended:
            endDrag(commit: true)
        case .cancelled, .failed:
            endDrag(commit: false)
        default:
            break
        }
    }

    private func beginDrag(at location: CGPoint) {
        guard !items.isEmpty, !dragging else { return }
        dragging = true
        dragIndex = nearestIndex(forX: location.x)
        let start = itemRect(dragIndex)
        grabOffset = location.x - start.midX
        lastDragX = location.x
        lastDragTime = CACurrentMediaTime()
        dragVelocity = 0
        selectionHaptic.prepare()
        impactHaptic.impactOccurred()

        let size = poppedLensSize(for: dragIndex)
        popLens.layer.removeAllAnimations()
        popLens.isHidden = false
        popLens.alpha = 0
        popLens.transform = .identity
        popLens.bounds = CGRect(origin: .zero, size: size)
        popLens.center = CGPoint(x: start.midX, y: bounds.midY)
        if !popNativeCorners {
            popLens.layer.cornerRadius = size.height / 2
        }
        popLens.transform = CGAffineTransform(scaleX: 0.8, y: 0.8)
        bringSubviewToFront(popLens)
        insertSubview(magnifier, belowSubview: popLens)
        let magnifies = popHasGlass && GlassRefraction.strength > 0.03
        magnifier.layer.removeAllAnimations()
        magnifier.clear()
        magnifier.bounds = popLens.bounds
        magnifier.center = popLens.center
        magnifier.transform = popLens.transform
        magnifier.isHidden = !magnifies
        magnifier.alpha = 0
        UIView.animate(
            withDuration: 0.4,
            delay: 0,
            usingSpringWithDamping: 0.68,
            initialSpringVelocity: 0.8,
            options: [.allowUserInteraction, .beginFromCurrentState]
        ) {
            self.popLens.alpha = 1
            self.popLens.transform = .identity
            self.magnifier.alpha = magnifies ? 1 : 0
            self.magnifier.transform = .identity
            self.restLens.alpha = 0
        }
        previewDragItems()
        if magnifies {
            startMagnifying()
        }
    }

    private func updateDrag(at location: CGPoint) {
        guard dragging, !items.isEmpty else { return }
        // Long-press gestures report no velocity, so estimate it from successive samples.
        let now = CACurrentMediaTime()
        let elapsed = max(now - lastDragTime, 0.001)
        let instant = (location.x - lastDragX) / CGFloat(elapsed)
        dragVelocity = dragVelocity * 0.7 + instant * 0.3
        lastDragX = location.x
        lastDragTime = now
        let minX = itemRect(0).midX
        let maxX = itemRect(items.count - 1).midX
        let x = min(max(location.x - grabOffset, minX), maxX)
        popLens.center = CGPoint(x: x, y: bounds.midY)
        // Stretch a little along the direction of travel.
        let stretch = 1 + min(abs(dragVelocity) / 5000, 0.14)
        popLens.transform = CGAffineTransform(scaleX: stretch, y: 1 - (stretch - 1) * 0.5)
        magnifier.center = popLens.center
        magnifier.transform = popLens.transform
        let nearest = nearestIndex(forX: x)
        if nearest != dragIndex {
            dragIndex = nearest
            selectionHaptic.selectionChanged()
            previewDragItems()
        }
    }

    /// While dragging, the item under the lens looks selected and grows.
    private func previewDragItems() {
        for (index, item) in items.enumerated() {
            item.apply(selected: index == dragIndex, accent: accent)
            item.setMagnified(index == dragIndex)
        }
    }

    private func endDrag(commit: Bool) {
        guard dragging else { return }
        dragging = false
        let chosen = commit ? dragIndex : selected
        dragIndex = -1
        let isAction = actionOnlyItems.contains(chosen)
        // The lens settles on the chosen item, or goes back to the selected one for an action.
        let landing = (chosen < 0 || isAction) ? max(selected, 0) : chosen
        let rest = restLensRect(for: landing)

        // The resting lens is ready under the glass before the glass fades into it.
        let previous = selected
        if !isAction && chosen >= 0 {
            selected = chosen
        }
        restLens.isHidden = selected < 0 || selected >= items.count
        placeRestLens(at: selected)
        refreshItemStates()
        for item in items {
            item.setMagnified(false)
        }

        UIView.animate(
            withDuration: 0.45,
            delay: 0,
            usingSpringWithDamping: 0.78,
            initialSpringVelocity: 0.6,
            options: [.allowUserInteraction, .beginFromCurrentState]
        ) {
            self.popLens.bounds = CGRect(origin: .zero, size: rest.size)
            self.popLens.center = CGPoint(x: rest.midX, y: rest.midY)
            self.popLens.transform = .identity
            self.magnifier.bounds = CGRect(origin: .zero, size: rest.size)
            self.magnifier.center = CGPoint(x: rest.midX, y: rest.midY)
            self.magnifier.transform = .identity
        }
        UIView.animate(
            withDuration: 0.25,
            delay: 0.2,
            options: [.beginFromCurrentState]
        ) {
            self.popLens.alpha = 0
            self.magnifier.alpha = 0
            self.restLens.alpha = 1
        } completion: { _ in
            if !self.dragging {
                self.popLens.isHidden = true
                self.magnifier.isHidden = true
                self.magnifier.clear()
            }
        }
        stopMagnifying()

        guard commit, chosen >= 0 else { return }
        impactHaptic.impactOccurred()
        if isAction {
            onSelect?(chosen)
        } else if chosen != previous {
            onSelect?(chosen)
        }
    }
}
