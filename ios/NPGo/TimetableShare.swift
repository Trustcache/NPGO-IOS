import UIKit

// MARK: - Share the week as a picture
//
// Rust sends the week on show (the same days and classes as the board) as JSON; this draws it
// onto a fixed-size picture, in light colours whatever the phone's appearance so it reads the
// same wherever it is sent, and hands it to the system share sheet.

@_cdecl("npgo_ios_share_timetable")
public func npgo_ios_share_timetable(_ json: UnsafePointer<CChar>?) {
    let text = json.map { String(cString: $0) } ?? ""
    DispatchQueue.main.async {
        TimetableShare.present(json: text)
    }
}

enum TimetableShare {
    private struct Entry {
        let start: Int
        let end: Int
        let subject: String
        let location: String
        let startText: String
        let endText: String
    }

    private struct Day {
        let label: String
        let isToday: Bool
        let entries: [Entry]
    }

    private struct Week {
        let name: String
        let range: String
        let days: [Day]
    }

    static func present(json: String) {
        guard let week = parse(json) else { return }
        let image = render(week)
        guard var top = activeKeyWindow()?.rootViewController else { return }
        while let next = top.presentedViewController {
            top = next
        }
        let sheet = UIActivityViewController(activityItems: [image], applicationActivities: nil)
        sheet.popoverPresentationController?.sourceView = top.view
        sheet.popoverPresentationController?.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.maxY - 1, width: 1, height: 1)
        top.present(sheet, animated: true)
    }

    private static func minutes(_ text: String) -> Int? {
        let parts = text.split(separator: ":")
        guard parts.count >= 2, let hour = Int(parts[0]), let minute = Int(parts[1]) else { return nil }
        return hour * 60 + minute
    }

    private static func parse(_ json: String) -> Week? {
        guard let data = json.data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let rawDays = object["days"] as? [[String: Any]]
        else { return nil }
        var days: [Day] = []
        for raw in rawDays {
            var entries: [Entry] = []
            for item in raw["classes"] as? [[String: Any]] ?? [] {
                let startText = item["s"] as? String ?? ""
                let endText = item["e"] as? String ?? ""
                guard let start = minutes(startText), let end = minutes(endText), end > start else { continue }
                entries.append(Entry(
                    start: start,
                    end: end,
                    subject: item["n"] as? String ?? "",
                    location: item["l"] as? String ?? "",
                    startText: startText,
                    endText: endText
                ))
            }
            days.append(Day(label: raw["label"] as? String ?? "", isToday: raw["today"] as? Bool ?? false, entries: entries))
        }
        return Week(name: object["name"] as? String ?? "", range: object["week"] as? String ?? "", days: days)
    }

    /// A soft colour for a subject: the same subject is always the same colour.
    private static func tint(for subject: String) -> UIColor {
        var hash: UInt32 = 2_166_136_261
        for byte in subject.utf8 {
            hash = (hash ^ UInt32(byte)) &* 16_777_619
        }
        let hue = CGFloat(hash % 360) / 360
        return UIColor(hue: hue, saturation: 0.30, brightness: 0.97, alpha: 1)
    }

    private static func render(_ week: Week) -> UIImage {
        let width: CGFloat = 1200
        let margin: CGFloat = 40
        let timeColumn: CGFloat = 84
        let gap: CGFloat = 8
        let columnWidth = (width - margin * 2 - timeColumn - gap * 4) / 5
        let headerHeight: CGFloat = 150
        let chipHeight: CGFloat = 64
        let hourHeight: CGFloat = 96

        let all = week.days.flatMap { $0.entries }
        let firstHour = (all.map { $0.start }.min() ?? 8 * 60) / 60
        let lastHour = ((all.map { $0.end }.max() ?? 17 * 60) + 59) / 60
        let hours = max(lastHour - firstHour, 4)
        let gridTop = headerHeight + chipHeight + 12
        let height = gridTop + CGFloat(hours) * hourHeight + margin + 30

        let format = UIGraphicsImageRendererFormat()
        format.scale = 2
        format.opaque = true
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: width, height: height), format: format)
        return renderer.image { context in
            let canvas = context.cgContext
            UIColor(white: 0.98, alpha: 1).setFill()
            canvas.fill(CGRect(x: 0, y: 0, width: width, height: height))

            let ink = UIColor(white: 0.10, alpha: 1)
            let soft = UIColor(white: 0.45, alpha: 1)
            let line = UIColor(white: 0.88, alpha: 1)
            let accent = UIColor(red: 0.31, green: 0.36, blue: 0.84, alpha: 1)

            func draw(_ text: String, in rect: CGRect, font: UIFont, color: UIColor, align: NSTextAlignment = .left, lines: Int = 1) {
                let style = NSMutableParagraphStyle()
                style.alignment = align
                style.lineBreakMode = .byTruncatingTail
                let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color, .paragraphStyle: style]
                let string = NSAttributedString(string: text, attributes: attributes)
                let box = string.boundingRect(
                    with: CGSize(width: rect.width, height: CGFloat.greatestFiniteMagnitude),
                    options: [.usesLineFragmentOrigin], context: nil
                )
                let limit = font.lineHeight * CGFloat(lines)
                let shown = CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: min(max(box.height, font.lineHeight), min(limit, rect.height)))
                string.draw(with: shown, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], context: nil)
            }

            // Title.
            let title = week.name.isEmpty ? "My Timetable" : week.name + "'s Timetable"
            draw(title, in: CGRect(x: margin, y: 42, width: width - margin * 2, height: 56), font: .systemFont(ofSize: 44, weight: .bold), color: ink)
            draw(week.range, in: CGRect(x: margin, y: 100, width: width - margin * 2, height: 34), font: .systemFont(ofSize: 26, weight: .medium), color: soft)
            draw("NP Stop!", in: CGRect(x: width - margin - 220, y: 52, width: 220, height: 36), font: .systemFont(ofSize: 26, weight: .bold), color: accent, align: .right)

            // Day chips.
            for (index, day) in week.days.enumerated() {
                let left = margin + timeColumn + CGFloat(index) * (columnWidth + gap)
                let chip = CGRect(x: left, y: headerHeight, width: columnWidth, height: chipHeight)
                let path = UIBezierPath(roundedRect: chip, cornerRadius: 16)
                (day.isToday ? accent : UIColor(white: 0.94, alpha: 1)).setFill()
                path.fill()
                draw(day.label, in: CGRect(x: chip.minX, y: chip.minY + 17, width: chip.width, height: 30),
                     font: .systemFont(ofSize: 25, weight: .semibold), color: day.isToday ? .white : ink, align: .center)
            }

            // Hour lines and labels.
            for hour in 0...hours {
                let y = gridTop + CGFloat(hour) * hourHeight
                line.setStroke()
                canvas.setLineWidth(1)
                canvas.move(to: CGPoint(x: margin + timeColumn - 10, y: y))
                canvas.addLine(to: CGPoint(x: width - margin, y: y))
                canvas.strokePath()
                if hour < hours {
                    draw(String(format: "%02d:00", firstHour + hour), in: CGRect(x: margin, y: y + 4, width: timeColumn - 16, height: 24),
                         font: .monospacedDigitSystemFont(ofSize: 20, weight: .regular), color: soft, align: .right)
                }
            }

            // Classes.
            let origin = CGFloat(firstHour * 60)
            for (index, day) in week.days.enumerated() {
                let left = margin + timeColumn + CGFloat(index) * (columnWidth + gap)
                for entry in day.entries {
                    let top = gridTop + (CGFloat(entry.start) - origin) / 60 * hourHeight + 2
                    let tall = max((CGFloat(entry.end - entry.start)) / 60 * hourHeight - 4, 40)
                    let rect = CGRect(x: left, y: top, width: columnWidth, height: tall)
                    let path = UIBezierPath(roundedRect: rect, cornerRadius: 14)
                    tint(for: entry.subject).setFill()
                    path.fill()
                    let inner = rect.insetBy(dx: 12, dy: 10)
                    var cursor = inner.minY
                    let subjectLines = tall > 150 ? 3 : (tall > 100 ? 2 : 1)
                    draw(entry.subject, in: CGRect(x: inner.minX, y: cursor, width: inner.width, height: inner.height),
                         font: .systemFont(ofSize: 20, weight: .bold), color: ink, lines: subjectLines)
                    cursor += UIFont.systemFont(ofSize: 20, weight: .bold).lineHeight * CGFloat(subjectLines) + 2
                    if cursor + 22 < rect.maxY {
                        draw(entry.startText + "–" + entry.endText, in: CGRect(x: inner.minX, y: cursor, width: inner.width, height: 24),
                             font: .monospacedDigitSystemFont(ofSize: 17, weight: .medium), color: soft)
                        cursor += 24
                    }
                    if !entry.location.isEmpty, cursor + 22 < rect.maxY {
                        draw(entry.location, in: CGRect(x: inner.minX, y: cursor, width: inner.width, height: 24),
                             font: .systemFont(ofSize: 17, weight: .regular), color: soft)
                    }
                }
            }
        }
    }
}
