import UIKit

// MARK: - Native glass segmented controls
//
// Segmented controls (Timetable / CT & Exam, theme and style pickers, ...) are real Liquid
// Glass tracks floated over the egui view and positioned by Rust each frame. They share the
// press-and-drag lens with the tab bar. Picks go back through `npgo_ios_on_glass_segment`.

@_cdecl("npgo_ios_set_glass_segments")
public func npgo_ios_set_glass_segments(
    _ segments: UnsafePointer<NpgoGlassSegments>?,
    _ count: Int32,
    _ accent: UInt32,
    _ dark: Bool
) {
    // Copy everything out now: the buffer is only valid during this call.
    var specs: [GlassSegmentLayer.Spec] = []
    if let segments, count > 0 {
        for index in 0..<Int(count) {
            let raw = segments[index]
            guard let labels = raw.labels else { continue }
            let titles = String(cString: labels)
                .split(separator: "\n", omittingEmptySubsequences: false)
                .map { String($0) }
            specs.append(
                GlassSegmentLayer.Spec(
                    id: raw.id,
                    frame: CGRect(
                        x: CGFloat(raw.x),
                        y: CGFloat(raw.y),
                        width: CGFloat(raw.width),
                        height: CGFloat(raw.height)
                    ),
                    labels: titles,
                    selected: Int(raw.selected),
                    alpha: CGFloat(raw.alpha)
                )
            )
        }
    }
    let tint = glassColor(rgba: accent)
    if Thread.isMainThread {
        GlassSegmentLayer.shared.apply(specs, accent: tint, dark: dark)
    } else {
        DispatchQueue.main.async { GlassSegmentLayer.shared.apply(specs, accent: tint, dark: dark) }
    }
}

final class GlassSegmentLayer {
    static let shared = GlassSegmentLayer()

    struct Spec: Equatable {
        let id: UInt32
        let frame: CGRect
        let labels: [String]
        let selected: Int
        let alpha: CGFloat
    }

    private var views: [UInt32: GlassSegmentedView] = [:]
    private var lastSpecs: [Spec] = []
    private var lastAccent: UIColor?
    private var lastDark: Bool?
    private weak var lastHost: UIView?

    func apply(_ specs: [Spec], accent: UIColor, dark: Bool) {
        guard !specs.isEmpty, let host = LiquidGlass.hostView() else {
            // Nothing to show, or a full-screen sheet covers the app.
            for view in views.values {
                view.isHidden = true
            }
            lastSpecs = []
            lastHost = nil
            return
        }
        // egui reports the same controls every frame; only real changes touch the views.
        // A control being dragged is skipped below, so never mark such a frame as applied.
        let dragging = views.values.contains { $0.isDragging }
        if !dragging, specs == lastSpecs, accent == lastAccent, dark == lastDark, host === lastHost {
            return
        }
        lastSpecs = dragging ? [] : specs
        lastAccent = accent
        lastDark = dark
        lastHost = host
        let wanted = Set(specs.map { $0.id })
        let stale = views.keys.filter { !wanted.contains($0) }
        for id in stale {
            views[id]?.removeFromSuperview()
            views[id] = nil
        }
        for spec in specs {
            let view: GlassSegmentedView
            if let existing = views[spec.id] {
                view = existing
            } else {
                view = GlassSegmentedView()
                let id = spec.id
                view.onSelect = { index in
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    npgo_ios_on_glass_segment(id, Int32(index))
                }
                views[spec.id] = view
            }
            if view.superview !== host {
                host.addSubview(view)
            }
            view.isHidden = false
            view.alpha = spec.alpha
            // A drag in progress owns the control; never move or restyle it under the finger.
            if view.isDragging {
                continue
            }
            // The track is 44pt tall, centred in the space egui reserved for it.
            let height = min(spec.frame.height, 44)
            let frame = CGRect(
                x: spec.frame.minX,
                y: spec.frame.midY - height / 2,
                width: spec.frame.width,
                height: height
            )
            UIView.performWithoutAnimation {
                view.frame = frame
                view.layoutIfNeeded()
            }
            view.configure(labels: spec.labels, selected: spec.selected, accent: accent, dark: dark)
        }
    }
}

// MARK: - Segmented view

private final class GlassSegmentedView: GlassTrackView {
    private var labels: [String] = []

    override var edgeInset: CGFloat { 3 }
    override var lensInset: CGSize { CGSize(width: 0, height: 0) }
    override var lensGrowth: CGSize { CGSize(width: 14, height: 10) }

    override init() {
        super.init()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(labels: [String], selected: Int, accent: UIColor, dark: Bool) {
        if labels != self.labels {
            self.labels = labels
            setItems(labels.map { GlassSegmentItem(title: $0) })
        }
        style(accent: accent, dark: dark)
        applySelection(selected)
    }
}

private final class GlassSegmentItem: GlassTrackItem {
    private let label = UILabel()

    override var magnifiedScale: CGFloat { 1.02 + 0.10 * GlassRefraction.strength }

    init(title: String) {
        super.init(frame: .zero)
        label.text = title
        label.font = UIFont.systemFont(ofSize: 14, weight: .semibold)
        label.textAlignment = .center
        label.adjustsFontSizeToFitWidth = true
        label.minimumScaleFactor = 0.75
        label.isUserInteractionEnabled = false
        addSubview(label)
        isAccessibilityElement = true
        accessibilityLabel = title
        accessibilityTraits = .button
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func apply(selected: Bool, accent: UIColor) {
        label.textColor = selected ? UIColor.label : UIColor.secondaryLabel
        accessibilityTraits = selected ? [.button, .selected] : .button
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
        label.frame = bounds.insetBy(dx: 6, dy: 0)
    }
}
