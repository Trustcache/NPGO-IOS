import Foundation
#if canImport(AppIntents)
import AppIntents
import SwiftUI

// MARK: - Action Button: scan attendance, show the student barcode
//
// "Scan Attendance" and "Show Student Barcode" show up in the Shortcuts app and can be chosen
// for the iPhone's Action Button (Settings > Action Button > Shortcut; it runs one at a time).
// Pressing the button opens NP Stop! straight on the QR scanner, or on the student barcode: the same
// kind of request the widgets' Scan buttons make (`com.apprewrite.npgo://scan` and
// `com.apprewrite.npgo://barcode`), which the app acts on as soon as it is signed in and on
// screen. It works from a closed app and from the Lock Screen (the app asks to unlock first).

@available(iOS 16.0, *)
struct ScanAttendanceIntent: AppIntent {
    static let title: LocalizedStringResource = "Scan Attendance"
    static let description = IntentDescription("Opens NP Stop! on the QR scanner to take attendance.")
    static let openAppWhenRun: Bool = true

    @MainActor
    func perform() async throws -> some IntentResult {
        npgo_ios_on_open_url("com.apprewrite.npgo://scan")
        return .result()
    }
}

@available(iOS 16.0, *)
struct ShowBarcodeIntent: AppIntent {
    static let title: LocalizedStringResource = "Show Student Barcode"
    static let description = IntentDescription("Opens NP Stop! on your student barcode, ready to scan.")
    static let openAppWhenRun: Bool = true

    @MainActor
    func perform() async throws -> some IntentResult {
        npgo_ios_on_open_url("com.apprewrite.npgo://barcode")
        return .result()
    }
}

// MARK: - Siri: ask for the next class and what is due, open Deadlines and the GPA calculator
//
// "What is my next class in NP Stop!" and "What is due in NP Stop!" answer out loud without
// opening the app: they read the same shared file the widgets use (`widget.json`, written by
// the app, see widget_snapshot.rs). The two "Open" shortcuts bring the app up on a page.

@available(iOS 16.0, *)
struct NextClassIntent: AppIntent {
    static let title: LocalizedStringResource = "Next Class"
    static let description = IntentDescription("Tells you your next class, when it starts and where it is.")
    static let openAppWhenRun: Bool = false

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog & ShowsSnippetView {
        let now = Date()
        let answer = SiriAnswers.nextClass(after: now)
        return .result(dialog: "\(answer)", view: NextClassCard(now: now, message: answer))
    }
}

/// The card shown with the answer (Siri, iPhone search and the Shortcuts app).
@available(iOS 16.0, *)
struct NextClassCard: View {
    let now: Date
    let message: String

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let found = SiriAnswers.currentOrNext(after: now) {
                Text(found.running ? "NOW" : (found.lesson.test ? "NEXT TEST" : "NEXT CLASS"))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                Text(found.lesson.name).font(.headline)
                Text(SiriAnswers.details(found.lesson)).font(.subheadline)
            } else {
                Text(message).font(.subheadline)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding()
    }
}

@available(iOS 16.0, *)
struct NextDeadlineIntent: AppIntent {
    static let title: LocalizedStringResource = "What Is Due"
    static let description = IntentDescription("Tells you your next Brightspace deadlines.")
    static let openAppWhenRun: Bool = false

    func perform() async throws -> some IntentResult & ProvidesDialog {
        let answer = SiriAnswers.nextDeadlines(after: Date())
        return .result(dialog: "\(answer)")
    }
}

@available(iOS 16.0, *)
struct OpenDeadlinesIntent: AppIntent {
    static let title: LocalizedStringResource = "Open Deadlines"
    static let description = IntentDescription("Opens the Deadlines tab of the timetable in NP Stop!.")
    static let openAppWhenRun: Bool = true

    @MainActor
    func perform() async throws -> some IntentResult {
        npgo_ios_on_open_url("com.apprewrite.npgo://deadlines")
        return .result()
    }
}

@available(iOS 16.0, *)
struct OpenGPACalculatorIntent: AppIntent {
    static let title: LocalizedStringResource = "Open GPA Calculator"
    static let description = IntentDescription("Opens the GPA calculator in NP Stop!.")
    static let openAppWhenRun: Bool = true

    @MainActor
    func perform() async throws -> some IntentResult {
        npgo_ios_on_open_url("com.apprewrite.npgo://gpa")
        return .result()
    }
}

/// The spoken answers, worked out from the shared snapshot file.
enum SiriAnswers {
    private static let calendar = Calendar(identifier: .gregorian)

    private static func formatter(_ format: String) -> DateFormatter {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.calendar = calendar
        formatter.timeZone = .current
        formatter.dateFormat = format
        return formatter
    }

    private static func snapshot() -> [String: Any]? {
        guard let url = NPGoShared.fileURL, let data = try? Data(contentsOf: url) else { return nil }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }

    /// "2:30 PM".
    private static func spokenTime(_ date: Date) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale.current
        formatter.timeZone = .current
        formatter.timeStyle = .short
        formatter.dateStyle = .none
        return formatter.string(from: date)
    }

    /// "today", "tomorrow" or "on Wednesday 23 December".
    private static func spokenDay(_ date: Date, now: Date) -> String {
        if calendar.isDate(date, inSameDayAs: now) { return "today" }
        if let tomorrow = calendar.date(byAdding: .day, value: 1, to: now),
           calendar.isDate(date, inSameDayAs: tomorrow) {
            return "tomorrow"
        }
        let formatter = DateFormatter()
        formatter.locale = Locale.current
        formatter.timeZone = .current
        formatter.dateFormat = "EEEE d MMMM"
        return "on " + formatter.string(from: date)
    }

    private static let notReady = "Open NP Stop! once so it can share your timetable with Siri."

    struct Lesson {
        let start: Date
        let end: Date
        let name: String
        let place: String
        let test: Bool
    }

    /// The class on now, else the next one to start.
    static func currentOrNext(in snapshot: [String: Any], after now: Date) -> (lesson: Lesson, running: Bool)? {
        let stamp = formatter("yyyy-MM-dd HH:mm")
        var lessons: [Lesson] = []
        for row in (snapshot["classes"] as? [[String: Any]]) ?? [] {
            guard let day = row["d"] as? String,
                  let from = row["s"] as? String,
                  let to = row["e"] as? String,
                  let start = stamp.date(from: day + " " + from),
                  let end = stamp.date(from: day + " " + to)
            else { continue }
            lessons.append(Lesson(
                start: start,
                end: end,
                name: (row["n"] as? String) ?? "",
                place: (row["l"] as? String) ?? "",
                test: (row["t"] as? Int) == 1
            ))
        }
        lessons.sort { $0.start < $1.start }
        if let current = lessons.first(where: { $0.start <= now && now < $0.end }) {
            return (current, true)
        }
        return lessons.first(where: { $0.start > now }).map { (lesson: $0, running: false) }
    }

    static func currentOrNext(after now: Date) -> (lesson: Lesson, running: Bool)? {
        guard let snapshot = snapshot(), (snapshot["signed_in"] as? Bool) != false else { return nil }
        return currentOrNext(in: snapshot, after: now)
    }

    /// "Monday 4 January, 10:00 AM – 12:00 PM · 53-01-01". The full date, not "tomorrow": the
    /// search index keeps this text past midnight.
    static func details(_ lesson: Lesson) -> String {
        let day = DateFormatter()
        day.locale = Locale.current
        day.timeZone = .current
        day.dateFormat = "EEEE d MMMM"
        var line = "\(day.string(from: lesson.start)), \(spokenTime(lesson.start)) – \(spokenTime(lesson.end))"
        if !lesson.place.isEmpty { line += " · \(lesson.place)" }
        return line
    }

    static func nextClass(after now: Date) -> String {
        guard let snapshot = snapshot() else { return notReady }
        if (snapshot["signed_in"] as? Bool) == false { return "Sign in to NP Stop! first." }
        guard let found = currentOrNext(in: snapshot, after: now) else {
            return "You have no more classes in the days ahead."
        }
        let lesson = found.lesson
        if found.running {
            var line = "You are in \(lesson.name) now, until \(spokenTime(lesson.end))"
            if !lesson.place.isEmpty { line += ", at \(lesson.place)" }
            return line + "."
        }
        let noun = lesson.test ? "test" : "class"
        var line = "Your next \(noun) is \(lesson.name), \(spokenDay(lesson.start, now: now)) at \(spokenTime(lesson.start))"
        if !lesson.place.isEmpty { line += ", in \(lesson.place)" }
        return line + "."
    }

    static func nextDeadlines(after now: Date) -> String {
        guard let snapshot = snapshot() else { return notReady }
        if (snapshot["signed_in"] as? Bool) == false { return "Sign in to NP Stop! first." }
        let rows = (snapshot["deadlines"] as? [[String: Any]]) ?? []
        if rows.isEmpty {
            return "Nothing is due in the days ahead, or your Brightspace link is not set in NP Stop! settings."
        }
        let dayFormat = formatter("yyyy-MM-dd")
        var parts: [String] = []
        for row in rows {
            guard let day = row["d"] as? String, let date = dayFormat.date(from: day) else { continue }
            let title = (row["n"] as? String) ?? ""
            let phase = ((row["p"] as? String) ?? "").lowercased()
            let time = (row["t"] as? String) ?? ""
            let verb = phase.isEmpty ? "is due" : phase
            var part = "\(title) \(verb) \(spokenDay(date, now: now))"
            if !time.isEmpty { part += " at \(time)" }
            parts.append(part)
            if parts.count == 3 { break }
        }
        if parts.isEmpty { return "Nothing is due in the days ahead." }
        return parts.joined(separator: ". ") + "."
    }
}

@available(iOS 16.0, *)
struct NPGoShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: NextClassIntent(),
            phrases: [
                "What is my next class in \(.applicationName)",
                "What's my next class in \(.applicationName)",
                "When is my next class in \(.applicationName)",
                "Next class in \(.applicationName)",
            ],
            shortTitle: "Next Class",
            systemImageName: "calendar"
        )
        AppShortcut(
            intent: NextDeadlineIntent(),
            phrases: [
                "What is due in \(.applicationName)",
                "My deadlines in \(.applicationName)",
            ],
            shortTitle: "What Is Due",
            systemImageName: "checklist"
        )
        AppShortcut(
            intent: OpenDeadlinesIntent(),
            phrases: [
                "Open deadlines in \(.applicationName)",
            ],
            shortTitle: "Open Deadlines",
            systemImageName: "list.bullet.clipboard"
        )
        AppShortcut(
            intent: OpenGPACalculatorIntent(),
            phrases: [
                "Open the GPA calculator in \(.applicationName)",
                "GPA calculator in \(.applicationName)",
            ],
            shortTitle: "GPA Calculator",
            systemImageName: "plusminus.circle"
        )
        AppShortcut(
            intent: ScanAttendanceIntent(),
            phrases: [
                "Scan attendance in \(.applicationName)",
                "Take attendance with \(.applicationName)",
            ],
            shortTitle: "Scan Attendance",
            systemImageName: "qrcode.viewfinder"
        )
        AppShortcut(
            intent: ShowBarcodeIntent(),
            phrases: [
                "Show my student barcode in \(.applicationName)",
                "Show barcode with \(.applicationName)",
            ],
            shortTitle: "Show Student Barcode",
            systemImageName: "barcode"
        )
    }
}
#endif

/// Has iOS read the app's Siri shortcuts again. Without this an install over an older version
/// can go on listing only the shortcuts that version had.
@_cdecl("npgo_shortcuts_refresh")
public func npgo_shortcuts_refresh() {
    #if canImport(AppIntents)
    if #available(iOS 16.0, *) {
        NPGoShortcuts.updateAppShortcutParameters()
    }
    #endif
}
