import Foundation

/// What the app and its widgets share: the folder both can read, and the link a widget's
/// Scan button opens.
///
/// A sideloading tool signs the app with its own team, which renames the app group
/// ("group.<team>.<name>"), so the real group is looked up rather than assumed: first the
/// names the tool recorded in Info.plist (`ALTAppGroups`), then the original one.
enum NPGoShared {
    static let defaultGroup = "group.com.apprewrite.npgo"
    static let fileName = "widget.json"
    /// Opens the attendance scanner in the app.
    static let scanURL = URL(string: "com.apprewrite.npgo://scan")!

    private static func groups(in bundle: Bundle?) -> [String] {
        (bundle?.object(forInfoDictionaryKey: "ALTAppGroups") as? [String]) ?? []
    }

    static var candidateGroups: [String] {
        var ids = groups(in: Bundle.main)
        // A widget lives in <app>/PlugIns/<widget>.appex: the app's own Info.plist is two folders up.
        let host = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
        if host.pathExtension == "app" {
            ids += groups(in: Bundle(url: host))
        }
        ids.append(defaultGroup)
        var seen = Set<String>()
        return ids.filter { seen.insert($0).inserted }
    }

    /// The shared folder, or nil when this build was not given an app group.
    static var containerURL: URL? {
        for id in candidateGroups {
            if let url = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: id) {
                return url
            }
        }
        return nil
    }

    static var fileURL: URL? {
        containerURL?.appendingPathComponent(fileName)
    }
}
