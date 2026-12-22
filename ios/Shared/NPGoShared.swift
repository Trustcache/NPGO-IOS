import Foundation

/// What the app and its widgets share: the folder both can read, and the link a widget's
/// Scan button opens.
///
/// A sideloading tool signs the app with its own team, which renames the app group
/// ("group.<team>.<name>"), so the real group is looked up rather than assumed: first the
/// names the tool recorded in Info.plist (`ALTAppGroups`), then the original one.
enum NPGoShared {
    static let defaultGroup = "group.com.naptime.npstop"
    static let fileName = "widget.json"
    /// Opens the attendance scanner in the app.
    static let scanURL = URL(string: "com.apprewrite.npgo://scan")!
    /// Opens the Deadlines tab in the app.
    static let deadlinesURL = URL(string: "com.apprewrite.npgo://deadlines")!

    private static func groups(in bundle: Bundle?) -> [String] {
        (bundle?.object(forInfoDictionaryKey: "ALTAppGroups") as? [String]) ?? []
    }

    /// The groups the signing profile embedded in a bundle allows. Whoever re-signed the app,
    /// the profile says which group names this copy was really given.
    private static func provisionedGroups(in bundle: Bundle?) -> [String] {
        guard let url = bundle?.url(forResource: "embedded", withExtension: "mobileprovision"),
              let data = try? Data(contentsOf: url),
              let start = data.range(of: Data("<?xml".utf8)),
              let end = data.range(of: Data("</plist>".utf8)),
              start.lowerBound < end.upperBound,
              let object = try? PropertyListSerialization.propertyList(
                  from: data.subdata(in: start.lowerBound..<end.upperBound), options: [], format: nil
              ) as? [String: Any],
              let entitlements = object["Entitlements"] as? [String: Any],
              let groups = entitlements["com.apple.security.application-groups"] as? [String]
        else { return [] }
        // Ours first, so the app and the widget (each reading its own profile) agree.
        return groups.filter { !$0.contains("*") }.sorted { lhs, rhs in
            let left = lhs.lowercased().contains("npgo") ? 0 : 1
            let right = rhs.lowercased().contains("npgo") ? 0 : 1
            return left != right ? left < right : lhs < rhs
        }
    }

    static var candidateGroups: [String] {
        var ids = groups(in: Bundle.main) + provisionedGroups(in: Bundle.main)
        // A widget lives in <app>/PlugIns/<widget>.appex: the app's own Info.plist is two folders up.
        let host = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
        if host.pathExtension == "app" {
            ids += groups(in: Bundle(url: host)) + provisionedGroups(in: Bundle(url: host))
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

    /// Why there is no data, in a few words, for a widget to show.
    static var problem: String {
        guard let folder = containerURL else { return "No app group" }
        let file = folder.appendingPathComponent(fileName)
        return FileManager.default.fileExists(atPath: file.path) ? "Data unreadable" : "Open NPGo to sync"
    }
}
