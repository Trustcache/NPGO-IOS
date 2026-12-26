import CoreSpotlight
import Foundation
import UniformTypeIdentifiers

/// What iPhone search finds in the app: the modules, and the next class. Built from the same
/// JSON the widgets get (widget_snapshot.rs). Tapping a result hands its identifier, one of
/// the app's own links, back to the app (see main.m).
///
/// Nothing is sent to the index unless what it would hold has changed.
enum SpotlightIndex {
    private static let queue = DispatchQueue(label: "com.apprewrite.npgo.spotlight", qos: .utility)
    private static let signatureKey = "spotlight.signature"
    /// The module list outlives the launch: the app only has it again once Modules is opened.
    private static let modulesKey = "spotlight.modules"
    private static let ownerKey = "spotlight.modules.owner"
    /// The last snapshot seen, so the next class can be worked out again later. Queue only.
    private static var snapshot: [String: Any]?

    static func update(json: String) {
        queue.async {
            guard let root = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any] else { return }
            snapshot = root
            apply()
        }
    }

    /// The next class moves on with the clock even when the data does not.
    static func refresh() {
        queue.async { apply() }
    }

    private static func apply() {
        guard let root = snapshot else { return }
        let defaults = UserDefaults.standard
        var items: [CSSearchableItem] = []
        var signature: [String] = []
        if (root["signed_in"] as? Bool) == true {
            var modules = (root["modules"] as? [[String: String]]) ?? []
            let who = (root["who"] as? String) ?? ""
            if !modules.isEmpty {
                defaults.set(modules, forKey: modulesKey)
                defaults.set(who, forKey: ownerKey)
            } else if defaults.string(forKey: ownerKey) == who {
                modules = (defaults.array(forKey: modulesKey) as? [[String: String]]) ?? []
            }
            for module in modules {
                guard let id = module["i"], !id.isEmpty, let name = module["n"] else { continue }
                let code = module["c"] ?? ""
                let attributes = CSSearchableItemAttributeSet(contentType: UTType.item)
                attributes.title = code.isEmpty ? name : "\(name) · \(code)"
                attributes.contentDescription = "Module attendance"
                attributes.keywords = [code, name, "module"].filter { !$0.isEmpty }
                let item = CSSearchableItem(
                    uniqueIdentifier: "com.apprewrite.npgo://module/\(id)",
                    domainIdentifier: "modules", attributeSet: attributes
                )
                item.expirationDate = .distantFuture
                items.append(item)
                signature.append("m|\(id)|\(code)|\(name)")
            }
            let now = Date()
            if let found = SiriAnswers.currentOrNext(in: root, after: now) {
                let lesson = found.lesson
                let running = found.running
                let attributes = CSSearchableItemAttributeSet(contentType: UTType.item)
                let heading = running ? "Now" : (lesson.test ? "Next test" : "Next class")
                attributes.title = "\(heading): \(lesson.name)"
                attributes.contentDescription = SiriAnswers.details(lesson)
                attributes.keywords = [
                    "next class", "my next class", "what's my next class", "whats my next class",
                    "timetable", lesson.name,
                ]
                let item = CSSearchableItem(
                    uniqueIdentifier: "com.apprewrite.npgo://nextclass",
                    domainIdentifier: "next", attributeSet: attributes
                )
                // Gone by itself once it would be wrong, even if the app is not opened.
                item.expirationDate = running ? lesson.end : lesson.start
                items.append(item)
                signature.append("n|\(attributes.title ?? "")|\(attributes.contentDescription ?? "")")
            }
        } else {
            // Signed out: the next account must not inherit these.
            defaults.removeObject(forKey: modulesKey)
        }
        let joined = signature.joined(separator: "\n")
        if defaults.string(forKey: signatureKey) == joined { return }
        let index = CSSearchableIndex.default()
        index.deleteAllSearchableItems { error in
            guard error == nil else { return }
            if items.isEmpty {
                defaults.set(joined, forKey: signatureKey)
                return
            }
            index.indexSearchableItems(items) { error in
                if error == nil { defaults.set(joined, forKey: signatureKey) }
            }
        }
    }
}

/// Called when the app leaves the screen (main.m).
@_cdecl("npgo_spotlight_refresh")
public func npgo_spotlight_refresh() {
    SpotlightIndex.refresh()
}
