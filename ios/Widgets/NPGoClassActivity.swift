import ActivityKit
import SwiftUI
import WidgetKit

// MARK: - The countdown before a class
//
// Shown on the Lock Screen and in the Dynamic Island from the moment a class starts, for the
// 4 minutes 59 seconds there are to scan in, while the class has not been checked into. The time
// counts down to the second by itself; the Scan button opens the attendance scanner in the app.

/// The countdown's colour: white, as bright as the background allows, everywhere it is shown
/// (Lock Screen, Dynamic Island).
private let countdownColor = Color.white

private struct ClassCountdownText: View {
    let deadline: Date
    let stale: Bool

    var body: some View {
        if stale || deadline <= Date() {
            Text("Closed")
        } else {
            // The range must run forwards: `min` keeps it valid whatever the clock says.
            Text(timerInterval: min(Date.now, deadline)...deadline, countsDown: true, showsHours: false)
                .monospacedDigit()
        }
    }
}

private struct ClassLockScreenView: View {
    let state: NPGoClassAttributes.ContentState
    let stale: Bool

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(stale ? "Attendance closed" : "Scan attendance in")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.white.opacity(0.8))
                ClassCountdownText(deadline: state.deadline, stale: stale)
                    .font(.system(size: 56, weight: .heavy, design: .rounded))
                    .foregroundStyle(countdownColor)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                Text(state.subject)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.white)
                    .lineLimit(1)
                if !state.location.isEmpty {
                    Text(state.location)
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.65))
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 8)
            Link(destination: NPGoShared.scanURL) {
                VStack(spacing: 4) {
                    Image(systemName: "qrcode.viewfinder")
                        .font(.system(size: 26, weight: .semibold))
                    Text("Scan")
                        .font(.caption.weight(.semibold))
                }
                .foregroundStyle(.white)
                .frame(width: 64, height: 64)
                .background(.white.opacity(0.16), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            }
        }
        .padding(16)
    }
}

struct NPGoClassLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: NPGoClassAttributes.self) { context in
            ClassLockScreenView(state: context.state, stale: context.isStale)
                .activityBackgroundTint(Color(red: 0.10, green: 0.08, blue: 0.20))
                .activitySystemActionForegroundColor(.white)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(context.state.subject)
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                        if !context.state.location.isEmpty {
                            Text(context.state.location)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }
                DynamicIslandExpandedRegion(.trailing) {
                    ClassCountdownText(deadline: context.state.deadline, stale: context.isStale)
                        .font(.system(size: 38, weight: .heavy, design: .rounded))
                        .foregroundStyle(countdownColor)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .frame(maxWidth: 120, alignment: .trailing)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    Link(destination: NPGoShared.scanURL) {
                        Label("Scan attendance", systemImage: "qrcode.viewfinder")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 8)
                            .background(.white.opacity(0.16), in: Capsule())
                    }
                }
            } compactLeading: {
                Image(systemName: "graduationcap.fill")
            } compactTrailing: {
                ClassCountdownText(deadline: context.state.deadline, stale: context.isStale)
                    .font(.system(size: 15, weight: .bold, design: .rounded))
                    .foregroundStyle(countdownColor)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                    .frame(width: 50)
            } minimal: {
                Image(systemName: "graduationcap.fill")
            }
        }
    }
}
