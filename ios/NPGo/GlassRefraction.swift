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

/// A capsule showing a magnified live copy of the app underneath it. It sits just under the
/// popped glass lens, so the glass bends a page that is already enlarged: the bubble acts like
/// a real lens over the text.
final class GlassMagnifier: UIView {
    private var snapshot: UIView?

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
        snapshot?.frame = bounds
    }

    /// Replace the picture with `fresh` (nil keeps the previous one).
    func show(snapshot fresh: UIView?) {
        guard let fresh else { return }
        fresh.isUserInteractionEnabled = false
        fresh.frame = bounds
        addSubview(fresh)
        snapshot?.removeFromSuperview()
        snapshot = fresh
    }

    func clear() {
        snapshot?.removeFromSuperview()
        snapshot = nil
    }

    /// A snapshot of the part of `host` that this magnifier shows, enlarged to fill it.
    /// `center` is the lens centre in `host` coordinates. The `hiding` views are left out of
    /// the picture (the lens itself, so it does not see itself).
    static func capture(
        host: UIView,
        center: CGPoint,
        size: CGSize,
        magnification: CGFloat,
        hiding: [UIView]
    ) -> UIView? {
        guard size.width > 1, size.height > 1, magnification > 1.01 else { return nil }
        let region = CGSize(width: size.width / magnification, height: size.height / magnification)
        var rect = CGRect(
            x: center.x - region.width / 2,
            y: center.y - region.height / 2,
            width: region.width,
            height: region.height
        )
        // The snapshot API needs a region inside the view.
        rect.origin.x = min(max(rect.origin.x, 0), max(0, host.bounds.width - rect.width))
        rect.origin.y = min(max(rect.origin.y, 0), max(0, host.bounds.height - rect.height))
        let previous = hiding.map { $0.isHidden }
        for view in hiding {
            view.isHidden = true
        }
        let picture = host.resizableSnapshotView(
            from: rect,
            afterScreenUpdates: true,
            withCapInsets: .zero
        )
        for (view, wasHidden) in zip(hiding, previous) {
            view.isHidden = wasHidden
        }
        return picture
    }
}
