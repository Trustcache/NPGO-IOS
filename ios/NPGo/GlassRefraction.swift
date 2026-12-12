import UIKit

// The native tab bar, segmented controls and switches use Apple's own glass, whose refraction
// is fixed by the system. The old "Refraction" setting is therefore kept only so existing
// settings files and the Rust bridge keep working; it no longer changes anything.

@_cdecl("npgo_ios_set_glass_refraction")
public func npgo_ios_set_glass_refraction(_ percent: Int32) {
    _ = percent
}
