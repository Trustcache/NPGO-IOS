import Foundation
#if canImport(AppIntents)
import AppIntents

// MARK: - Action Button: scan attendance
//
// "Scan Attendance" shows up in the Shortcuts app and can be chosen for the iPhone's Action
// Button (Settings > Action Button > Shortcut). Pressing the button opens NPGo straight on the
// QR scanner: the same request the widgets' Scan buttons make (`com.apprewrite.npgo://scan`),
// which the app turns into the scanner as soon as it is signed in and on screen. It works from
// a closed app and from the Lock Screen (the app asks to unlock first).

@available(iOS 16.0, *)
struct ScanAttendanceIntent: AppIntent {
    static let title: LocalizedStringResource = "Scan Attendance"
    static let description = IntentDescription("Opens NPGo on the QR scanner to take attendance.")
    static let openAppWhenRun: Bool = true

    @MainActor
    func perform() async throws -> some IntentResult {
        npgo_ios_on_open_url("com.apprewrite.npgo://scan")
        return .result()
    }
}

@available(iOS 16.0, *)
struct NPGoShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: ScanAttendanceIntent(),
            phrases: [
                "Scan attendance in \(.applicationName)",
                "Take attendance with \(.applicationName)",
            ],
            shortTitle: "Scan Attendance",
            systemImageName: "qrcode.viewfinder"
        )
    }
}
#endif
