import SwiftUI
import WidgetKit

// MARK: - Data the app writes (see widget_snapshot.rs)

struct WClass: Decodable {
    let d: String
    let s: String
    let e: String
    let n: String
    let l: String
    let x: Int?
    let t: Int?
}

/// One Brightspace deadline (see `deadline_rows` in widget_snapshot.rs).
struct WDeadline: Decodable {
    let d: String
    let t: String
    let n: String
    let k: String
    let p: String
    /// Seconds since the epoch at which it drops off the list.
    let w: Double?
}

struct WSnapshot: Decodable {
    let v: Int?
    let deadlines: [WDeadline]?
    let today: String?
    let signed_in: Bool?
    let nickname: String?
    let hero: UInt32?
    let primary: UInt32?
    let danger: UInt32?
    let classes: [WClass]?
    let blue: [String]?
}

struct Lesson {
    let day: String
    let start: Date
    let end: Date
    let subject: String
    let location: String
    let expected: Bool
    let isTest: Bool
}

enum NPStore {
    private static let dayAndTime: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.timeZone = .current
        formatter.dateFormat = "yyyy-MM-dd HH:mm"
        return formatter
    }()

    static let dayKey: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.timeZone = .current
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }()

    static func load() -> WSnapshot? {
        guard let url = NPGoShared.fileURL, let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(WSnapshot.self, from: data)
    }

    static func lessons(_ snapshot: WSnapshot?) -> [Lesson] {
        var result: [Lesson] = []
        for row in snapshot?.classes ?? [] {
            guard let start = dayAndTime.date(from: "\(row.d) \(row.s)") else { continue }
            let end = dayAndTime.date(from: "\(row.d) \(row.e)") ?? start.addingTimeInterval(3600)
            result.append(Lesson(
                day: row.d, start: start, end: max(end, start), subject: row.n, location: row.l,
                expected: row.x == 1, isTest: row.t == 1
            ))
        }
        return result.sorted { $0.start < $1.start }
    }

    /// Made-up data for the widget gallery and the placeholder.
    static func sample(now: Date) -> (WSnapshot, [Lesson]) {
        let calendar = Calendar.current
        let start = calendar.date(bySettingHour: 9, minute: 0, second: 0, of: now.addingTimeInterval(86400)) ?? now
        let lessons = [
            Lesson(
                day: dayKey.string(from: start), start: start, end: start.addingTimeInterval(7200),
                subject: "DIGITAL FUNDAMENTALS", location: "BLK 5 # 05-01", expected: false, isTest: false
            ),
        ]
        let snapshot = WSnapshot(
            v: 1, deadlines: [
                WDeadline(d: dayKey.string(from: now), t: "11:59 PM", n: "Chapter 5 Quiz", k: "Quiz", p: "Closes", w: now.timeIntervalSince1970 + 86400),
                WDeadline(d: dayKey.string(from: now.addingTimeInterval(172800)), t: "5:00 PM", n: "Lab Report 2", k: "Assignment", p: "Due", w: now.timeIntervalSince1970 + 172800),
            ],
            today: dayKey.string(from: now), signed_in: true, nickname: nil,
            hero: 0x3A3F9E, primary: 0x4F5BD5, danger: 0xE5484D, classes: [], blue: []
        )
        return (snapshot, lessons)
    }
}

// MARK: - Timeline

struct NPEntry: TimelineEntry {
    let date: Date
    let snapshot: WSnapshot?
    let lessons: [Lesson]
}

struct NPProvider: TimelineProvider {
    func placeholder(in context: Context) -> NPEntry {
        let sample = NPStore.sample(now: Date())
        return NPEntry(date: Date(), snapshot: sample.0, lessons: sample.1)
    }

    func getSnapshot(in context: Context, completion: @escaping (NPEntry) -> Void) {
        if context.isPreview {
            completion(placeholder(in: context))
            return
        }
        let snapshot = NPStore.load()
        completion(NPEntry(date: Date(), snapshot: snapshot, lessons: NPStore.lessons(snapshot)))
    }

    /// An entry at every class start and end of the next day and a half, so the card changes
    /// to "now" and then to the next class on time, without the app running.
    func getTimeline(in context: Context, completion: @escaping (Timeline<NPEntry>) -> Void) {
        let now = Date()
        let snapshot = NPStore.load()
        let lessons = NPStore.lessons(snapshot)
        var moments: Set<Date> = [now]
        let horizon = now.addingTimeInterval(36 * 3600)
        for lesson in lessons {
            for moment in [lesson.start, lesson.end] where moment > now && moment < horizon {
                moments.insert(moment)
            }
        }
        if let midnight = Calendar.current.date(byAdding: .day, value: 1, to: Calendar.current.startOfDay(for: now)) {
            moments.insert(midnight)
        }
        // When the holidays are nearly over the next class appears: two days before, at midnight.
        if let next = lessons.first(where: { $0.end > now }), next.start > now {
            let calendar = Calendar.current
            if let appears = calendar.date(byAdding: .day, value: -2, to: calendar.startOfDay(for: next.start)),
               appears > now {
                moments.insert(appears)
            }
        }
        let entries = moments.sorted().prefix(40).map { NPEntry(date: $0, snapshot: snapshot, lessons: lessons) }
        completion(Timeline(entries: Array(entries), policy: .after(now.addingTimeInterval(2 * 3600))))
    }
}

// MARK: - Helpers

extension Color {
    init(hex: UInt32) {
        self.init(
            red: Double((hex >> 16) & 0xFF) / 255,
            green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255
        )
    }
}

extension NPEntry {
    var hero: Color { Color(hex: snapshot?.hero ?? 0x3A3F9E) }
    var primary: Color { Color(hex: snapshot?.primary ?? 0x4F5BD5) }
    var danger: Color { Color(hex: snapshot?.danger ?? 0xE5484D) }
    var signedIn: Bool { snapshot?.signed_in ?? false }
    /// Shown when the widget has nothing to draw: why.
    var problem: String? { snapshot == nil ? NPGoShared.problem : nil }

    /// The class on now, or else the next one (tests and exams count). Over the holidays the next
    /// class can be weeks away: it only appears two days before it, not for the whole break.
    var upcoming: Lesson? {
        guard let next = lessons.first(where: { $0.end > date }) else { return nil }
        return NPEntry.isNear(next, now: date) ? next : nil
    }

    /// The next class when it is still too far away to show (the school holidays).
    var holidayReturn: Lesson? {
        guard let next = lessons.first(where: { $0.end > date }), !NPEntry.isNear(next, now: date) else { return nil }
        return next
    }

    /// On now, within two days, or the Monday after a weekend (shown from the Friday).
    static func isNear(_ lesson: Lesson, now: Date) -> Bool {
        if lesson.start <= now { return true }
        let calendar = Calendar.current
        let days = calendar.dateComponents(
            [.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: lesson.start)
        ).day ?? 0
        if days <= 2 { return true }
        return days == 3 && calendar.component(.weekday, from: now) == 6
    }

    /// The title and line shown when there is no class to show.
    var emptyTitle: String {
        if !signedIn { return "NPGo" }
        return holidayReturn == nil ? "No more classes" : "Holidays"
    }

    func emptyDetail(long: Bool) -> String {
        if let problem { return problem }
        if !signedIn { return long ? "Open the app to sign in and sync your timetable." : "Open the app to sign in" }
        if let back = holidayReturn {
            return "Classes resume " + longDate(back.start)
        }
        return long ? "Nothing coming up. Enjoy the free time." : "Enjoy the free time"
    }

    var isNow: Bool {
        guard let lesson = upcoming else { return false }
        return lesson.start <= date
    }
}

private extension View {
    @ViewBuilder
    func npBackground(_ color: Color) -> some View {
        if #available(iOS 17.0, *) {
            containerBackground(color, for: .widget)
        } else {
            background(color)
        }
    }

    @ViewBuilder
    func npPlainBackground() -> some View {
        if #available(iOS 17.0, *) {
            containerBackground(.fill.tertiary, for: .widget)
        } else {
            background(Color(.secondarySystemBackground))
        }
    }
}

/// "Monday, 4th January".
private func longDate(_ date: Date) -> String {
    let day = Calendar.current.component(.day, from: date)
    let suffix: String
    switch (day % 10, day % 100) {
    case (_, 11...13): suffix = "th"
    case (1, _): suffix = "st"
    case (2, _): suffix = "nd"
    case (3, _): suffix = "rd"
    default: suffix = "th"
    }
    let weekday = DateFormatter()
    weekday.dateFormat = "EEEE"
    let month = DateFormatter()
    month.dateFormat = "MMMM"
    return weekday.string(from: date) + ", " + String(day) + suffix + " " + month.string(from: date)
}

private let clock: DateFormatter = {
    let formatter = DateFormatter()
    formatter.dateFormat = "HH:mm"
    return formatter
}()

private func range(_ lesson: Lesson) -> String {
    "\(clock.string(from: lesson.start)) – \(clock.string(from: lesson.end))"
}

private func dayWord(_ lesson: Lesson, now: Date) -> String {
    let calendar = Calendar.current
    if calendar.isDate(lesson.start, inSameDayAs: now) { return "" }
    if calendar.isDateInTomorrow(lesson.start) { return "Tomorrow · " }
    let formatter = DateFormatter()
    formatter.dateFormat = "EEE d MMM"
    return formatter.string(from: lesson.start) + " · "
}

// MARK: - Scan (1x1)

struct ScanView: View {
    @Environment(\.widgetFamily) private var family
    let entry: NPEntry

    var body: some View {
        switch family {
        case .accessoryCircular:
            ZStack {
                AccessoryWidgetBackground()
                Image(systemName: "qrcode.viewfinder")
                    .font(.system(size: 26, weight: .semibold))
                    .widgetAccentable()
            }
            .widgetURL(NPGoShared.scanURL)
        default:
            VStack(spacing: 8) {
                Image(systemName: "qrcode.viewfinder")
                    .font(.system(size: 52, weight: .semibold))
                Text("Scan")
                    .font(.system(size: 17, weight: .bold))
            }
            .foregroundStyle(.white)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .widgetURL(NPGoShared.scanURL)
            .npBackground(entry.hero)
        }
    }
}

struct NPGoScanWidget: Widget {
    let kind = "NPGoScan"

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: kind, provider: NPProvider()) { entry in
            ScanView(entry: entry)
        }
        .configurationDisplayName("Scan")
        .description("Open the attendance scanner in one tap.")
        .supportedFamilies([.accessoryCircular, .systemSmall])
    }
}

// MARK: - Next class (2x1)

struct NextView: View {
    @Environment(\.widgetFamily) private var family
    let entry: NPEntry

    var body: some View {
        switch family {
        case .accessoryRectangular:
            rectangular
        default:
            medium
        }
    }

    private var rectangular: some View {
        VStack(alignment: .leading, spacing: 1) {
            if let lesson = entry.upcoming {
                if lesson.isTest {
                    Text("CT / EXAM")
                        .font(.system(size: 15, weight: .heavy))
                        .lineLimit(1)
                }
                Text("\(lesson.isTest ? "" : (entry.isNow ? "NOW" : "NEXT UP") + " · ")\(dayWord(lesson, now: entry.date))\(range(lesson))")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                Text(lesson.subject.capitalized)
                    .font(.system(size: 15, weight: .bold))
                    .lineLimit(1)
                    .widgetAccentable()
                if !lesson.location.isEmpty {
                    Text(lesson.location)
                        .font(.system(size: 12))
                        .lineLimit(1)
                }
            } else {
                Text(entry.emptyTitle)
                    .font(.system(size: 15, weight: .bold))
                    .widgetAccentable()
                Text(entry.emptyDetail(long: false))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var medium: some View {
        ZStack {
            if let lesson = entry.upcoming {
                VStack(alignment: .leading, spacing: 3) {
                    if lesson.isTest {
                        // A test or exam must stand out: its label is big and heavy.
                        Text("CT / EXAM")
                            .font(.system(size: 24, weight: .heavy))
                            .foregroundStyle(.white)
                            .lineLimit(1)
                        Text("\(dayWord(lesson, now: entry.date))\(range(lesson))")
                            .font(.system(size: 14, weight: .bold))
                            .foregroundStyle(.white.opacity(0.85))
                            .lineLimit(1)
                    } else {
                        Text("\(entry.isNow ? "NOW" : "NEXT UP") · \(dayWord(lesson, now: entry.date))\(range(lesson))")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(.white.opacity(0.78))
                            .lineLimit(1)
                    }
                    Text(lesson.subject)
                        .font(.system(size: 21, weight: .bold))
                        .foregroundStyle(.white)
                        .lineLimit(2)
                        .minimumScaleFactor(0.7)
                    if !lesson.location.isEmpty {
                        Text(lesson.location)
                            .font(.system(size: 16, weight: .semibold))
                            .foregroundStyle(.white.opacity(0.78))
                            .lineLimit(1)
                    }
                    Spacer(minLength: 0)
                    HStack(alignment: .bottom) {
                        VStack(alignment: .leading, spacing: 0) {
                            Text(entry.isNow ? "Ends in" : "Starts in")
                                .font(.system(size: 11, weight: .medium))
                                .foregroundStyle(.white.opacity(0.7))
                            // A live countdown: the system keeps it ticking without the app.
                            Text(entry.isNow ? lesson.end : lesson.start, style: .relative)
                                .font(.system(size: 20, weight: .bold).monospacedDigit())
                                .foregroundStyle(.white)
                                .lineLimit(1)
                        }
                        Spacer()
                        // Nothing to scan in for a test or exam.
                        if !lesson.isTest {
                            Link(destination: NPGoShared.scanURL) {
                                HStack(spacing: 5) {
                                    Image(systemName: "qrcode.viewfinder")
                                    Text("Scan")
                                }
                                .font(.system(size: 15, weight: .bold))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 14)
                                .padding(.vertical, 8)
                                .background(Capsule().fill(.white.opacity(0.22)))
                            }
                        }
                    }
                }
            } else {
                VStack(alignment: .leading, spacing: 6) {
                    Text(entry.emptyTitle)
                        .font(.system(size: 21, weight: .bold))
                        .foregroundStyle(.white)
                    Text(entry.emptyDetail(long: true))
                        .font(.system(size: 14))
                        .foregroundStyle(.white.opacity(0.78))
                    Spacer(minLength: 0)
                    // Nothing to scan in for during the holidays.
                    if entry.holidayReturn == nil {
                        HStack {
                            Spacer()
                            Link(destination: NPGoShared.scanURL) {
                                HStack(spacing: 5) {
                                    Image(systemName: "qrcode.viewfinder")
                                    Text("Scan")
                                }
                                .font(.system(size: 15, weight: .bold))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 14)
                                .padding(.vertical, 8)
                                .background(Capsule().fill(.white.opacity(0.22)))
                            }
                        }
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .npBackground(entry.hero)
    }
}

struct NPGoNextWidget: Widget {
    let kind = "NPGoNext"

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: kind, provider: NPProvider()) { entry in
            NextView(entry: entry)
        }
        .configurationDisplayName("Next class")
        .description("What is on now or next, with a live countdown and a Scan button.")
        .supportedFamilies([.accessoryRectangular, .systemMedium])
    }
}

// MARK: - Calendar (2x2)

struct CalendarView: View {
    let entry: NPEntry

    /// Everything the month needs, worked out once so `body` only has to draw it.
    private struct Month {
        let calendar: Calendar
        let monthStart: Date
        let title: String
        let days: Int
        let offset: Int
        let rows: Int
        let blue: Set<String>
        let classDays: [String: Bool] // day -> every class that day is only expected
        let testDays: Set<String>
        let todayKey: String
    }

    private func month() -> Month {
        var calendar = Calendar.current
        calendar.firstWeekday = 1
        let monthStart = calendar.dateInterval(of: .month, for: entry.date)?.start ?? entry.date
        let days = calendar.range(of: .day, in: .month, for: monthStart)?.count ?? 30
        let offset = calendar.component(.weekday, from: monthStart) - 1
        var classDays: [String: Bool] = [:]
        var testDays = Set<String>()
        for lesson in entry.lessons {
            if lesson.isTest {
                testDays.insert(lesson.day)
            } else {
                classDays[lesson.day] = (classDays[lesson.day] ?? true) && lesson.expected
            }
        }
        let formatter = DateFormatter()
        formatter.dateFormat = "MMMM"
        return Month(
            calendar: calendar, monthStart: monthStart, title: formatter.string(from: monthStart),
            days: days, offset: offset, rows: (offset + days + 6) / 7,
            blue: Set(entry.snapshot?.blue ?? []), classDays: classDays, testDays: testDays,
            todayKey: NPStore.dayKey.string(from: entry.date)
        )
    }

    var body: some View {
        let month = self.month()
        VStack(spacing: 1) {
            HStack {
                Text(month.title)
                    .font(.system(size: 12, weight: .bold))
                    .foregroundStyle(entry.primary)
                Spacer()
                if let problem = entry.problem {
                    Text(problem)
                        .font(.system(size: 8, weight: .medium))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            HStack(spacing: 0) {
                ForEach(0..<7, id: \.self) { index in
                    Text(["S", "M", "T", "W", "T", "F", "S"][index])
                        .font(.system(size: 8, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity)
                }
            }
            ForEach(0..<month.rows, id: \.self) { row in
                HStack(spacing: 0) {
                    ForEach(0..<7, id: \.self) { column in
                        dayCell(month: month, row: row, column: column)
                    }
                }
            }
        }
        .padding(2)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .npPlainBackground()
    }

    @ViewBuilder
    private func dayCell(month: Month, row: Int, column: Int) -> some View {
        let day = row * 7 + column - month.offset + 1
        if day >= 1 && day <= month.days,
           let date = month.calendar.date(byAdding: .day, value: day - 1, to: month.monthStart) {
            let key = NPStore.dayKey.string(from: date)
            cell(
                day: day,
                isToday: key == month.todayKey,
                isBlue: month.blue.contains(key),
                classOnly: month.classDays[key],
                hasTest: month.testDays.contains(key),
                weekend: column == 0 || column == 6
            )
        } else {
            Color.clear.frame(maxWidth: .infinity, minHeight: 16, maxHeight: 16)
        }
    }

    @ViewBuilder
    private func cell(day: Int, isToday: Bool, isBlue: Bool, classOnly: Bool?, hasTest: Bool, weekend: Bool) -> some View {
        ZStack {
            if isBlue {
                RoundedRectangle(cornerRadius: 4, style: .continuous)
                    .fill(Color(hex: 0x4690E6).opacity(0.28))
                    .padding(.horizontal, 0.5)
            }
            if isToday {
                Circle().fill(hasTest ? entry.danger : entry.primary).frame(width: 15, height: 15)
            }
            Text("\(day)")
                .font(.system(size: 9.5, weight: hasTest || isToday ? .bold : .medium))
                .foregroundStyle(isToday ? Color.white : (hasTest ? entry.danger : (weekend || isBlue ? Color.secondary : Color.primary)))
            if let classOnly {
                Circle()
                    .strokeBorder(entry.primary, lineWidth: classOnly ? 0.9 : 0)
                    .background(Circle().fill(classOnly ? Color.clear : entry.primary))
                    .frame(width: 3, height: 3)
                    .offset(y: 8)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 16, maxHeight: 16)
    }
}

struct NPGoCalendarWidget: Widget {
    let kind = "NPGoCalendar"

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: kind, provider: NPProvider()) { entry in
            CalendarView(entry: entry)
        }
        .configurationDisplayName("Calendar")
        .description("This month with your classes, holidays and exam days.")
        .supportedFamilies([.systemSmall])
    }
}

// MARK: - Deadlines (Brightspace)

struct DeadlineProvider: TimelineProvider {
    func placeholder(in context: Context) -> NPEntry {
        NPEntry(date: Date(), snapshot: NPStore.sample(now: Date()).0, lessons: [])
    }

    func getSnapshot(in context: Context, completion: @escaping (NPEntry) -> Void) {
        if context.isPreview {
            completion(placeholder(in: context))
            return
        }
        completion(NPEntry(date: Date(), snapshot: NPStore.load(), lessons: []))
    }

    /// An entry at every moment a deadline passes in the next day, and at midnight, so "Today"
    /// and "Tomorrow" and the list itself stay right without the app running.
    func getTimeline(in context: Context, completion: @escaping (Timeline<NPEntry>) -> Void) {
        let now = Date()
        let snapshot = NPStore.load()
        var moments: Set<Date> = [now]
        let horizon = now.addingTimeInterval(36 * 3600)
        for item in snapshot?.deadlines ?? [] {
            if let w = item.w {
                let moment = Date(timeIntervalSince1970: w)
                if moment > now && moment < horizon { moments.insert(moment) }
            }
        }
        if let midnight = Calendar.current.date(byAdding: .day, value: 1, to: Calendar.current.startOfDay(for: now)) {
            moments.insert(midnight)
        }
        let entries = moments.sorted().prefix(40).map { NPEntry(date: $0, snapshot: snapshot, lessons: []) }
        completion(Timeline(entries: Array(entries), policy: .after(now.addingTimeInterval(30 * 60))))
    }
}

extension NPEntry {
    /// The deadlines still ahead at this entry's time (the app already hid what the student
    /// filtered out).
    func deadlinesAhead(_ limit: Int) -> [WDeadline] {
        let now = date.timeIntervalSince1970
        return (snapshot?.deadlines ?? []).filter { ($0.w ?? 0) > now }.prefix(limit).map { $0 }
    }
}

private let deadlineDayParser: DateFormatter = {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.calendar = Calendar(identifier: .gregorian)
    formatter.timeZone = .current
    formatter.dateFormat = "yyyy-MM-dd"
    return formatter
}()

private let deadlineDayShown: DateFormatter = {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.dateFormat = "EEE d MMM"
    return formatter
}()

/// "Today", "Tomorrow" or "Wed 24 Dec", then the time when there is one.
private func whenText(_ item: WDeadline, now: Date) -> String {
    var day = item.d
    if let date = deadlineDayParser.date(from: item.d) {
        let calendar = Calendar.current
        if calendar.isDate(date, inSameDayAs: now) {
            day = "Today"
        } else if let tomorrow = calendar.date(byAdding: .day, value: 1, to: now), calendar.isDate(date, inSameDayAs: tomorrow) {
            day = "Tomorrow"
        } else {
            day = deadlineDayShown.string(from: date)
        }
    }
    return item.t.isEmpty ? day : "\(day) \(item.t)"
}

struct DeadlinesView: View {
    @Environment(\.widgetFamily) private var family
    let entry: NPEntry

    var body: some View {
        switch family {
        case .accessoryInline:
            inline
        case .accessoryRectangular:
            rectangular
        case .systemSmall:
            list(limit: 3)
        default:
            list(limit: 4)
        }
    }

    private var inline: some View {
        if let next = entry.deadlinesAhead(1).first {
            return Text("\(next.k): \(next.n)")
        }
        return Text("Nothing due")
    }

    private var rectangular: some View {
        VStack(alignment: .leading, spacing: 1) {
            if let next = entry.deadlinesAhead(1).first {
                Text(heading(for: next))
                    .font(.system(size: 11, weight: .semibold))
                    .widgetAccentable()
                Text(next.n)
                    .font(.system(size: 14, weight: .semibold))
                    .lineLimit(2)
                Text(whenText(next, now: entry.date))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            } else {
                Text("DEADLINES")
                    .font(.system(size: 11, weight: .semibold))
                    .widgetAccentable()
                Text(emptyText)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .widgetURL(NPGoShared.deadlinesURL)
    }

    private func heading(for item: WDeadline) -> String {
        let verb = item.p.isEmpty ? "DUE" : item.p.uppercased()
        return verb + " · " + item.k.uppercased()
    }

    private var emptyText: String {
        entry.snapshot == nil ? "Open NP Stop!" : "Nothing due soon"
    }

    private func list(limit: Int) -> some View {
        let items = entry.deadlinesAhead(limit)
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 5) {
                Image(systemName: "checklist")
                    .font(.system(size: 12, weight: .semibold))
                Text("Due soon")
                    .font(.system(size: 13, weight: .bold))
            }
            .foregroundStyle(entry.primary)
            if items.isEmpty {
                Spacer(minLength: 0)
                Text(emptyText)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                Spacer(minLength: 0)
            } else {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    VStack(alignment: .leading, spacing: 0) {
                        Text(item.n)
                            .font(.system(size: 13, weight: .semibold))
                            .lineLimit(1)
                        Text(item.k + " · " + whenText(item, now: entry.date))
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 0)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .widgetURL(NPGoShared.deadlinesURL)
        .npPlainBackground()
    }
}

struct NPGoDeadlinesWidget: Widget {
    let kind = "NPGoDeadlines"

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: kind, provider: DeadlineProvider()) { entry in
            DeadlinesView(entry: entry)
        }
        .configurationDisplayName("Deadlines")
        .description("What is due next on Brightspace, from the link in Settings.")
        .supportedFamilies([.systemSmall, .systemMedium, .accessoryRectangular, .accessoryInline])
    }
}

@main
struct NPGoWidgetBundle: WidgetBundle {
    var body: some Widget {
        NPGoDeadlinesWidget()
        NPGoScanWidget()
        NPGoNextWidget()
        NPGoCalendarWidget()
        NPGoClassLiveActivity()
    }
}
