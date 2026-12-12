import UIKit

// MARK: - Liquid Glass helpers
//
// `UIGlassEffect` (iOS 26+) is looked up at runtime so the app still builds with an older
// Xcode and falls back to a system blur on older iOS versions.

enum LiquidGlass {
    /// A `UIGlassEffect`, or nil before iOS 26. `tint` colours the glass lightly.
    /// `interactive` asks the system glass to react to touches by itself (the iOS 26 press
    /// bounce and shimmer).
    static func makeEffect(tint: UIColor? = nil, interactive: Bool = false) -> UIVisualEffect? {
        guard let type = NSClassFromString("UIGlassEffect") as? NSObject.Type else {
            return nil
        }
        let object = type.init()
        if let tint, object.responds(to: NSSelectorFromString("setTintColor:")) {
            object.setValue(tint, forKey: "tintColor")
        }
        if interactive, object.responds(to: NSSelectorFromString("setInteractive:")) {
            object.setValue(true, forKey: "interactive")
        }
        return object as? UIVisualEffect
    }

    /// Give `view` a capsule outline (a circle when it is square) through iOS 26's corner
    /// configuration. Returns false when that API is unavailable, in which case the caller
    /// masks the view with a corner radius instead.
    static func applyNativeCapsule(to view: UIView) -> Bool {
        let setter = NSSelectorFromString("setCornerConfiguration:")
        let factory = NSSelectorFromString("capsuleConfiguration")
        guard view.responds(to: setter),
              let configClass = NSClassFromString("UICornerConfiguration"),
              (configClass as AnyObject).responds(to: factory),
              let config = (configClass as AnyObject).perform(factory)?.takeUnretainedValue()
        else {
            return false
        }
        view.setValue(config, forKey: "cornerConfiguration")
        return view.value(forKey: "cornerConfiguration") != nil
    }

    /// The view the native glass controls float over: the app's main (egui) view, or nil
    /// while a full-screen sheet such as sign-in or the scanner covers it.
    static func hostView() -> UIView? {
        guard let root = activeKeyWindow()?.rootViewController,
              root.presentedViewController == nil
        else {
            return nil
        }
        return root.view
    }
}
