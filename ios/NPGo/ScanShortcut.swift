import Foundation
#if canImport(AppIntents)
import AppIntents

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
