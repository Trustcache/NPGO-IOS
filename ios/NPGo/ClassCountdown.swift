import Foundation
#if canImport(ActivityKit)
import ActivityKit
#endif

// MARK: - The countdown before a class (Live Activity)
//
// Rust decides when there is a countdown: the 4 minutes 59 seconds after a class starts, the
// time there is to scan in, for a class that has not been checked into. It sends the class as JSON (or an empty string for none) and this file
// starts, updates or ends the Live Activity to match. The widget extension draws it, counting
// down to the second by itself (`Text(timerInterval:)`), so nothing needs to be sent every
// second.
//
// iOS only lets an app START a Live Activity while it is on screen, so the countdown appears
// when the app is open as the class starts (or opened during the 4:59). Once started it keeps
// counting on the Lock Screen and in the Dynamic Island with the app in the background.

@_cdecl("npgo_ios_class_countdown")
public func npgo_ios_class_countdown(_ json: UnsafePointer<CChar>?) {
    let text = json.map { String(cString: $0) } ?? ""
    DispatchQueue.main.async {
        #if canImport(ActivityKit)
        if #available(iOS 16.2, *) {
            ClassCountdown.shared.apply(json: text)
        }
        #endif
    }
}

#if canImport(ActivityKit)
@available(iOS 16.2, *)
final class ClassCountdown {
    static let shared = ClassCountdown()

    private struct Wanted {
        let key: String
        let state: NPGoClassAttributes.ContentState

        init?(json: String) {
            guard let data = json.data(using: .utf8),
                  let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let key = object["key"] as? String,
                  let deadline = (object["deadline"] as? NSNumber)?.doubleValue
            else { return nil }
            self.key = key
            state = NPGoClassAttributes.ContentState(
                subject: object["subject"] as? String ?? "",
                location: object["location"] as? String ?? "",
                deadline: Date(timeIntervalSince1970: deadline)
            )
        }
    }

    func apply(json: String) {
        guard let wanted = Wanted(json: json) else {
            endAll()
            return
        }
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        let running = Activity<NPGoClassAttributes>.activities
        // Anything for another class (or an earlier day) is over.
        for activity in running where activity.attributes.key != wanted.key {
            end(activity)
        }
        let content = ActivityContent(state: wanted.state, staleDate: wanted.state.deadline)
        if let existing = running.first(where: { $0.attributes.key == wanted.key }) {
            if existing.content.state != wanted.state {
                Task { await existing.update(content) }
            }
            return
        }
        do {
            _ = try Activity<NPGoClassAttributes>.request(
                attributes: NPGoClassAttributes(key: wanted.key),
                content: content,
                pushType: nil
            )
        } catch {
            // Not allowed right now (the app is not on screen, or the user turned Live
            // Activities off): the next look, a second later, tries again.
        }
    }

    private func endAll() {
        for activity in Activity<NPGoClassAttributes>.activities {
            end(activity)
        }
    }

    private func end(_ activity: Activity<NPGoClassAttributes>) {
        Task { await activity.end(nil, dismissalPolicy: .immediate) }
    }
}
#endif
