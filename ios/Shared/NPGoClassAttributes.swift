import Foundation
#if canImport(ActivityKit)
import ActivityKit

/// The Live Activity that counts down the time left to scan in for a class (Lock Screen and
/// Dynamic Island). The app
/// starts and ends it; the widget extension draws it. Both targets compile this file: the
/// system matches the two sides by this type's name and shape.
@available(iOS 16.1, *)
struct NPGoClassAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        var subject: String
        var location: String
        /// When the attendance window closes: the class start plus 4 minutes 59 seconds.
        var deadline: Date
    }

    /// Identifies the class (and its day).
    var key: String
}
#endif
