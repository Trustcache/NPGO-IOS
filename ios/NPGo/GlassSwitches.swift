import UIKit

// MARK: - Native switches
//
// On/off switches are Apple's own `UISwitch`. Built against the iOS 26 SDK its thumb turns into
// a glass lens when you press, drag or hold it. Rust positions each switch every frame (the
// row's right-hand slot) and receives changes through `npgo_ios_on_glass_switch`.

@_cdecl("npgo_ios_set_glass_switches")
public func npgo_ios_set_glass_switches(
    _ switches: UnsafePointer<NpgoGlassSwitch>?,
    _ count: Int32,
    _ dark: Bool
) {
    // Copy everything out now: the buffer is only valid during this call.
    var specs: [GlassSwitchLayer.Spec] = []
    if let switches, count > 0 {
        for index in 0..<Int(count) {
            let raw = switches[index]
            specs.append(
                GlassSwitchLayer.Spec(
                    id: raw.id,
                    frame: CGRect(
                        x: CGFloat(raw.x),
                        y: CGFloat(raw.y),
                        width: CGFloat(raw.width),
                        height: CGFloat(raw.height)
                    ),
                    on: raw.on != 0,
                    alpha: CGFloat(abs(raw.alpha)),
                    behind: raw.alpha < 0
                )
            )
        }
    }
    if Thread.isMainThread {
        GlassSwitchLayer.shared.apply(specs, dark: dark)
    } else {
        DispatchQueue.main.async { GlassSwitchLayer.shared.apply(specs, dark: dark) }
    }
}

final class GlassSwitchLayer {
    static let shared = GlassSwitchLayer()

    struct Spec: Equatable {
        let id: UInt32
        let frame: CGRect
        let on: Bool
        let alpha: CGFloat
        let behind: Bool
    }

    private var views: [UInt32: UISwitch] = [:]
    /// When the user last flipped each switch, so Rust's older value never flips it back.
    private var userChange: [UInt32: CFTimeInterval] = [:]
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
        // egui reports the same switches every frame; only real changes touch the views.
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
        // Hidden, not destroyed: coming back to a tab reuses the switch (see GlassButtons).
        for id in stale {
            views[id]?.center = LiquidGlass.parkedCenter
        }
        if views.count > 48 {
            for id in stale {
                views[id]?.removeFromSuperview()
                views[id] = nil
                userChange[id] = nil
            }
        }
        let now = CACurrentMediaTime()
        for spec in specs {
            let view: UISwitch
            if let existing = views[spec.id] {
                view = existing
            } else {
                view = makeSwitch(id: spec.id)
                views[spec.id] = view
            }
            if view.superview !== host {
                host.addSubview(view)
            }
            if view.alpha != spec.alpha {
                view.alpha = spec.alpha
            }
            // A touch in progress owns the switch; never move or restyle it under the finger.
            if view.isTracking {
                continue
            }
            let style: UIUserInterfaceStyle = dark ? .dark : .light
            if view.overrideUserInterfaceStyle != style {
                view.overrideUserInterfaceStyle = style
            }
            let recentlyFlipped = (userChange[spec.id]).map { now - $0 < 0.6 } ?? false
            if view.isOn != spec.on, !recentlyFlipped {
                view.setOn(spec.on, animated: true)
            }
            // The switch keeps its own size, right-aligned and centred in the slot. bounds and
            // center (not frame) so the thumb's press transform never skews placement.
            let size = view.bounds.size
            let center = CGPoint(
                x: spec.frame.maxX - size.width / 2,
                y: spec.frame.midY
            )
            if view.center != center {
                view.center = center
            }
            if view.isUserInteractionEnabled == spec.behind {
                view.isUserInteractionEnabled = !spec.behind
            }
            BehindClip.apply(to: view, behind: spec.behind, host: host)
        }
    }

    /// Switches built ahead of time while the app is idle, so the first visit to a page full of
    /// them (Settings) does not spend its first frames constructing UIKit views.
    private var spare: [UISwitch] = []

    func prepareSpares(_ count: Int) {
        while spare.count < count {
            let control = UISwitch()
            control.sizeToFit()
            spare.append(control)
        }
    }

    private func makeSwitch(id: UInt32) -> UISwitch {
        let control = spare.popLast() ?? {
            let fresh = UISwitch()
            fresh.sizeToFit()
            return fresh
        }()
        control.addAction(
            UIAction { [weak self, weak control] _ in
                guard let control else { return }
                self?.userChange[id] = CACurrentMediaTime()
                npgo_ios_on_glass_switch(id, control.isOn ? 1 : 0)
            },
            for: .valueChanged
        )
        return control
    }
}
