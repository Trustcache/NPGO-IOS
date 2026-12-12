import UIKit

// MARK: - Glass refraction strength
//
// Settings → Appearance → Refraction (0–100 %) decides how strongly the glass bubble bends
// what is under it: how far it pops out of its track, how much it magnifies the page behind
// it, and how much the item under it grows. Rust sends the value through
// `npgo_ios_set_glass_refraction` whenever it changes.

enum GlassRefraction {
    /// 0.0 ... 1.0
    private(set) static var strength: CGFloat = 0.7

    static func set(percent: Int) {
        strength = CGFloat(min(max(percent, 0), 100)) / 100
    }

    /// How much larger the page looks through the popped lens (1.0 = no magnification).
    static var magnification: CGFloat { 1 + 1.0 * strength }

    /// Multiplier for how far the popped lens grows beyond its resting size.
    static var growth: CGFloat { 0.6 + 1.1 * strength }

    /// Scale of the item under the popped lens.
    static var itemScale: CGFloat { 1.04 + 0.18 * strength }

    /// How far a glass button blooms while it is pressed.
    static var bloomScale: CGFloat { 1.10 + 0.32 * strength }
}

@_cdecl("npgo_ios_set_glass_refraction")
public func npgo_ios_set_glass_refraction(_ percent: Int32) {
    let apply = { GlassRefraction.set(percent: Int(percent)) }
    if Thread.isMainThread {
        apply()
    } else {
        DispatchQueue.main.async(execute: apply)
    }
}

// MARK: - Magnifier

/// A capsule showing a magnified copy of what is under a glass lens. The picture is taken ONCE
/// when the lens pops out (one cheap snapshot of the strip under the bar), then only moved
/// while the lens travels, so dragging stays smooth even at full refraction. It sits just under
/// the glass lens, so the glass bends a page that is already enlarged.
final class GlassMagnifier: UIView {
    private var picture: UIView?
    private var captureOrigin = CGPoint.zero
    private var scale: CGFloat = 1

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        isHidden = true
        alpha = 0
        clipsToBounds = true
        backgroundColor = .clear
        layer.cornerCurve = .continuous
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        layer.cornerRadius = bounds.height / 2
    }

    var hasPicture: Bool { picture != nil }

    /// Snapshot the strip of `host` around `track`, with `hiding` left out of the picture.
    /// Returns false when no picture could be taken.
    func load(host: UIView, track: UIView, hiding: [UIView], magnification: CGFloat) -> Bool {
        clear()
        guard magnification > 1.01 else { return false }
        let trackRect = track.convert(track.bounds, to: host)
        let rect = trackRect.insetBy(dx: -18, dy: -34).intersection(host.bounds)
        guard rect.width > 1, rect.height > 1 else { return false }
        let previous = hiding.map { $0.isHidden }
        for view in hiding {
            view.isHidden = true
        }
        let fresh = host.resizableSnapshotView(
            from: rect,
            afterScreenUpdates: true,
            withCapInsets: .zero
        )
        for (view, wasHidden) in zip(hiding, previous) {
            view.isHidden = wasHidden
        }
        guard let fresh else { return false }
        fresh.isUserInteractionEnabled = false
        fresh.bounds = CGRect(
            origin: .zero,
            size: CGSize(width: rect.width * magnification, height: rect.height * magnification)
        )
        addSubview(fresh)
        picture = fresh
        scale = magnification
        captureOrigin = host.convert(rect.origin, to: track)
        return true
    }

    /// Show the part of the picture that lies under `center` (the lens centre, in the track's
    /// coordinates), enlarged around that point.
    func place(lensCenter center: CGPoint) {
        guard let picture else { return }
        let focus = CGPoint(
            x: (center.x - captureOrigin.x) * scale,
            y: (center.y - captureOrigin.y) * scale
        )
        let size = picture.bounds.size
        picture.frame = CGRect(
            x: bounds.midX - focus.x,
            y: bounds.midY - focus.y,
            width: size.width,
            height: size.height
        )
    }

    func clear() {
        picture?.removeFromSuperview()
        picture = nil
    }
}

// MARK: - Rainbow rim and glow

/// The rainbow fringe of the popped lens: a slowly turning spectrum seen only along the lens
/// edge, like the colour split at the rim of a real glass bubble.
final class GlassRimView: UIView {
    private let spectrum = CAGradientLayer()
    private let ring = CAShapeLayer()

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        isHidden = true
        alpha = 0
        backgroundColor = .clear
        spectrum.type = .conic
        spectrum.startPoint = CGPoint(x: 0.5, y: 0.5)
        spectrum.endPoint = CGPoint(x: 0.5, y: 0)
        spectrum.colors = [
            UIColor.systemRed, UIColor.systemOrange, UIColor.systemYellow, UIColor.systemGreen,
            UIColor.systemCyan, UIColor.systemBlue, UIColor.systemPurple, UIColor.systemPink,
            UIColor.systemRed,
        ].map { $0.withAlphaComponent(0.95).cgColor }
        layer.addSublayer(spectrum)
        ring.fillRule = .evenOdd
        layer.mask = ring
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let side = max(bounds.width, bounds.height) * 1.6
        spectrum.bounds = CGRect(x: 0, y: 0, width: side, height: side)
        spectrum.position = CGPoint(x: bounds.midX, y: bounds.midY)
        ring.frame = bounds
        let width = 1.4 + 2.2 * GlassRefraction.strength
        let outer = UIBezierPath(roundedRect: bounds, cornerRadius: bounds.height / 2)
        let inner = UIBezierPath(
            roundedRect: bounds.insetBy(dx: width, dy: width),
            cornerRadius: max(0, bounds.height / 2 - width)
        )
        outer.append(inner)
        ring.path = outer.cgPath
    }

    func startTurning() {
        guard spectrum.animation(forKey: "turn") == nil else { return }
        let turn = CABasicAnimation(keyPath: "transform.rotation.z")
        turn.fromValue = 0
        turn.toValue = Double.pi * 2
        turn.duration = 5
        turn.repeatCount = .infinity
        spectrum.add(turn, forKey: "turn")
    }

    func stopTurning() {
        spectrum.removeAnimation(forKey: "turn")
    }
}

/// A soft two-colour glow behind the lens (cyan one side, magenta the other).
final class GlassGlowView: UIView {
    private let magenta = CALayer()

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        isHidden = true
        alpha = 0
        backgroundColor = .clear
        for glow in [layer, magenta] {
            glow.backgroundColor = UIColor.black.withAlphaComponent(0.01).cgColor
            glow.shadowRadius = 12
            glow.shadowOpacity = 0
        }
        layer.shadowColor = UIColor.systemCyan.cgColor
        layer.shadowOffset = CGSize(width: 3, height: 4)
        magenta.shadowColor = UIColor.systemPink.cgColor
        magenta.shadowOffset = CGSize(width: -3, height: -4)
        layer.addSublayer(magenta)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let path = UIBezierPath(roundedRect: bounds, cornerRadius: bounds.height / 2).cgPath
        let opacity = Float(0.15 + 0.75 * GlassRefraction.strength)
        layer.cornerRadius = bounds.height / 2
        magenta.frame = bounds
        magenta.cornerRadius = bounds.height / 2
        for glow in [layer, magenta] {
            glow.shadowPath = path
            glow.shadowOpacity = opacity
        }
    }
}
