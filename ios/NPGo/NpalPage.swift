import UIKit

// Helpers for reading NPal Student (the school's portal) from the CCA Points page.

/// How the app's web view introduces itself to NPal: as Safari on this iPhone.
func npalUserAgent() -> String {
    let parts = UIDevice.current.systemVersion.split(separator: ".").compactMap { Int($0) }
    let major = parts.first ?? 18
    let minor = parts.count > 1 ? parts[1] : 0
    let reported = major >= 26 ? "18_6" : "\(major)_\(minor)"
    return "Mozilla/5.0 (iPhone; CPU iPhone OS \(reported) like Mac OS X) AppleWebKit/605.1.15 "
        + "(KHTML, like Gecko) Version/\(major).\(minor) Mobile/15E148 Safari/604.1"
}
