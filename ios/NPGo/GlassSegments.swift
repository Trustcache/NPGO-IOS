import UIKit

// MARK: - Native segmented controls
//
// Segmented controls (Timetable / CT & Exam, theme and style pickers, ...) are Apple's own
// `UISegmentedControl`. Built against the iOS 26 SDK that is the real glass control: a glass
// capsule whose selection lens bounces, stretches and can be dragged between segments.
// Rust positions each control every frame and receives picks through
// `npgo_ios_on_glass_segment`.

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
                    alpha: CGFloat(abs(raw.alpha)),
                    behind: raw.alpha < 0
                )
            )
        }
    }
    _ = accent
    if Thread.isMainThread {
        GlassSegmentLayer.shared.apply(specs, dark: dark)
    } else {
        DispatchQueue.main.async { GlassSegmentLayer.shared.apply(specs, dark: dark) }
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
        /// Belongs to the page behind a sliding page: clipped to the uncovered part.
        let behind: Bool
    }

    private var views: [UInt32: UISegmentedControl] = [:]
    private var titles: [UInt32: [String]] = [:]
    private var dragHaptics: [UInt32: DragHaptics] = [:]
    private var lastSpecs: [Spec] = []
    private var lastDark: Bool?
    private var lastClip: CGRect?
    private weak var lastHost: UIView?

    func apply(_ specs: [Spec], dark: Bool) {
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
        // egui reports the same controls every frame; only real changes touch the views.
        // A control being touched is skipped below, so such a frame is never marked applied.
        let touching = views.values.contains { $0.isTracking }
        if !touching, specs == lastSpecs, dark == lastDark, host === lastHost, BehindClip.rect == lastClip {
            return
        }
        lastSpecs = touching ? [] : specs
        lastDark = dark
        lastHost = host
        lastClip = BehindClip.rect
        let wanted = Set(specs.map { $0.id })
        let stale = views.keys.filter { !wanted.contains($0) }
        // Hidden, not destroyed: coming back to a tab reuses the glass view (see GlassButtons).
        for id in stale {
            views[id]?.center = LiquidGlass.parkedCenter
        }
        if views.count > 48 {
            for id in stale {
                views[id]?.removeFromSuperview()
                views[id] = nil
                titles[id] = nil
                dragHaptics[id] = nil
            }
        }
        for spec in specs {
            let view: UISegmentedControl
            if let existing = views[spec.id] {
                view = existing
            } else {
                view = makeControl(id: spec.id)
                views[spec.id] = view
            }
            if view.superview !== host {
                host.addSubview(view)
            }
            if view.alpha != spec.alpha {
                view.alpha = spec.alpha
            }
            // A touch in progress owns the control; never move or restyle it under the finger.
            if view.isTracking {
                continue
            }
            let style: UIUserInterfaceStyle = dark ? .dark : .light
            if view.overrideUserInterfaceStyle != style {
                view.overrideUserInterfaceStyle = style
            }
            if titles[spec.id] != spec.labels {
                titles[spec.id] = spec.labels
                view.removeAllSegments()
                for (index, label) in spec.labels.enumerated() {
                    view.insertSegment(withTitle: label, at: index, animated: false)
                }
            }
            if view.selectedSegmentIndex != spec.selected,
               spec.selected >= 0,
               spec.selected < view.numberOfSegments {
                view.selectedSegmentIndex = spec.selected
            }
            // The control is centred in the space egui reserved for it.
            let height = min(spec.frame.height, 40)
            let size = CGSize(width: spec.frame.width, height: height)
            if view.bounds.size != size {
                view.bounds = CGRect(origin: .zero, size: size)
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

    /// Built ahead of time while the app is idle (see `GlassSwitchLayer.prepareSpares`).
    private var spare: [UISegmentedControl] = []

    func prepareSpares(_ count: Int) {
        while spare.count < count {
            spare.append(UISegmentedControl(items: []))
        }
    }

    private func makeControl(id: UInt32) -> UISegmentedControl {
        let control = spare.popLast() ?? UISegmentedControl(items: [])
        let font = UIFont.systemFont(ofSize: 14, weight: .semibold)
        control.setTitleTextAttributes([.font: font], for: .normal)
        control.setTitleTextAttributes([.font: font], for: .selected)
        let drag = DragHaptics(on: control) { [weak control] in control?.numberOfSegments ?? 0 }
        dragHaptics[id] = drag
        control.addAction(
            UIAction { [weak control, weak drag] _ in
                guard let control else { return }
                if drag?.justTicked(control.selectedSegmentIndex) != true {
                    Haptics.selection()
                }
                npgo_ios_on_glass_segment(id, Int32(control.selectedSegmentIndex))
            },
            for: .valueChanged
        )
        return control
    }
}
