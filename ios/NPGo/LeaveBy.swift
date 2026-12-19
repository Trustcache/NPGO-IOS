import CoreLocation
import Foundation
import MapKit
import UIKit
import UserNotifications

// MARK: - "Leave by" notifications
//
// Rust decides which classes need one (the next ones, skipping a class in the same place as the
// one before it) and sends them here as JSON, with the student's two settings (spare minutes,
// and whether away from campus they drive or take public transport). This file works out how long
// each way takes, schedules a notification for the moment to leave, and reports the plan back to
// Rust, which shows it as the countdown card on Home. Tapping the notification opens Home.
//
// How long the way takes:
//  - From the class before: a walk across campus from its building to this one, starting when
//    that class ends (route from the OSRM foot server, a straight-line pace when it cannot be
//    reached), plus a minute and a half in the building and 20 s for every floor above the first.
//  - From where the phone is, on or next to the campus: the same walk.
//  - From anywhere else: Apple Maps, asked for a journey that ARRIVES in time, so a bus or train
//    timetable and the traffic expected at that hour are part of the answer. Driving adds four
//    minutes to park.
// The student's chosen spare minutes are taken off the class start.
//
// The plan is made whenever the app is open (and every 15 minutes it stays open), from where the
// phone is then. iOS runs nothing while the app is closed, so a notification set the night before
// is only as good as the phone's position at the last look.

@_cdecl("npgo_leaveby_boot")
public func npgo_leaveby_boot() {
    // Called as the app finishes launching, so a tap on a notification that started the app is
    // delivered here.
    UNUserNotificationCenter.current().delegate = LeaveByNotifications.shared
}

@_cdecl("npgo_ios_plan_leave_by")
public func npgo_ios_plan_leave_by(_ json: UnsafePointer<CChar>?) {
    let text = json.map { String(cString: $0) } ?? ""
    DispatchQueue.main.async {
        LeaveBy.shared.update(text)
    }
}

final class LeaveByNotifications: NSObject, UNUserNotificationCenterDelegate {
    static let shared = LeaveByNotifications()

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        // A "leave by" reminder is worth a banner even with the app open; the lesson reminders keep
        // behaving as before (silent while the app is on screen).
        if notification.request.identifier.hasPrefix(LeaveBy.idPrefix) {
            completionHandler([.banner, .sound, .list])
        } else {
            completionHandler([])
        }
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        if response.notification.request.identifier.hasPrefix(LeaveBy.idPrefix) {
            npgo_ios_on_open_url("com.apprewrite.npgo://home")
        }
        completionHandler()
    }
}

final class LeaveBy: NSObject, CLLocationManagerDelegate {
    static let shared = LeaveBy()
    static let idPrefix = "npgo.leaveby."

    private struct Leg: Decodable {
        let key: String
        let subject: String
        let location: String
        let label: String
        let start: Int64
        let from: String?
        let fromEnd: Int64?
    }

    private struct Request: Decodable {
        let enabled: Bool
        let extraMinutes: Int
        let awayMode: Int
        let legs: [Leg]
    }

    private struct Planned {
        let leg: Leg
        let leaveAt: Date
        let travel: TimeInterval
        let mode: String
        /// Left when the class before ends rather than when the journey alone says.
        let heldToClassEnd: Bool
    }

    private let manager = CLLocationManager()
    private var generation = 0
    private var locationWaiters: [(CLLocation?) -> Void] = []
    private var footCache: [String: TimeInterval] = [:]

    private static let campusCentre = CLLocation(latitude: 1.33312541737433, longitude: 103.772690459158)
    private static let campusRadius: CLLocationDistance = 800
    private static let parkingAllowance: TimeInterval = 240

    // MARK: Entry

    func update(_ json: String) {
        guard let data = json.data(using: .utf8),
              let request = try? JSONDecoder().decode(Request.self, from: data)
        else { return }
        generation += 1
        let mine = generation
        guard request.enabled, !request.legs.isEmpty else {
            clearScheduled(keeping: [], alsoDelivered: !request.enabled)
            report([])
            return
        }
        locate { [weak self] here in
            guard let self, mine == self.generation else { return }
            self.planAll(request, here: here, generation: mine)
        }
    }

    // MARK: Where the phone is

    private func locate(_ done: @escaping (CLLocation?) -> Void) {
        manager.delegate = self
        switch manager.authorizationStatus {
        case .authorizedWhenInUse, .authorizedAlways:
            locationWaiters.append(done)
            manager.desiredAccuracy = kCLLocationAccuracyHundredMeters
            manager.requestLocation()
            // A fix that does not come is not waited for: the last one will do.
            DispatchQueue.main.asyncAfter(deadline: .now() + 8) { [weak self] in
                self?.finishLocating(self?.manager.location)
            }
        case .notDetermined:
            manager.requestWhenInUseAuthorization()
            done(nil)
        default:
            done(nil)
        }
    }

    private func finishLocating(_ location: CLLocation?) {
        let waiting = locationWaiters
        locationWaiters = []
        for done in waiting {
            done(location)
        }
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        finishLocating(locations.last ?? manager.location)
    }

    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        finishLocating(manager.location)
    }

    // MARK: The campus places (saved by the map)

    private func loadPlaces() -> [CampusPlace] {
        guard let url = appSupportDir()?.appendingPathComponent("campus_places.json"),
              let data = try? Data(contentsOf: url),
              let body = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let list = body["places"] as? [[String: Any]]
        else { return [] }
        return list.compactMap(CampusPlace.init(json:))
    }

    /// The place a class's location text ("BLK 68 # 01-01") is in.
    private func coordinate(of text: String, in places: [CampusPlace]) -> CLLocationCoordinate2D? {
        let key = campusSearchKey(CampusMapViewController.destinationQuery(text))
        let tokens = key.split(whereSeparator: { !$0.isLetter && !$0.isNumber }).map(String.init)
        guard !tokens.isEmpty else { return nil }
        func score(_ place: CampusPlace) -> Int {
            if place.nameKey == key { return 0 }
            if place.nameKey.hasPrefix(key) { return 1 }
            if place.words.first?.hasPrefix(tokens[0]) == true { return 2 }
            return 3
        }
        let best = places
            .filter { $0.matches(tokens) }
            .min { left, right in
                let a = score(left)
                let b = score(right)
                if a != b { return a < b }
                return left.name.localizedStandardCompare(right.name) == .orderedAscending
            }
        return best?.coordinate
    }

    /// Time to get from the door to the class room: 90 s, and 20 s a floor above the first.
    private func indoorSeconds(_ location: String) -> TimeInterval {
        var level = 1
        if let range = location.range(of: "#\\s*[0-9]+", options: .regularExpression) {
            let digits = location[range].filter { $0.isNumber }
            level = Int(digits) ?? 1
        }
        return 90 + TimeInterval(max(level - 1, 0)) * 20
    }

    // MARK: Planning

    private func planAll(_ request: Request, here: CLLocation?, generation mine: Int) {
        let places = loadPlaces()
        var planned: [Planned] = []
        func next(_ index: Int) {
            guard mine == generation else { return }
            if index >= request.legs.count {
                finish(planned)
                return
            }
            plan(request.legs[index], request: request, places: places, here: here) { outcome in
                if let outcome {
                    planned.append(outcome)
                }
                next(index + 1)
            }
        }
        next(0)
    }

    private func plan(
        _ leg: Leg, request: Request, places: [CampusPlace], here: CLLocation?,
        done: @escaping (Planned?) -> Void
    ) {
        let start = Date(timeIntervalSince1970: TimeInterval(leg.start))
        let arriveBy = start.addingTimeInterval(-TimeInterval(request.extraMinutes * 60))
        let destination = coordinate(of: leg.location, in: places)
        let indoor = indoorSeconds(leg.location)

        // On foot from the class before, or from where the phone is when that is on campus.
        var walkOrigin: CLLocationCoordinate2D?
        var walking = false
        var heldUntil: Date?
        if let fromText = leg.from {
            walking = true
            walkOrigin = coordinate(of: fromText, in: places)
            if let end = leg.fromEnd {
                heldUntil = Date(timeIntervalSince1970: TimeInterval(end))
            }
        } else if let here {
            let onCampus = here.distance(from: LeaveBy.campusCentre) <= LeaveBy.campusRadius
            let nearClass = destination.map {
                here.distance(from: CLLocation(latitude: $0.latitude, longitude: $0.longitude)) <= LeaveBy.campusRadius
            } ?? false
            if onCampus || nearClass {
                walking = true
                walkOrigin = here.coordinate
            }
        } else {
            // Nothing says where they are starting from: no way to plan.
            done(nil)
            return
        }

        if walking {
            walk(from: walkOrigin, to: destination) { seconds in
                let travel = seconds + indoor
                var leave = arriveBy.addingTimeInterval(-travel)
                var held = false
                if let heldUntil, leave < heldUntil {
                    leave = heldUntil
                    held = true
                }
                done(Planned(leg: leg, leaveAt: leave, travel: travel, mode: "walk", heldToClassEnd: held))
            }
            return
        }

        // Away from campus: a journey that arrives in time, by the chosen way.
        guard let here else {
            done(nil)
            return
        }
        let driving = request.awayMode == 0
        let target = destination ?? LeaveBy.campusCentre.coordinate
        let tail = indoor + (driving ? LeaveBy.parkingAllowance : 0)
        let arrival = arriveBy.addingTimeInterval(-tail)
        journey(from: here.coordinate, to: target, driving: driving, arrival: arrival) { answer in
            if let answer {
                let travel = answer.seconds + tail
                var leave = arriveBy.addingTimeInterval(-travel)
                // A bus or train leaves on a timetable: when Apple Maps names the departure for an
                // arrival in time, and it is sensible, that is the moment to go.
                if let departure = answer.departure {
                    let sooner = leave.timeIntervalSince(departure)
                    if sooner > 0 && sooner <= 45 * 60 {
                        leave = departure
                    }
                }
                done(Planned(leg: leg, leaveAt: leave, travel: arriveBy.timeIntervalSince(leave), mode: driving ? "drive" : "transit", heldToClassEnd: false))
                return
            }
            // Apple Maps did not answer: a straight-line pace.
            let metres = here.distance(from: CLLocation(latitude: target.latitude, longitude: target.longitude))
            let pace = driving ? metres * 1.3 / 8.3 : metres * 1.4 / 5.5 + 600
            let travel = pace + tail
            done(Planned(leg: leg, leaveAt: arriveBy.addingTimeInterval(-travel), travel: travel, mode: "estimate", heldToClassEnd: false))
        }
    }

    /// Seconds to walk between two points on the campus.
    private func walk(
        from origin: CLLocationCoordinate2D?, to destination: CLLocationCoordinate2D?,
        done: @escaping (TimeInterval) -> Void
    ) {
        guard let origin, let destination else {
            // A building the map does not know: a typical hop between two campus buildings.
            done(7 * 60)
            return
        }
        let metres = CLLocation(latitude: origin.latitude, longitude: origin.longitude)
            .distance(from: CLLocation(latitude: destination.latitude, longitude: destination.longitude))
        let straight = metres * 1.35 / 1.25
        if metres < 30 {
            done(straight)
            return
        }
        let cacheKey = String(format: "%.5f,%.5f;%.5f,%.5f", origin.latitude, origin.longitude, destination.latitude, destination.longitude)
        if let cached = footCache[cacheKey] {
            done(cached)
            return
        }
        let path = String(
            format: "https://routing.openstreetmap.de/routed-foot/route/v1/foot/%.6f,%.6f;%.6f,%.6f?overview=false",
            origin.longitude, origin.latitude, destination.longitude, destination.latitude
        )
        guard let url = URL(string: path) else {
            done(straight)
            return
        }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 6)
        request.setValue("NPGo-iOS", forHTTPHeaderField: "User-Agent")
        URLSession.shared.dataTask(with: request) { [weak self] data, response, error in
            var seconds: TimeInterval?
            if error == nil, let http = response as? HTTPURLResponse, http.statusCode == 200, let data,
               let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
               (json["code"] as? String) == "Ok",
               let route = (json["routes"] as? [[String: Any]])?.first,
               let duration = (route["duration"] as? NSNumber)?.doubleValue {
                seconds = duration
            }
            DispatchQueue.main.async {
                if let seconds {
                    self?.footCache[cacheKey] = seconds
                }
                done(seconds ?? straight)
            }
        }.resume()
    }

    /// Apple Maps' journey time (and departure) for arriving at `arrival` by car or public transport.
    private func journey(
        from origin: CLLocationCoordinate2D, to destination: CLLocationCoordinate2D, driving: Bool,
        arrival: Date, done: @escaping ((seconds: TimeInterval, departure: Date?)?) -> Void
    ) {
        let request = MKDirections.Request()
        request.source = MKMapItem(placemark: MKPlacemark(coordinate: origin))
        request.destination = MKMapItem(placemark: MKPlacemark(coordinate: destination))
        request.transportType = driving ? .automobile : .transit
        request.arrivalDate = arrival
        let directions = MKDirections(request: request)
        var answered = false
        let finish: ((seconds: TimeInterval, departure: Date?)?) -> Void = { answer in
            DispatchQueue.main.async {
                guard !answered else { return }
                answered = true
                done(answer)
            }
        }
        directions.calculateETA { response, _ in
            if let response, response.expectedTravelTime > 0 {
                finish((response.expectedTravelTime, response.expectedDepartureDate))
            } else {
                finish(nil)
            }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 10) {
            directions.cancel()
            finish(nil)
        }
    }

    // MARK: Notifications and the plan for Home

    private func finish(_ planned: [Planned]) {
        let center = UNUserNotificationCenter.current()
        let now = Date()
        var keep = Set<String>()
        var requests: [UNNotificationRequest] = []
        for item in planned where item.leaveAt > now.addingTimeInterval(5) {
            let id = LeaveBy.idPrefix + LeaveBy.safe(item.leg.key)
            keep.insert(id)
            let content = UNMutableNotificationContent()
            content.title = item.leg.label.isEmpty
                ? "Time to leave for \(item.leg.subject)"
                : "Time to leave for your \(item.leg.label)"
            content.body = body(for: item)
            content.sound = .default
            content.threadIdentifier = "leaveby"
            let parts = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute, .second], from: item.leaveAt)
            let trigger = UNCalendarNotificationTrigger(dateMatching: parts, repeats: false)
            requests.append(UNNotificationRequest(identifier: id, content: content, trigger: trigger))
        }
        center.getPendingNotificationRequests { pending in
            let stale = pending.map(\.identifier).filter { $0.hasPrefix(LeaveBy.idPrefix) && !keep.contains($0) }
            if !stale.isEmpty {
                center.removePendingNotificationRequests(withIdentifiers: stale)
            }
            for request in requests {
                center.add(request, withCompletionHandler: nil)
            }
        }
        report(planned)
    }

    private func body(for item: Planned) -> String {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm"
        let start = formatter.string(from: Date(timeIntervalSince1970: TimeInterval(item.leg.start)))
        let minutes = max(Int((item.travel / 60).rounded(.up)), 1)
        let how: String
        switch item.mode {
        case "walk": how = "walk"
        case "drive": how = "drive"
        case "transit": how = "by public transport"
        default: how = "to get there"
        }
        var text = "\(item.leg.subject) starts at \(start) in \(item.leg.location). About \(minutes) min \(how)."
        if item.heldToClassEnd {
            text += " Head straight there when your class ends."
        }
        return text
    }

    /// Take every "leave by" notification away (the feature is off, or there is nothing to plan).
    private func clearScheduled(keeping: Set<String>, alsoDelivered: Bool) {
        let center = UNUserNotificationCenter.current()
        center.getPendingNotificationRequests { pending in
            let ids = pending.map(\.identifier).filter { $0.hasPrefix(LeaveBy.idPrefix) && !keeping.contains($0) }
            if !ids.isEmpty {
                center.removePendingNotificationRequests(withIdentifiers: ids)
            }
        }
        if alsoDelivered {
            center.getDeliveredNotifications { delivered in
                let ids = delivered.map(\.request.identifier).filter { $0.hasPrefix(LeaveBy.idPrefix) }
                if !ids.isEmpty {
                    center.removeDeliveredNotifications(withIdentifiers: ids)
                }
            }
        }
    }

    /// Tell Rust the plan, for Home's countdown card.
    private func report(_ planned: [Planned]) {
        let list: [[String: Any]] = planned.map { item in
            [
                "key": item.leg.key,
                "subject": item.leg.subject,
                "location": item.leg.location,
                "leaveAt": Int(item.leaveAt.timeIntervalSince1970),
                "start": Int(item.leg.start),
                "travelSeconds": Int(item.travel.rounded()),
                "mode": item.mode,
            ]
        }
        guard JSONSerialization.isValidJSONObject(list),
              let data = try? JSONSerialization.data(withJSONObject: list),
              let text = String(data: data, encoding: .utf8)
        else { return }
        text.withCString { npgo_ios_on_leave_plan($0) }
    }

    /// A class key as part of a notification identifier.
    private static func safe(_ key: String) -> String {
        String(key.map { $0.isLetter || $0.isNumber ? $0 : "_" })
    }
}
