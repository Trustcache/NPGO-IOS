import CoreLocation
import MapKit
import UIKit
import Vision
import WebKit

// The campus map: OneMap's own map tiles (Singapore Land Authority) shown with Leaflet in a web
// view, a search over the named places inside the Ngee Ann campus outline, directions (on foot,
// by car, or by bus / MRT) between any two of those places (or from the student's own position),
// and the student's own position. It is a page of the same navigation stack as the native Settings (see
// NativeSettings), so it pushes, swipes back and animates like any iPhone screen.
//
// The page (`campusmap.html`, with Leaflet next to it) reads the places inside the campus from
// OpenStreetMap once and hands them to this controller; they are kept on disk, so searching
// works offline afterwards. The walking and driving routes come from the FOSSGIS OSRM servers
// (OpenStreetMap data); when one cannot be reached a straight line and an estimate are shown
// instead. Public transport has no free line data to draw, so it shows Apple Maps' travel time on
// the road path a bus would take, and a tap opens the step-by-step plan in Apple Maps or Google Maps.
//
// Where the student is decides how the route starts: on the campus it is a walk; anywhere else it
// starts with the car or bus / MRT chosen in Settings. Tapping a mode always wins.

/// Lower-case, without accents, and with every way of writing "block" ("Blk", "Blk.", "Block",
/// "blk4") written the same way, so "blk 4" and "block 4" find the same place.
func campusSearchKey(_ text: String) -> String {
    var key = text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
    key = key.replacingOccurrences(
        of: "(?<![a-z])(?:blk|block)s?\\.?(?![a-z])\\s*",
        with: "block ",
        options: .regularExpression
    )
    let words = key.split(whereSeparator: { $0.isWhitespace })
    return words.joined(separator: " ")
}

private func campusWords(_ key: String) -> [String] {
    key.split(whereSeparator: { !$0.isLetter && !$0.isNumber }).map(String.init)
}

struct CampusPlace {
    let id: String
    let name: String
    let alt: String
    let detail: String
    let lat: Double
    let lng: Double
    /// The name, other names and kind, in the form `campusSearchKey` gives.
    let key: String
    /// The name alone, in the same form.
    let nameKey: String
    /// The words of `key`, split at anything that is not a letter or a digit.
    let words: [String]
    /// How the place looks everywhere (map, chosen pin, this list): the colour of its badge, the
    /// colour of what is written on it, and what is written (a block's number or a car park's letter;
    /// nothing for a place that shows a sign instead).
    let color: UIColor?
    let ink: UIColor
    let mark: String
    /// What the place is: "block", "gate", "bus", "entrance", "car", "food", "facility" or "other".
    let kind: String
    /// A sign of its own for a place that is not shown with the sign of its kind (a shop under "food").
    let glyph: String

    init?(json: [String: Any]) {
        guard let id = json["id"] as? String, let name = json["name"] as? String, !name.isEmpty,
              let lat = (json["lat"] as? NSNumber)?.doubleValue,
              let lng = (json["lng"] as? NSNumber)?.doubleValue
        else { return nil }
        let alt = json["alt"] as? String ?? ""
        let detail = json["detail"] as? String ?? ""
        let key = campusSearchKey("\(name) \(alt) \(detail)")
        self.id = id
        self.name = name
        self.alt = alt
        self.detail = detail
        self.lat = lat
        self.lng = lng
        self.key = key
        self.nameKey = campusSearchKey(name)
        self.words = campusWords(key)
        self.color = (json["color"] as? String).flatMap { UIColor(campusHex: $0) }
        self.ink = (json["ink"] as? String).flatMap { UIColor(campusHex: $0) } ?? .white
        self.mark = json["mark"] as? String ?? ""
        self.kind = json["kind"] as? String ?? ""
        self.glyph = json["glyph"] as? String ?? ""
    }

    var coordinate: CLLocationCoordinate2D {
        CLLocationCoordinate2D(latitude: lat, longitude: lng)
    }

    /// Every search word starts a word of the place ("4" finds Block 4 and Block 45, not Block 54),
    /// or, for a word of three letters or more, sits inside one.
    func matches(_ tokens: [String]) -> Bool {
        tokens.allSatisfy { token in
            if words.contains(where: { $0.hasPrefix(token) }) {
                return true
            }
            return token.count >= 3 && token.contains(where: { $0.isLetter }) && key.contains(token)
        }
    }
}

private extension UIColor {
    /// "#A4233B" (a colour of the campus map file).
    convenience init?(campusHex text: String) {
        var hex = text
        if hex.hasPrefix("#") { hex.removeFirst() }
        guard hex.count == 6, let value = UInt32(hex, radix: 16) else { return nil }
        self.init(
            red: CGFloat((value >> 16) & 0xFF) / 255,
            green: CGFloat((value >> 8) & 0xFF) / 255,
            blue: CGFloat(value & 0xFF) / 255,
            alpha: 1
        )
    }
}

private let campusPlacesFile = "campus_places.json"

private func campusPlacesURL() -> URL? {
    appSupportDir()?.appendingPathComponent(campusPlacesFile)
}

/// The web view keeps a strong reference to its message handlers; this one lets the controller go.
private final class WeakScriptHandler: NSObject, WKScriptMessageHandler {
    private weak var target: WKScriptMessageHandler?

    init(_ target: WKScriptMessageHandler) {
        self.target = target
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        target?.userContentController(userContentController, didReceive: message)
    }
}

// MARK: - Looks shared by the cards over the map

/// Every card over the map has the same corner radius and the same margin from the screen edge,
/// so the search field, the matches, the route and the place card line up with each other.
private let mapMargin: CGFloat = 16
private let mapCorner: CGFloat = 24
private let mapRow: CGFloat = 48

/// A rounded card of blurred material (the lists and panels).
private func makeMapPanel(_ style: UIBlurEffect.Style = .systemMaterial) -> UIVisualEffectView {
    let panel = UIVisualEffectView(effect: UIBlurEffect(style: style))
    panel.translatesAutoresizingMaskIntoConstraints = false
    panel.clipsToBounds = true
    panel.layer.cornerRadius = mapCorner
    panel.layer.cornerCurve = .continuous
    panel.layer.borderWidth = 0.5
    panel.layer.borderColor = UIColor.separator.cgColor
    return panel
}

/// The search field's capsule: the system glass on iOS 26, a blurred capsule before.
private func makeMapCapsule() -> UIVisualEffectView {
    let glass = LiquidGlass.makeEffect()
    let capsule = UIVisualEffectView(effect: glass ?? UIBlurEffect(style: .systemThinMaterial))
    capsule.translatesAutoresizingMaskIntoConstraints = false
    var native = false
    if glass != nil {
        native = LiquidGlass.applyNativeCapsule(to: capsule)
    }
    if !native {
        capsule.clipsToBounds = true
        capsule.layer.cornerRadius = mapRow / 2
        capsule.layer.cornerCurve = .continuous
        capsule.layer.borderWidth = 0.5
        capsule.layer.borderColor = UIColor.separator.cgColor
    }
    return capsule
}

/// A text field whose clear button keeps clear of a rounded edge.
private final class CampusField: UITextField {
    override func clearButtonRect(forBounds bounds: CGRect) -> CGRect {
        var rect = super.clearButtonRect(forBounds: bounds)
        rect.origin.x -= 6
        return rect
    }
}

/// An end of a route: a place on the campus, or (nil) wherever the student is.
/// The answer of one Overpass download: the text, or why no server gave one.
private enum PlacesFetch {
    case success(String)
    case failure(String)
}

/// How a route is travelled.
private enum TravelMode: Int {
    case walk = 0
    case car = 1
    case transit = 2
}

/// What the Settings page chose for the map away from the campus (set by Rust at launch and
/// whenever it changes).
enum CampusPrefs {
    enum Away {
        case car
        case transit
    }

    static var defaultMode: Away = .car
    /// The maps app "Tap for Directions" opens (Apple Maps when the chosen one is not installed).
    static var mapApp: MapApp = .apple
}

/// The maps apps directions can be handed to. The numbers are the ones Rust stores.
enum MapApp: Int, CaseIterable {
    case apple = 0
    case google = 1
    case waze = 2
    case citymapper = 3

    var name: String {
        switch self {
        case .apple: return "Apple Maps"
        case .google: return "Google Maps"
        case .waze: return "Waze"
        case .citymapper: return "Citymapper"
        }
    }

    /// Apple Maps is always there, and Google Maps opens in the browser when its app is not; the
    /// others are offered only when the phone has them (see LSApplicationQueriesSchemes).
    var installed: Bool {
        switch self {
        case .apple, .google:
            return true
        case .waze:
            return URL(string: "waze://").map { UIApplication.shared.canOpenURL($0) } ?? false
        case .citymapper:
            return URL(string: "citymapper://").map { UIApplication.shared.canOpenURL($0) } ?? false
        }
    }

    static func available() -> [MapApp] {
        allCases.filter { $0.installed }
    }
}

/// How far from the middle of the campus still counts as being at Ngee Ann, in metres.
private let campusRadius: CLLocationDistance = 800
private let campusCentre = CLLocation(latitude: 1.33312541737433, longitude: 103.772690459158)

private struct RouteEnd {
    var place: CampusPlace?

    var title: String {
        place?.name ?? "My location"
    }
}

private struct DrawnRoute {
    /// [longitude, latitude] pairs, as GeoJSON gives them.
    let line: [[Double]]
    let meters: Double
    let seconds: Double
}

final class CampusMapViewController: UIViewController, WKScriptMessageHandler, WKNavigationDelegate,
    CLLocationManagerDelegate, UITextFieldDelegate
{
    private enum Target {
        case search
        case from
        case to
    }

    private let webView: WKWebView
    private let locationManager = CLLocationManager()
    private let locateButton = ScannerGlassButton(symbol: "location.fill", adaptive: true)
    private let cancelButton = ScannerGlassButton(symbol: "xmark", adaptive: true)
    private let results = CampusSearchResultsController()

    // The search field floats over the top of the map, in plain sight. (The system search
    // controller puts its field at the bottom of the screen on iOS 26, behind the tab bar.)
    private let searchCard = makeMapCapsule()
    private let searchField = CampusField()
    private let resultsCard = makeMapPanel()

    // The chosen place, with a way to get there.
    private let placeCard = makeMapPanel(.systemThinMaterial)
    private let placeTitle = UILabel()
    private let placeDetail = UILabel()
    private let directionsButton = UIButton(type: .system)
    private let placeClose = UIButton(type: .system)

    // Directions: where from, where to, and how long it takes.
    private let routeCard = makeMapPanel(.systemThinMaterial)
    private let fromField = CampusField()
    private let toField = CampusField()
    private let swapButton = UIButton(type: .system)
    private let routeClose = UIButton(type: .system)
    private let summaryLabel = UILabel()
    /// Car, walking and public transport, as symbols in the order Apple Maps uses.
    private let modeControl = UISegmentedControl(items: [
        UIImage(systemName: "car.fill") as Any,
        UIImage(systemName: "figure.walk") as Any,
        UIImage(systemName: "bus.fill") as Any,
    ])
    private static let modeOrder: [TravelMode] = [.car, .walk, .transit]

    private var searchTrailingFull: NSLayoutConstraint!
    private var searchTrailingShort: NSLayoutConstraint!
    private var resultsTopSearch: NSLayoutConstraint!
    private var resultsTopRoute: NSLayoutConstraint!
    private var resultsHeight: NSLayoutConstraint!

    private var searching = false
    private var resultsShown = false
    private var activeTarget = Target.search
    private var selectedPlace: CampusPlace?
    private var routeMode = false
    /// Where the student asked to go from a class ("BLK 68 # 01-01"). Once the campus places are
    /// known the map opens on the walking route there from the student's own position.
    var pendingDestination: String?
    private var routeFrom = RouteEnd(place: nil)
    private var routeTo: RouteEnd?
    private var routePending = false
    private var routeToken = 0
    private var routeTask: URLSessionDataTask?
    private var transitDirections: MKDirections?
    private var travelMode = TravelMode.walk
    /// Set once the student taps a mode: from then on the map stops choosing for them.
    private var modeChosen = false
    /// The two ends of the bus / MRT plan on show, for the tap that opens it in Apple Maps.
    private var directionsEnds: (start: CLLocationCoordinate2D, end: CLLocationCoordinate2D)?

    private var places: [CampusPlace] = []
    private var loadFailed = false
    /// Why the last download failed, shown under the "could not be loaded" message.
    private var loadDetail = ""
    private var isLoadingPlaces = false
    private var loadAttempts = 0
    private var pageReady = false
    /// The kinds of mark the student switched off with the ... button (the search still finds them).
    private static let hiddenMarksKey = "campus_map_hidden_marks"
    private var hiddenMarks: Set<String> = {
        if let saved = UserDefaults.standard.array(forKey: "campus_map_hidden_marks") as? [String] {
            return Set(saved)
        }
        // Car parks are the most numerous and the least wanted: off until asked for.
        return ["car"]
    }()
    private var lastLocation: CLLocation?
    private var lastHeading: Double?
    private var lastHeadingSent: Double?
    private var shownBottomInset: CGFloat = -1

    init() {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = WKWebsiteDataStore.default()
        let content = WKUserContentController()
        configuration.userContentController = content
        webView = WKWebView(frame: .zero, configuration: configuration)
        super.init(nibName: nil, bundle: nil)
        title = "Campus Map"
        navigationItem.largeTitleDisplayMode = .never
        // The ... button: which kinds of mark are on the map. (Directions start from a place's card.)
        let filter = UIBarButtonItem(image: UIImage(systemName: "ellipsis"), menu: makeFilterMenu())
        filter.accessibilityLabel = "Show on the map"
        navigationItem.rightBarButtonItem = filter
        content.add(WeakScriptHandler(self), name: "np")
        content.addUserScript(
            WKUserScript(source: CampusMapViewController.cacheScript(), injectionTime: .atDocumentStart, forMainFrameOnly: true)
        )
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    deinit {
        routeTask?.cancel()
        transitDirections?.cancel()
        locationManager.stopUpdatingLocation()
        locationManager.stopUpdatingHeading()
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "np")
    }

    // MARK: Which kinds of mark are on the map

    private enum MarkKind: String, CaseIterable {
        case gates, bus, car, food, facility

        var title: String {
            switch self {
            case .gates: return "Gates & Entrance"
            case .bus: return "Bus Stop"
            case .car: return "Car Parks"
            case .food: return "Food"
            case .facility: return "Facilities"
            }
        }

        var symbol: String {
            switch self {
            case .gates: return "door.left.hand.open"
            case .bus: return "bus"
            case .car: return "car"
            case .food: return "fork.knife"
            case .facility: return "building.2"
            }
        }

        /// The kinds the page uses for it.
        var pageKinds: [String] {
            switch self {
            case .gates: return ["gate", "entrance"]
            case .bus: return ["bus"]
            case .car: return ["car"]
            case .food: return ["food"]
            case .facility: return ["facility"]
            }
        }
    }

    private func makeFilterMenu() -> UIMenu {
        let actions: [UIAction] = MarkKind.allCases.map { kind in
            let action = UIAction(
                title: kind.title,
                image: UIImage(systemName: kind.symbol),
                state: hiddenMarks.contains(kind.rawValue) ? .off : .on
            ) { [weak self] tapped in
                self?.toggleMarks(kind, action: tapped)
            }
            if #available(iOS 16.4, *) {
                // The menu stays open so several kinds can be switched; a tap outside closes it.
                action.attributes.insert(.keepsMenuPresented)
            }
            return action
        }
        return UIMenu(title: "Filters", children: actions)
    }

    private func toggleMarks(_ kind: MarkKind, action: UIAction) {
        Haptics.light()
        if hiddenMarks.contains(kind.rawValue) {
            hiddenMarks.remove(kind.rawValue)
        } else {
            hiddenMarks.insert(kind.rawValue)
        }
        UserDefaults.standard.set(Array(hiddenMarks), forKey: CampusMapViewController.hiddenMarksKey)
        // The row's mark is changed in place: building a new menu would close the open one.
        action.state = hiddenMarks.contains(kind.rawValue) ? .off : .on
        pushHiddenMarks()
    }

    /// Tells the page which kinds of mark to leave off the map (only the marks: search is not filtered).
    private func pushHiddenMarks() {
        var kinds: [String] = []
        for kind in MarkKind.allCases where hiddenMarks.contains(kind.rawValue) {
            kinds.append(contentsOf: kind.pageKinds)
        }
        guard let data = try? JSONSerialization.data(withJSONObject: kinds),
              let text = String(data: data, encoding: .utf8)
        else { return }
        webView.evaluateJavaScript("window.npSetHidden && window.npSetHidden(\(text))", completionHandler: nil)
    }

    // MARK: Cache of the campus places

    /// The places saved by an earlier visit, handed to the page before it starts.
    private static func cacheScript() -> String {
        guard let url = campusPlacesURL(), let data = try? Data(contentsOf: url),
              (try? JSONSerialization.jsonObject(with: data)) is [String: Any],
              let text = String(data: data, encoding: .utf8)
        else { return "window.NP_CACHE = null;" }
        return "window.NP_CACHE = \(text);"
    }

    private func saveCache(_ body: [String: Any]) {
        // What is kept is the list as OpenStreetMap gave it ("source"): the page makes the campus
        // list of it again at every start.
        guard let url = campusPlacesURL(),
              let places = body["source"] ?? body["places"], let bounds = body["bounds"]
        else { return }
        let saved: [String: Any] = [
            "savedAt": Date().timeIntervalSince1970,
            "version": 2,
            "places": places,
            "bounds": bounds,
        ]
        guard JSONSerialization.isValidJSONObject(saved),
              let data = try? JSONSerialization.data(withJSONObject: saved)
        else { return }
        try? data.write(to: url, options: .atomic)
    }

    // MARK: View

    override func loadView() {
        view = UIView()
        view.backgroundColor = NativeSettings.shared.theme.background
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        webView.translatesAutoresizingMaskIntoConstraints = false
        webView.navigationDelegate = self
        webView.isOpaque = false
        webView.backgroundColor = NativeSettings.shared.theme.background
        webView.scrollView.contentInsetAdjustmentBehavior = .never
        webView.scrollView.isScrollEnabled = false
        webView.scrollView.bounces = false
        view.addSubview(webView)

        locateButton.accessibilityLabel = "Show my location"
        locateButton.addTarget(self, action: #selector(locateTapped), for: .touchUpInside)
        view.addSubview(locateButton)

        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            webView.topAnchor.constraint(equalTo: view.topAnchor),
            webView.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            webView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            webView.trailingAnchor.constraint(equalTo: view.trailingAnchor),

            locateButton.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -mapMargin),
            locateButton.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -mapMargin),
            locateButton.widthAnchor.constraint(equalToConstant: 54),
            locateButton.heightAnchor.constraint(equalToConstant: 54),
        ])

        // In this order: a constraint can only be switched on once both of its views are in the
        // view hierarchy, and the matches are laid out under the search field and the route card.
        buildSearch()
        buildRoute()
        buildPlaceCard()
        buildResults()
        applyStyle()

        locationManager.delegate = self
        // Walking directions on a campus need ten metres, not the GPS chip at full power; and the
        // compass and the position are only asked for as often as the picture can show a change.
        locationManager.desiredAccuracy = kCLLocationAccuracyNearestTenMeters
        locationManager.activityType = .fitness
        locationManager.pausesLocationUpdatesAutomatically = true
        locationManager.headingFilter = 10
        locationManager.distanceFilter = 10
        // No position or compass while the app is not on screen.
        NotificationCenter.default.addObserver(self, selector: #selector(appResigned),
                                               name: UIApplication.willResignActiveNotification, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(appBecameActive),
                                               name: UIApplication.didBecomeActiveNotification, object: nil)

        if let url = Bundle.main.url(forResource: "campusmap", withExtension: "html") {
            webView.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
        }
    }

    /// A field with a round icon at its left, the same size and look for every field on the map.
    private func configure(_ field: CampusField, placeholder: String, symbol: String, tint: UIColor) {
        field.translatesAutoresizingMaskIntoConstraints = false
        field.placeholder = placeholder
        field.font = UIFont.preferredFont(forTextStyle: .body)
        field.textColor = .label
        field.borderStyle = .none
        field.backgroundColor = .clear
        field.clearButtonMode = .whileEditing
        field.returnKeyType = .search
        field.autocapitalizationType = .none
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.delegate = self
        field.addTarget(self, action: #selector(fieldChanged), for: .editingChanged)
        let holder = UIView(frame: CGRect(x: 0, y: 0, width: 46, height: mapRow))
        let icon = UIImageView(
            image: UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 17, weight: .semibold))
        )
        icon.tintColor = tint
        icon.contentMode = .center
        icon.frame = CGRect(x: 14, y: 0, width: 24, height: mapRow)
        holder.addSubview(icon)
        field.leftView = holder
        field.leftViewMode = .always
    }

    private func buildSearch() {
        configure(searchField, placeholder: "Search", symbol: "magnifyingglass", tint: .secondaryLabel)
        searchCard.contentView.addSubview(searchField)
        view.addSubview(searchCard)

        cancelButton.alpha = 0
        cancelButton.isUserInteractionEnabled = false
        cancelButton.accessibilityLabel = "Cancel search"
        cancelButton.addTarget(self, action: #selector(cancelTapped), for: .touchUpInside)
        view.addSubview(cancelButton)

        let safe = view.safeAreaLayoutGuide
        searchTrailingFull = searchCard.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -mapMargin)
        searchTrailingShort = searchCard.trailingAnchor.constraint(equalTo: cancelButton.leadingAnchor, constant: -8)
        NSLayoutConstraint.activate([
            searchCard.topAnchor.constraint(equalTo: safe.topAnchor, constant: 8),
            searchCard.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: mapMargin),
            searchCard.heightAnchor.constraint(equalToConstant: mapRow),
            searchTrailingFull,

            searchField.topAnchor.constraint(equalTo: searchCard.contentView.topAnchor),
            searchField.bottomAnchor.constraint(equalTo: searchCard.contentView.bottomAnchor),
            searchField.leadingAnchor.constraint(equalTo: searchCard.contentView.leadingAnchor),
            searchField.trailingAnchor.constraint(equalTo: searchCard.contentView.trailingAnchor, constant: -4),

            cancelButton.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -mapMargin),
            cancelButton.centerYAnchor.constraint(equalTo: searchCard.centerYAnchor),
            cancelButton.widthAnchor.constraint(equalToConstant: mapRow),
            cancelButton.heightAnchor.constraint(equalToConstant: mapRow),
        ])
    }

    private func buildResults() {
        addChild(results)
        let table: UIView = results.view
        table.translatesAutoresizingMaskIntoConstraints = false
        table.backgroundColor = .clear
        resultsCard.contentView.addSubview(table)
        resultsCard.alpha = 0
        resultsCard.isHidden = true
        view.addSubview(resultsCard)
        results.didMove(toParent: self)
        results.onPick = { [weak self] place in self?.pick(place) }

        let safe = view.safeAreaLayoutGuide
        resultsTopSearch = resultsCard.topAnchor.constraint(equalTo: searchCard.bottomAnchor, constant: 8)
        resultsTopRoute = resultsCard.topAnchor.constraint(equalTo: routeCard.bottomAnchor, constant: 8)
        // As tall as the matches are, up to the tab bar, or the keyboard while typing.
        resultsHeight = resultsCard.heightAnchor.constraint(equalToConstant: 120)
        resultsHeight.priority = UILayoutPriority(999)
        NSLayoutConstraint.activate([
            resultsTopSearch,
            resultsCard.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: mapMargin),
            resultsCard.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -mapMargin),
            resultsCard.bottomAnchor.constraint(lessThanOrEqualTo: safe.bottomAnchor, constant: -8),
            resultsCard.bottomAnchor.constraint(lessThanOrEqualTo: view.keyboardLayoutGuide.topAnchor, constant: -8),
            resultsHeight,

            table.topAnchor.constraint(equalTo: resultsCard.contentView.topAnchor),
            table.bottomAnchor.constraint(equalTo: resultsCard.contentView.bottomAnchor),
            table.leadingAnchor.constraint(equalTo: resultsCard.contentView.leadingAnchor),
            table.trailingAnchor.constraint(equalTo: resultsCard.contentView.trailingAnchor),
        ])
    }

    private func separator() -> UIView {
        let line = UIView()
        line.translatesAutoresizingMaskIntoConstraints = false
        line.backgroundColor = .separator
        return line
    }

    private func buildRoute() {
        configure(fromField, placeholder: "Start", symbol: "location.fill", tint: .systemBlue)
        configure(toField, placeholder: "Where to?", symbol: "mappin.circle.fill", tint: .systemRed)

        let symbols = UIImage.SymbolConfiguration(pointSize: 17, weight: .semibold)
        swapButton.translatesAutoresizingMaskIntoConstraints = false
        swapButton.setImage(UIImage(systemName: "arrow.up.arrow.down", withConfiguration: symbols), for: .normal)
        swapButton.accessibilityLabel = "Swap start and destination"
        swapButton.addTarget(self, action: #selector(swapTapped), for: .touchUpInside)
        routeClose.translatesAutoresizingMaskIntoConstraints = false
        routeClose.setImage(UIImage(systemName: "xmark", withConfiguration: symbols), for: .normal)
        routeClose.tintColor = .secondaryLabel
        routeClose.accessibilityLabel = "Close directions"
        routeClose.addTarget(self, action: #selector(routeCloseTapped), for: .touchUpInside)

        summaryLabel.translatesAutoresizingMaskIntoConstraints = false
        summaryLabel.font = UIFont.preferredFont(forTextStyle: .subheadline)
        summaryLabel.textColor = .secondaryLabel
        summaryLabel.adjustsFontSizeToFitWidth = true
        summaryLabel.minimumScaleFactor = 0.8
        summaryLabel.text = "Choose where you are going."
        summaryLabel.isUserInteractionEnabled = true
        summaryLabel.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(summaryTapped)))

        modeControl.translatesAutoresizingMaskIntoConstraints = false
        modeControl.selectedSegmentIndex = UISegmentedControl.noSegment
        modeControl.accessibilityLabel = "Travel mode: driving, walking or public transport"
        modeControl.addTarget(self, action: #selector(modeChanged), for: .valueChanged)

        let lineA = separator()
        let lineB = separator()
        let content = routeCard.contentView
        [fromField, toField, lineA, lineB, modeControl, summaryLabel, swapButton, routeClose].forEach { content.addSubview($0) }
        routeCard.alpha = 0
        routeCard.isHidden = true
        view.addSubview(routeCard)

        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            routeCard.topAnchor.constraint(equalTo: safe.topAnchor, constant: 8),
            routeCard.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: mapMargin),
            routeCard.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -mapMargin),

            fromField.topAnchor.constraint(equalTo: content.topAnchor),
            fromField.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            fromField.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -52),
            fromField.heightAnchor.constraint(equalToConstant: mapRow),

            lineA.topAnchor.constraint(equalTo: fromField.bottomAnchor),
            lineA.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 46),
            lineA.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -mapMargin),
            lineA.heightAnchor.constraint(equalToConstant: 0.5),

            toField.topAnchor.constraint(equalTo: lineA.bottomAnchor),
            toField.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            toField.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -52),
            toField.heightAnchor.constraint(equalToConstant: mapRow),

            lineB.topAnchor.constraint(equalTo: toField.bottomAnchor),
            lineB.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: mapMargin),
            lineB.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -mapMargin),
            lineB.heightAnchor.constraint(equalToConstant: 0.5),

            modeControl.topAnchor.constraint(equalTo: lineB.bottomAnchor, constant: 8),
            modeControl.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: mapMargin),
            modeControl.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -mapMargin),
            modeControl.heightAnchor.constraint(equalToConstant: 32),

            summaryLabel.topAnchor.constraint(equalTo: modeControl.bottomAnchor),
            summaryLabel.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: mapMargin),
            summaryLabel.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -mapMargin),
            summaryLabel.heightAnchor.constraint(equalToConstant: 36),
            summaryLabel.bottomAnchor.constraint(equalTo: content.bottomAnchor),

            routeClose.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -6),
            routeClose.centerYAnchor.constraint(equalTo: fromField.centerYAnchor),
            routeClose.widthAnchor.constraint(equalToConstant: 44),
            routeClose.heightAnchor.constraint(equalToConstant: 44),

            swapButton.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -6),
            swapButton.centerYAnchor.constraint(equalTo: toField.centerYAnchor),
            swapButton.widthAnchor.constraint(equalToConstant: 44),
            swapButton.heightAnchor.constraint(equalToConstant: 44),
        ])
    }

    private func buildPlaceCard() {
        placeTitle.translatesAutoresizingMaskIntoConstraints = false
        placeTitle.font = UIFont.preferredFont(forTextStyle: .headline)
        placeTitle.textColor = .label
        placeDetail.translatesAutoresizingMaskIntoConstraints = false
        placeDetail.font = UIFont.preferredFont(forTextStyle: .subheadline)
        placeDetail.textColor = .secondaryLabel

        directionsButton.translatesAutoresizingMaskIntoConstraints = false
        directionsButton.addTarget(self, action: #selector(directionsTapped), for: .touchUpInside)
        directionsButton.accessibilityLabel = "Directions"

        placeClose.translatesAutoresizingMaskIntoConstraints = false
        placeClose.setImage(
            UIImage(systemName: "xmark.circle.fill", withConfiguration: UIImage.SymbolConfiguration(pointSize: 24, weight: .regular)),
            for: .normal
        )
        placeClose.tintColor = .tertiaryLabel
        placeClose.accessibilityLabel = "Clear the chosen place"
        placeClose.addTarget(self, action: #selector(placeCloseTapped), for: .touchUpInside)

        let content = placeCard.contentView
        [placeTitle, placeDetail, directionsButton, placeClose].forEach { content.addSubview($0) }
        placeCard.alpha = 0
        placeCard.isHidden = true
        view.addSubview(placeCard)

        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            placeCard.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: mapMargin),
            placeCard.trailingAnchor.constraint(equalTo: locateButton.leadingAnchor, constant: -12),
            placeCard.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -mapMargin),

            placeTitle.topAnchor.constraint(equalTo: content.topAnchor, constant: 16),
            placeTitle.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 18),
            placeTitle.trailingAnchor.constraint(equalTo: placeClose.leadingAnchor, constant: -8),

            placeDetail.topAnchor.constraint(equalTo: placeTitle.bottomAnchor, constant: 2),
            placeDetail.leadingAnchor.constraint(equalTo: placeTitle.leadingAnchor),
            placeDetail.trailingAnchor.constraint(equalTo: placeTitle.trailingAnchor),

            placeClose.topAnchor.constraint(equalTo: content.topAnchor, constant: 10),
            placeClose.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -10),
            placeClose.widthAnchor.constraint(equalToConstant: 32),
            placeClose.heightAnchor.constraint(equalToConstant: 32),

            directionsButton.topAnchor.constraint(equalTo: placeDetail.bottomAnchor, constant: 12),
            directionsButton.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 14),
            directionsButton.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -14),
            directionsButton.heightAnchor.constraint(equalToConstant: 44),
            directionsButton.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -14),
        ])
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        setSwipeBack(enabled: false)
        // A keyboard left behind by the page this one was opened from has no field here.
        dismissKeyboard()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        setSwipeBack(enabled: false)
        startLocation()
    }

    /// The map is dragged with a finger all the time, so the swipe-from-the-edge back gesture (and
    /// the whole-screen one of iOS 26) is off here: the Back button is the way out.
    private func setSwipeBack(enabled: Bool) {
        guard let nav = navigationController else { return }
        nav.interactivePopGestureRecognizer?.isEnabled = enabled
        // iOS 26 added a second one; it is reached by name so this still builds on older SDKs.
        let name = NSSelectorFromString("interactiveContentPopGestureRecognizer")
        if nav.responds(to: name), let recognizer = nav.perform(name)?.takeUnretainedValue() as? UIGestureRecognizer {
            recognizer.isEnabled = enabled
        }
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        // Going back must take the keyboard with it, even when the field was never left.
        dismissKeyboard()
        setSwipeBack(enabled: true)
        if isMovingFromParent || navigationController == nil {
            locationManager.stopUpdatingLocation()
            locationManager.stopUpdatingHeading()
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        pushInsets()
    }

    /// Put the keyboard away, whichever view of the app it belongs to.
    private func dismissKeyboard() {
        view.endEditing(true)
        view.window?.endEditing(true)
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }

    /// The attribution and messages in the page stay clear of the tab bar.
    private func pushInsets() {
        guard pageReady else { return }
        let bottom = view.safeAreaInsets.bottom
        guard abs(bottom - shownBottomInset) > 0.5 else { return }
        shownBottomInset = bottom
        webView.evaluateJavaScript("window.npSetInsets && window.npSetInsets(\(Int(bottom)))", completionHandler: nil)
    }

    // MARK: Location

    @objc private func appResigned() {
        locationManager.stopUpdatingLocation()
        locationManager.stopUpdatingHeading()
    }

    @objc private func appBecameActive() {
        // Only when this page is the one showing.
        if viewIfLoaded?.window != nil { startLocation() }
    }

    private func startLocation() {
        switch locationManager.authorizationStatus {
        case .notDetermined:
            locationManager.requestWhenInUseAuthorization()
        case .authorizedWhenInUse, .authorizedAlways:
            locationManager.startUpdatingLocation()
            if CLLocationManager.headingAvailable() {
                locationManager.startUpdatingHeading()
            }
        default:
            break
        }
    }

    /// Which way the phone points, for the beam on the blue dot (the map itself stays north-up).
    func locationManager(_ manager: CLLocationManager, didUpdateHeading newHeading: CLHeading) {
        guard newHeading.headingAccuracy >= 0 else { return }
        let degrees = newHeading.trueHeading >= 0 ? newHeading.trueHeading : newHeading.magneticHeading
        // The page turns its beam smoothly; a change of a few degrees is not worth a script call.
        if let last = lastHeadingSent {
            var delta = abs(degrees - last)
            if delta > 180 { delta = 360 - delta }
            if delta < 6 { lastHeading = degrees; return }
        }
        lastHeading = degrees
        lastHeadingSent = degrees
        sendHeading(degrees)
    }

    func locationManagerShouldDisplayHeadingCalibration(_ manager: CLLocationManager) -> Bool {
        false
    }

    private func sendHeading(_ degrees: Double) {
        guard pageReady else { return }
        webView.evaluateJavaScript(String(format: "window.npSetHeading && window.npSetHeading(%.1f)", degrees), completionHandler: nil)
    }

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        startLocation()
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let location = locations.last, location.horizontalAccuracy >= 0 else { return }
        lastLocation = location
        sendLocation(location)
        if routeMode && routePending {
            requestRoute()
        }
    }

    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        // A passing failure (no fix yet) is retried by Core Location itself.
    }

    private func sendLocation(_ location: CLLocation) {
        guard pageReady else { return }
        let script = String(
            format: "window.npSetUser && window.npSetUser(%.7f, %.7f, %.1f)",
            location.coordinate.latitude, location.coordinate.longitude, location.horizontalAccuracy
        )
        webView.evaluateJavaScript(script, completionHandler: nil)
    }

    @objc private func locateTapped() {
        Haptics.light()
        switch locationManager.authorizationStatus {
        case .denied, .restricted:
            let alert = UIAlertController(
                title: "Location is off",
                message: "Allow location for NP Stop! in Settings to see where you are on the Campus Map.",
                preferredStyle: .alert
            )
            alert.addAction(UIAlertAction(title: "Not now", style: .cancel))
            alert.addAction(UIAlertAction(title: "Open Settings", style: .default) { _ in
                if let url = URL(string: UIApplication.openSettingsURLString) {
                    UIApplication.shared.open(url)
                }
            })
            present(alert, animated: true)
        default:
            startLocation()
            webView.evaluateJavaScript("window.npCenterUser && window.npCenterUser()", completionHandler: nil)
        }
    }

    // MARK: Page messages

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let body = message.body as? [String: Any], let type = body["type"] as? String else { return }
        switch type {
        case "ready":
            pageReady = true
            pushHiddenMarks()
            if let text = pendingDestination, (searchField.text ?? "").isEmpty {
                searchField.text = CampusMapViewController.destinationQuery(text)
            }
            shownBottomInset = -1
            pushInsets()
            if let location = lastLocation {
                sendLocation(location)
            }
            if let heading = lastHeading {
                sendHeading(heading)
            }
        case "places":
            guard let list = body["places"] as? [[String: Any]] else { return }
            places = list.compactMap(CampusPlace.init(json:))
            loadFailed = false
            if (body["fresh"] as? Bool) == true {
                saveCache(body)
            }
            refreshResults()
            startPendingDestination()
        case "load":
            loadPlaces(force: (body["force"] as? Bool) == true)
        case "pick":
            // A mark on the map was tapped (a gate, the bus stop, a school's pin, ...).
            guard let id = body["id"] as? String, let place = places.first(where: { $0.id == id }) else { return }
            pick(place)
        case "tiles":
            if let token = (body["token"] as? NSNumber)?.intValue,
               let z = (body["z"] as? NSNumber)?.intValue,
               let x0 = (body["x0"] as? NSNumber)?.intValue,
               let y0 = (body["y0"] as? NSNumber)?.intValue {
                let fx = (body["fx"] as? NSNumber)?.doubleValue ?? 0.5
                let fy = (body["fy"] as? NSNumber)?.doubleValue ?? 0.5
                sendTiles(token: token, z: z, x0: x0, y0: y0, fx: fx, fy: fy)
            }
        case "pickNew":
            // A building tapped on the map that is not in the list: it is chosen like any place.
            guard let json = body["place"] as? [String: Any], let place = CampusPlace(json: json) else { return }
            pick(place)
        default:
            break
        }
    }

    // MARK: Downloading the campus places

    /// OpenStreetMap's Overpass servers, asked together.
    private static let overpassServers = [
        "https://overpass-api.de/api/interpreter",
        "https://overpass.kumi.systems/api/interpreter",
        "https://overpass.private.coffee/api/interpreter",
        "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
    ]

    /// Everything named inside the box around the campus (the same box the page searches in). A box
    /// query is quick for the servers; the campus-outline query was slow enough to time out.
    private static let placesQuery =
        "[out:json][timeout:40];"
        + "(nwr[\"name\"](1.3275,103.7670,1.3390,103.7815);nwr[\"ref\"][\"building\"](1.3275,103.7670,1.3390,103.7815);"
        + "nwr[\"addr:housename\"](1.3275,103.7670,1.3390,103.7815);"
        // Car park areas, gates and bus stops, named or not: they place the car parks, gates and
        // bus stop of Ngee Ann's own map.
        + "nwr[\"amenity\"=\"parking\"](1.3275,103.7670,1.3390,103.7815);"
        + "nwr[\"barrier\"~\"^(gate|lift_gate)$\"](1.3275,103.7670,1.3390,103.7815);"
        + "node[\"highway\"=\"bus_stop\"](1.3275,103.7670,1.3390,103.7815););out center tags;"

    /// The page asks for the places; the download happens here, where no browser rules get in the
    /// way. All the servers are asked at once and the first answer wins, so one slow or blocked
    /// server does not hold the others up. The page turns the answer into places.
    private func loadPlaces(force: Bool = false) {
        guard !isLoadingPlaces, force || places.isEmpty else { return }
        isLoadingPlaces = true
        loadFailed = false
        fetchOverpass(CampusMapViewController.placesQuery) { [weak self] result in
            guard let self else { return }
            switch result {
            case .failure(let reason):
                self.finishLoad(failedWith: reason)
            case .success(let text):
                self.ingest(text, isArea: false) { count in
                    self.finishLoad(failedWith: count > 0 ? nil : "no places in the answer")
                }
            }
        }
    }

    // MARK: The outline of a building, traced from the map's own tiles

    /// OneMap's tile pictures, kept for the visit (a building is traced from the tiles round it).
    private var tileCache: [String: Data] = [:]

    /// The page asks for the nine tiles round a place (3 x 3, row by row, from x0, y0). They are
    /// downloaded here, where no browser rules get in the way, and handed over as pictures; the page
    /// traces the building the map draws there.
    private func sendTiles(token: Int, z: Int, x0: Int, y0: Int, fx: Double, fy: Double) {
        let limit = 1 << z
        guard z == 19, x0 >= 0, y0 >= 0, x0 + 2 < limit, y0 + 2 < limit else { return }
        var pictures = [Data?](repeating: nil, count: 9)
        let group = DispatchGroup()
        for index in 0..<9 {
            let x = x0 + index % 3
            let y = y0 + index / 3
            let key = "\(z)/\(x)/\(y)"
            if let data = tileCache[key] {
                pictures[index] = data
                continue
            }
            guard let url = URL(string: "https://www.onemap.gov.sg/maps/tiles/Default/\(key).png") else { continue }
            var request = URLRequest(url: url, cachePolicy: .returnCacheDataElseLoad, timeoutInterval: 12)
            request.setValue("NPStop-iOS (Ngee Ann campus map)", forHTTPHeaderField: "User-Agent")
            group.enter()
            URLSession.shared.dataTask(with: request) { data, response, _ in
                DispatchQueue.main.async {
                    // A real picture only (a PNG, of a sensible size).
                    if let data, (response as? HTTPURLResponse)?.statusCode == 200,
                       data.count > 100, data.count < 600_000, data.starts(with: [0x89, 0x50, 0x4E, 0x47]) {
                        self.tileCache[key] = data
                        pictures[index] = data
                    }
                    group.leave()
                }
            }.resume()
        }
        group.notify(queue: .main) { [weak self] in
            guard let self else { return }
            let tiles = pictures
            var urls: [Any] = []
            var words: [[String: Any]] = []
            let ready = DispatchGroup()
            // Packing the pictures for the page and reading the words off them run side by side, and
            // neither holds up the screen.
            ready.enter()
            DispatchQueue.global(qos: .userInitiated).async {
                let packed = tiles.map { data -> Any in
                    if let data { return "data:image/png;base64," + data.base64EncodedString() }
                    return NSNull()
                }
                DispatchQueue.main.async {
                    urls = packed
                    ready.leave()
                }
            }
            // The words the map writes on its buildings ("Blk 16") say which building is which.
            ready.enter()
            self.readLabels(tiles: tiles, fx: fx, fy: fy) { found in
                words = found
                ready.leave()
            }
            ready.notify(queue: .main) { [weak self] in
                guard let self else { return }
                self.webView.callAsyncJavaScript(
                    "return window.npTiles ? window.npTiles(token, z, x0, y0, urls, words) : false;",
                    arguments: ["token": token, "z": z, "x0": x0, "y0": y0, "urls": urls, "words": words],
                    in: nil, in: .page, completionHandler: nil
                )
            }
        }
    }

    /// The words on the nine tiles (3 x 3, row by row), each with its box as fractions of the whole
    /// picture (top left is 0, 0). Only the part round (fx, fy) is read, and enlarged, so it is quick
    /// and the small print of the map can be read.
    private func readLabels(tiles: [Data?], fx: Double, fy: Double, done: @escaping ([[String: Any]]) -> Void) {
        DispatchQueue.global(qos: .userInitiated).async {
            let images: [UIImage?] = tiles.map { data in data.flatMap { UIImage(data: $0) } }
            let side = Double(images.compactMap { $0?.size.width }.max() ?? 0)
            guard side > 0 else {
                DispatchQueue.main.async { done([]) }
                return
            }
            let whole = side * 3
            let half = whole * 0.3
            let left = min(max(fx * whole - half, 0), whole - 2 * half).rounded()
            let top = min(max(fy * whole - half, 0), whole - 2 * half).rounded()
            let span = (2 * half).rounded()
            let scale = 3.0
            let size = CGSize(width: span * scale, height: span * scale)
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            format.opaque = true
            let picture = UIGraphicsImageRenderer(size: size, format: format).image { context in
                UIColor.white.setFill()
                context.fill(CGRect(origin: .zero, size: size))
                context.cgContext.interpolationQuality = .high
                for (index, image) in images.enumerated() {
                    guard let image else { continue }
                    let x = (Double(index % 3) * side - left) * scale
                    let y = (Double(index / 3) * side - top) * scale
                    image.draw(in: CGRect(x: x, y: y, width: side * scale, height: side * scale))
                }
            }
            guard let cgImage = picture.cgImage else {
                DispatchQueue.main.async { done([]) }
                return
            }
            let request = VNRecognizeTextRequest()
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = false
            let handler = VNImageRequestHandler(cgImage: cgImage, orientation: .up, options: [:])
            try? handler.perform([request])
            var words: [[String: Any]] = []
            for item in request.results ?? [] {
                guard let item = item as? VNRecognizedTextObservation,
                      let text = item.topCandidates(1).first?.string
                else { continue }
                let box = item.boundingBox
                words.append([
                    "t": text,
                    "x": (left + Double(box.minX) * span) / whole,
                    "y": (top + Double(1 - box.maxY) * span) / whole,
                    "w": Double(box.width) * span / whole,
                    "h": Double(box.height) * span / whole,
                ])
            }
            DispatchQueue.main.async { done(words) }
        }
    }

    private func finishLoad(failedWith reason: String?) {
        isLoadingPlaces = false
        guard let reason, places.isEmpty else { return }
        loadFailed = true
        loadDetail = reason
        refreshResults()
        // One more go a little later, so a passing outage does not need the student to do anything.
        loadAttempts += 1
        if loadAttempts < 3 {
            let delay = Double(loadAttempts) * 4
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                guard let self, self.places.isEmpty else { return }
                self.loadPlaces()
            }
        }
    }

    private func fetchOverpass(_ query: String, completion: @escaping (PlacesFetch) -> Void) {
        let servers = CampusMapViewController.overpassServers.compactMap { URL(string: $0) }
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-._~")
        let encoded = query.addingPercentEncoding(withAllowedCharacters: allowed) ?? query
        var remaining = servers.count
        var finished = false
        var lastError = "no answer"
        var tasks: [URLSessionDataTask] = []
        if servers.isEmpty {
            completion(.failure(lastError))
            return
        }
        for url in servers {
            var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 60)
            request.httpMethod = "POST"
            request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
            request.setValue("NPStop-iOS (Ngee Ann campus map)", forHTTPHeaderField: "User-Agent")
            request.setValue("application/json", forHTTPHeaderField: "Accept")
            request.httpBody = Data("data=\(encoded)".utf8)
            let task = URLSession.shared.dataTask(with: request) { data, response, error in
                DispatchQueue.main.async {
                    if finished { return }
                    if let error {
                        lastError = (error as NSError).code == NSURLErrorTimedOut ? "timed out" : error.localizedDescription
                    } else if let http = response as? HTTPURLResponse, http.statusCode != 200 {
                        lastError = "HTTP \(http.statusCode)"
                    } else if let data, let text = String(data: data, encoding: .utf8), text.contains("\"elements\"") {
                        finished = true
                        tasks.forEach { $0.cancel() }
                        completion(.success(text))
                        return
                    } else {
                        lastError = "unreadable answer"
                    }
                    remaining -= 1
                    if remaining == 0 {
                        finished = true
                        completion(.failure(lastError))
                    }
                }
            }
            tasks.append(task)
        }
        tasks.forEach { $0.resume() }
    }

    /// Hand an Overpass answer to the page; it replies with how many places it made of it.
    private func ingest(_ text: String, isArea: Bool, completion: @escaping (Int) -> Void) {
        webView.callAsyncJavaScript(
            "return window.npIngest(JSON.parse(text), area);",
            arguments: ["text": text, "area": isArea],
            in: nil, in: .page
        ) { result in
            if case .success(let value) = result, let count = (value as? NSNumber)?.intValue {
                completion(count)
            } else {
                completion(0)
            }
        }
    }

    // MARK: Search fields

    private func target(of textField: UITextField) -> Target {
        if textField === fromField { return .from }
        if textField === toField { return .to }
        return .search
    }

    func textFieldDidBeginEditing(_ textField: UITextField) {
        let kind = target(of: textField)
        activeTarget = kind
        positionResults(forRoute: kind != .search)
        if kind == .search {
            setSearching(true)
        }
        if places.isEmpty && !isLoadingPlaces {
            loadFailed = false
            loadAttempts = 0
            loadPlaces()
        }
        showResults(true)
        refreshResults()
        // What is there is replaced by the first letter typed.
        DispatchQueue.main.async { textField.selectAll(nil) }
    }

    func textFieldDidEndEditing(_ textField: UITextField) {
        // A route field that was left without a pick shows its place again.
        switch target(of: textField) {
        case .from:
            fromField.text = routeFrom.title
        case .to:
            toField.text = routeTo?.title ?? ""
        case .search:
            break
        }
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        // The keyboard goes; the matches stay to be picked from. Whatever else takes the keyboard over
        // as this field lets go of it (the page underneath) is told to let go as well.
        textField.resignFirstResponder()
        dismissKeyboard()
        DispatchQueue.main.async { [weak self] in self?.dismissKeyboard() }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak self] in self?.dismissKeyboard() }
        return true
    }

    func textFieldShouldClear(_ textField: UITextField) -> Bool {
        DispatchQueue.main.async { [weak self] in self?.refreshResults() }
        return true
    }

    @objc private func fieldChanged() {
        refreshResults()
    }

    /// The cancel circle appears at the right of the field while searching.
    private func setSearching(_ on: Bool) {
        guard on != searching else { return }
        searching = on
        if on {
            searchTrailingFull.isActive = false
            searchTrailingShort.isActive = true
        } else {
            searchTrailingShort.isActive = false
            searchTrailingFull.isActive = true
        }
        cancelButton.isUserInteractionEnabled = on
        UIView.animate(withDuration: 0.25, delay: 0, options: [.curveEaseInOut, .allowUserInteraction]) {
            self.cancelButton.alpha = on ? 1 : 0
            self.view.layoutIfNeeded()
        }
    }

    @objc private func cancelTapped() {
        Haptics.light()
        dismissKeyboard()
        searchField.text = selectedPlace?.name ?? ""
        showResults(false)
        setSearching(false)
    }

    /// The matches sit under the search field, or under the route card while it is open.
    private func positionResults(forRoute route: Bool) {
        guard resultsTopRoute.isActive != route else { return }
        if route {
            resultsTopSearch.isActive = false
            resultsTopRoute.isActive = true
        } else {
            resultsTopRoute.isActive = false
            resultsTopSearch.isActive = true
        }
    }

    private func fade(_ card: UIView, in show: Bool) {
        if show {
            card.isHidden = false
        }
        UIView.animate(
            withDuration: 0.2, delay: 0, options: [.curveEaseOut, .allowUserInteraction],
            animations: { card.alpha = show ? 1 : 0 },
            completion: { _ in
                if !show && card.alpha == 0 {
                    card.isHidden = true
                }
            }
        )
    }

    private func showResults(_ show: Bool) {
        guard show != resultsShown else { return }
        resultsShown = show
        fade(resultsCard, in: show)
    }

    /// What the field being typed in says; a route field that still shows its place lists everything.
    private func currentQuery() -> String {
        switch activeTarget {
        case .search:
            return searchField.text ?? ""
        case .from:
            let text = fromField.text ?? ""
            return text == routeFrom.title ? "" : text
        case .to:
            let text = toField.text ?? ""
            return text == (routeTo?.title ?? "") ? "" : text
        }
    }

    private func refreshResults() {
        let query = currentQuery()
        var entries: [CampusPlace?] = matches(for: query).map { Optional($0) }
        if routeMode {
            let key = campusSearchKey(query)
            if key.isEmpty || "my location".contains(key) {
                entries.insert(nil, at: 0)
            }
        }
        results.show(entries: entries, query: query, hasPlaces: !places.isEmpty, failed: loadFailed, detail: loadDetail)
        updateResultsHeight()
    }

    private func updateResultsHeight() {
        resultsHeight.constant = max(results.contentHeight, 96)
    }

    /// The places that fit the words typed: "blk 4" and "block 4" are the same search.
    private func matches(for query: String) -> [CampusPlace] {
        let key = campusSearchKey(query)
        let tokens = campusWords(key)
        let ordered: [CampusPlace]
        if tokens.isEmpty {
            ordered = places.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        } else {
            func score(_ place: CampusPlace) -> Int {
                if place.nameKey == key { return 0 }
                if place.nameKey.hasPrefix(key) { return 1 }
                if place.words.first?.hasPrefix(tokens[0]) == true { return 2 }
                return 3
            }
            let found = places.filter { $0.matches(tokens) }
            ordered = found.sorted { left, right in
                let a = score(left)
                let b = score(right)
                if a != b { return a < b }
                return left.name.localizedStandardCompare(right.name) == .orderedAscending
            }
        }
        // The same building named twice in the map data (Blk 4 and Block 4) is listed once.
        var kept: [CampusPlace] = []
        var byName: [String: [CampusPlace]] = [:]
        for place in ordered {
            let twins = byName[place.nameKey] ?? []
            let isTwin = twins.contains { abs($0.lat - place.lat) < 0.0008 && abs($0.lng - place.lng) < 0.0008 }
            if isTwin { continue }
            byName[place.nameKey, default: []].append(place)
            kept.append(place)
            if kept.count == 60 { break }
        }
        return kept
    }

    /// The words that find the building in "BLK 68 # 01-01": its block ("block 68"), or the part of
    /// the text before the level and room.
    static func destinationQuery(_ text: String) -> String {
        let key = campusSearchKey(text)
        if let found = key.range(of: "block [a-z0-9]+", options: .regularExpression) {
            return String(key[found])
        }
        let head = text.split(whereSeparator: { "#,".contains($0) }).first.map(String.init) ?? text
        return head.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Open straight on the walk to the place a class is in. A place the map does not know is put
    /// in the search field instead.
    private func startPendingDestination() {
        guard let text = pendingDestination, !places.isEmpty, !routeMode else { return }
        pendingDestination = nil
        let query = CampusMapViewController.destinationQuery(text)
        if let place = matches(for: query).first {
            selectedPlace = place
            searchField.text = place.name
            enterRoute(to: place)
        } else {
            searchField.text = query
        }
    }

    /// A match was tapped: the place to look at, or an end of the route (nil is "My location").
    private func pick(_ place: CampusPlace?) {
        Haptics.light()
        if routeMode {
            switch activeTarget {
            case .from:
                routeFrom = RouteEnd(place: place)
            case .to, .search:
                routeTo = RouteEnd(place: place)
            }
            syncRouteFields()
            dismissKeyboard()
            showResults(false)
            requestRoute()
            return
        }
        guard let place else { return }
        selectedPlace = place
        searchField.text = place.name
        dismissKeyboard()
        showResults(false)
        setSearching(false)
        updatePlaceCard()
        if let script = focusScript(for: place, quiet: false) {
            webView.evaluateJavaScript(script, completionHandler: nil)
        }
    }

    /// Ids are made by the page (a letter and digits); anything else is not sent.
    private func focusScript(for place: CampusPlace, quiet: Bool) -> String? {
        let safe = place.id.filter { $0.isLetter || $0.isNumber }
        guard safe == place.id else { return nil }
        return "window.npFocus && window.npFocus('\(safe)', \(quiet))"
    }

    // MARK: Place card

    private func updatePlaceCard() {
        guard let place = selectedPlace, !routeMode else {
            fade(placeCard, in: false)
            return
        }
        placeTitle.text = place.name
        placeDetail.text = place.detail.isEmpty ? "Ngee Ann Campus" : place.detail
        fade(placeCard, in: true)
    }

    @objc private func placeCloseTapped() {
        Haptics.light()
        selectedPlace = nil
        searchField.text = ""
        updatePlaceCard()
        webView.evaluateJavaScript("window.npClearPin && window.npClearPin()", completionHandler: nil)
    }

    // MARK: Directions

    @objc private func directionsTapped() {
        guard !routeMode else { return }
        Haptics.light()
        enterRoute(to: selectedPlace)
    }

    @objc private func routeCloseTapped() {
        Haptics.light()
        exitRoute()
    }

    @objc private func swapTapped() {
        guard routeMode, let to = routeTo else { return }
        Haptics.light()
        let from = routeFrom
        routeFrom = to
        routeTo = from
        syncRouteFields()
        dismissKeyboard()
        showResults(false)
        requestRoute()
    }

    private func syncRouteFields() {
        fromField.text = routeFrom.title
        toField.text = routeTo?.title ?? ""
    }

    private func setSummary(_ text: String) {
        summaryLabel.text = text
    }

    private func enterRoute(to place: CampusPlace?) {
        routeMode = true
        modeChosen = false
        routeFrom = RouteEnd(place: nil)
        routeTo = place.map { RouteEnd(place: $0) }
        syncRouteFields()
        navigationItem.rightBarButtonItem?.isEnabled = false
        dismissKeyboard()
        showResults(false)
        setSearching(false)
        updatePlaceCard()
        fade(searchCard, in: false)
        fade(routeCard, in: true)
        if routeTo == nil {
            setSummary("Choose where you are going.")
            activeTarget = .to
            toField.becomeFirstResponder()
        } else {
            requestRoute()
        }
    }

    private func exitRoute() {
        guard routeMode else { return }
        routeMode = false
        routeTask?.cancel()
        routeTask = nil
        transitDirections?.cancel()
        transitDirections = nil
        directionsEnds = nil
        routeToken += 1
        routePending = false
        webView.evaluateJavaScript("window.npClearRoute && window.npClearRoute()", completionHandler: nil)
        dismissKeyboard()
        showResults(false)
        positionResults(forRoute: false)
        fade(routeCard, in: false)
        fade(searchCard, in: true)
        navigationItem.rightBarButtonItem?.isEnabled = true
        if let place = selectedPlace, let script = focusScript(for: place, quiet: true) {
            webView.evaluateJavaScript(script, completionHandler: nil)
        }
        updatePlaceCard()
    }

    private func coordinate(of end: RouteEnd) -> CLLocationCoordinate2D? {
        if let place = end.place {
            return place.coordinate
        }
        return lastLocation?.coordinate
    }

    /// How the student gets there when they have not said: on foot at the campus (or between two
    /// campus places), otherwise by what Settings says.
    private func autoMode() -> TravelMode {
        if routeFrom.place != nil {
            return .walk
        }
        guard let here = lastLocation else { return .walk }
        if here.distance(from: campusCentre) <= campusRadius {
            return .walk
        }
        return CampusPrefs.defaultMode == .transit ? .transit : .car
    }

    /// The segment a mode sits in (none while the map is still waiting to know where the student is).
    private func syncModeControl(waiting: Bool) {
        let index = waiting && !modeChosen
            ? UISegmentedControl.noSegment
            : (CampusMapViewController.modeOrder.firstIndex(of: travelMode) ?? UISegmentedControl.noSegment)
        if modeControl.selectedSegmentIndex != index {
            modeControl.selectedSegmentIndex = index
        }
    }

    @objc private func modeChanged() {
        let index = modeControl.selectedSegmentIndex
        guard index >= 0, index < CampusMapViewController.modeOrder.count else { return }
        let mode = CampusMapViewController.modeOrder[index]
        guard mode != travelMode || !modeChosen else { return }
        Haptics.selection()
        modeChosen = true
        travelMode = mode
        requestRoute()
    }

    /// A tap on the route line (car and public transport) opens turn-by-turn directions for the
    /// same trip in Apple Maps, or in Google Maps when Settings says so.
    @objc private func summaryTapped() {
        guard travelMode != .walk, let ends = directionsEnds else { return }
        Haptics.light()
        let fromHere = routeFrom.place == nil
        let app = CampusPrefs.mapApp.installed ? CampusPrefs.mapApp : MapApp.apple
        switch app {
        case .google:
            openInGoogleMaps(start: fromHere ? nil : ends.start, end: ends.end)
            return
        case .waze:
            let text = String(format: "waze://?ll=%.6f,%.6f&navigate=yes", ends.end.latitude, ends.end.longitude)
            if let url = URL(string: text) {
                UIApplication.shared.open(url)
            }
            return
        case .citymapper:
            var text = String(format: "citymapper://directions?endcoord=%.6f,%.6f", ends.end.latitude, ends.end.longitude)
            if !fromHere {
                text += String(format: "&startcoord=%.6f,%.6f", ends.start.latitude, ends.start.longitude)
            }
            if let url = URL(string: text) {
                UIApplication.shared.open(url)
            }
            return
        case .apple:
            break
        }
        let source = fromHere
            ? MKMapItem.forCurrentLocation()
            : MKMapItem(placemark: MKPlacemark(coordinate: ends.start))
        if !fromHere {
            source.name = routeFrom.title
        }
        let destination = MKMapItem(placemark: MKPlacemark(coordinate: ends.end))
        destination.name = routeTo?.title
        let directionsMode = travelMode == .car ? MKLaunchOptionsDirectionsModeDriving : MKLaunchOptionsDirectionsModeTransit
        MKMapItem.openMaps(with: [source, destination], launchOptions: [MKLaunchOptionsDirectionsModeKey: directionsMode])
    }

    /// Google Maps' web link: it opens the Google Maps app when that is installed, else the site.
    /// With no start, Google starts from where the phone is.
    private func openInGoogleMaps(start: CLLocationCoordinate2D?, end: CLLocationCoordinate2D) {
        var items = [URLQueryItem(name: "api", value: "1")]
        if let start {
            items.append(URLQueryItem(name: "origin", value: String(format: "%.6f,%.6f", start.latitude, start.longitude)))
        }
        items.append(URLQueryItem(name: "destination", value: String(format: "%.6f,%.6f", end.latitude, end.longitude)))
        items.append(URLQueryItem(name: "travelmode", value: travelMode == .car ? "driving" : "transit"))
        var parts = URLComponents(string: "https://www.google.com/maps/dir/")
        parts?.queryItems = items
        if let url = parts?.url {
            UIApplication.shared.open(url)
        }
    }

    private func requestRoute() {
        routeTask?.cancel()
        routeTask = nil
        transitDirections?.cancel()
        transitDirections = nil
        directionsEnds = nil
        summaryLabel.isUserInteractionEnabled = false
        routeToken += 1
        let token = routeToken
        webView.evaluateJavaScript("window.npClearRoute && window.npClearRoute()", completionHandler: nil)
        if !modeChosen {
            travelMode = autoMode()
        }
        guard let to = routeTo else {
            syncModeControl(waiting: false)
            routePending = false
            setSummary("Choose where you are going.")
            return
        }
        guard let start = coordinate(of: routeFrom), let end = coordinate(of: to) else {
            routePending = true
            // Which way to go is not known until we know where the student is.
            syncModeControl(waiting: true)
            setSummary("Waiting for your location…")
            return
        }
        routePending = false
        syncModeControl(waiting: false)
        let apart = CLLocation(latitude: start.latitude, longitude: start.longitude)
            .distance(from: CLLocation(latitude: end.latitude, longitude: end.longitude))
        if apart < 8 {
            setSummary("You are already there.")
            return
        }
        setSummary("Finding the way…")

        let mode = travelMode
        if mode == .transit {
            requestTransit(start: start, end: end, straight: apart, token: token)
            return
        }
        let profile = mode == .car ? "routed-car/route/v1/driving" : "routed-foot/route/v1/foot"
        let path = String(
            format: "https://routing.openstreetmap.de/%@/%.6f,%.6f;%.6f,%.6f?overview=full&geometries=geojson",
            profile, start.longitude, start.latitude, end.longitude, end.latitude
        )
        guard let url = URL(string: path) else {
            showRoute(nil, start: start, end: end, mode: mode)
            return
        }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 12)
        request.setValue("NPGo-iOS", forHTTPHeaderField: "User-Agent")
        let task = URLSession.shared.dataTask(with: request) { [weak self] data, response, error in
            var parsed: DrawnRoute?
            if error == nil, let http = response as? HTTPURLResponse, http.statusCode == 200, let data {
                parsed = CampusMapViewController.parseRoute(data)
            }
            let found = parsed
            DispatchQueue.main.async {
                guard let self, self.routeMode, token == self.routeToken else { return }
                self.showRoute(found, start: start, end: end, mode: mode)
            }
        }
        routeTask = task
        task.resume()
    }

    /// Public transport: Apple Maps' travel time (it has Singapore's buses and trains), drawn along
    /// the roads a bus would take (the stops and lines themselves are not free to draw). Both
    /// answers are fetched together; a missing one is covered by an estimate, and only when neither
    /// the road path nor a time can be had is it a straight line.
    private func requestTransit(
        start: CLLocationCoordinate2D, end: CLLocationCoordinate2D, straight: CLLocationDistance, token: Int
    ) {
        let request = MKDirections.Request()
        request.source = MKMapItem(placemark: MKPlacemark(coordinate: start))
        request.destination = MKMapItem(placemark: MKPlacemark(coordinate: end))
        request.transportType = .transit
        let directions = MKDirections(request: request)
        transitDirections = directions

        let group = DispatchGroup()
        final class Answers { var exact: (meters: Double, seconds: Double)?; var roads: DrawnRoute? }
        let answers = Answers()

        group.enter()
        directions.calculateETA { response, _ in
            answers.exact = response.map { (meters: $0.distance, seconds: $0.expectedTravelTime) }
            group.leave()
        }

        group.enter()
        let path = String(
            format: "https://routing.openstreetmap.de/routed-car/route/v1/driving/%.6f,%.6f;%.6f,%.6f?overview=full&geometries=geojson",
            start.longitude, start.latitude, end.longitude, end.latitude
        )
        if let url = URL(string: path) {
            var urlRequest = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 12)
            urlRequest.setValue("NPGo-iOS", forHTTPHeaderField: "User-Agent")
            let task = URLSession.shared.dataTask(with: urlRequest) { data, response, error in
                if error == nil, let http = response as? HTTPURLResponse, http.statusCode == 200, let data {
                    answers.roads = CampusMapViewController.parseRoute(data)
                }
                group.leave()
            }
            routeTask = task
            task.resume()
        } else {
            group.leave()
        }

        group.notify(queue: .main) { [weak self] in
            guard let self, self.routeMode, token == self.routeToken else { return }
            self.showRoute(answers.roads, start: start, end: end, mode: .transit, transit: answers.exact)
        }
    }

    private static func parseRoute(_ data: Data) -> DrawnRoute? {
        guard let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              (json["code"] as? String) == "Ok",
              let route = (json["routes"] as? [[String: Any]])?.first,
              let geometry = route["geometry"] as? [String: Any],
              let line = geometry["coordinates"] as? [[Double]], line.count >= 2,
              let meters = (route["distance"] as? NSNumber)?.doubleValue,
              let seconds = (route["duration"] as? NSNumber)?.doubleValue
        else { return nil }
        return DrawnRoute(line: line, meters: meters, seconds: seconds)
    }

    /// Metres a second for a straight-line estimate, plus a wait for a bus or train.
    private static func estimateSeconds(meters: Double, mode: TravelMode) -> Double {
        switch mode {
        case .walk: return meters / 1.3
        case .car: return meters * 1.3 / 8.3
        case .transit: return meters * 1.4 / 5.5 + 600
        }
    }

    private func showRoute(
        _ route: DrawnRoute?, start: CLLocationCoordinate2D, end: CLLocationCoordinate2D, mode: TravelMode,
        transit: (meters: Double, seconds: Double)? = nil
    ) {
        let line: [[Double]]
        var meters: Double
        var seconds: Double
        var estimate: Bool
        let dashed: Bool
        if let route {
            line = route.line
            meters = route.meters
            seconds = route.seconds
            estimate = false
            dashed = false
            if mode == .transit {
                // Drawn along the roads; the time and distance are Apple's when it answered.
                if let transit {
                    meters = transit.meters
                    seconds = transit.seconds
                } else {
                    seconds = CampusMapViewController.estimateSeconds(meters: route.meters, mode: .transit)
                    estimate = true
                }
            }
        } else {
            // No route to draw: a straight line and a typical pace for the way of travel.
            line = [[start.longitude, start.latitude], [end.longitude, end.latitude]]
            meters = CLLocation(latitude: start.latitude, longitude: start.longitude)
                .distance(from: CLLocation(latitude: end.latitude, longitude: end.longitude))
            seconds = CampusMapViewController.estimateSeconds(meters: meters, mode: mode)
            estimate = true
            dashed = true
            if let transit {
                meters = max(transit.meters, meters)
                seconds = transit.seconds
                estimate = false
            }
        }
        setSummary(describe(meters: meters, seconds: seconds, estimate: estimate, mode: mode))
        if mode != .walk {
            directionsEnds = (start, end)
            summaryLabel.isUserInteractionEnabled = true
        }

        view.layoutIfNeeded()
        var options: [String: Any] = [
            "dashed": dashed,
            "top": Int(routeCard.frame.maxY) + 12,
            "bottom": Int(max(0, view.bounds.height - locateButton.frame.minY)) + 8,
            "end": [end.latitude, end.longitude],
            "endName": routeTo?.title ?? "",
        ]
        if let id = routeTo?.place?.id {
            options["endId"] = id
        }
        if routeFrom.place != nil {
            options["start"] = [start.latitude, start.longitude]
            options["startName"] = routeFrom.title
        }
        guard JSONSerialization.isValidJSONObject(line), JSONSerialization.isValidJSONObject(options),
              let lineData = try? JSONSerialization.data(withJSONObject: line),
              let optionData = try? JSONSerialization.data(withJSONObject: options),
              let lineText = String(data: lineData, encoding: .utf8),
              let optionText = String(data: optionData, encoding: .utf8)
        else { return }
        webView.evaluateJavaScript("window.npRoute && window.npRoute(\(lineText), \(optionText))", completionHandler: nil)
    }

    private func describe(meters: Double, seconds: Double, estimate: Bool, mode: TravelMode) -> String {
        let minutes = max(1, Int((seconds / 60).rounded()))
        let time = minutes >= 60 ? "\(minutes / 60) h \(minutes % 60) min" : "\(minutes) min"
        let distance = meters < 1000 ? "\(Int(meters.rounded())) m" : String(format: "%.1f km", meters / 1000)
        switch mode {
        case .walk:
            return estimate ? "About \(time) · \(distance) · straight line" : "\(time) walk · \(distance)"
        case .car:
            return estimate
                ? "About \(time) · \(distance) · Tap for Directions"
                : "\(time) drive · \(distance) · Tap for Directions"
        case .transit:
            let lead = estimate ? "About \(time)" : "\(time)"
            return "\(lead) by Bus / MRT · \(distance) · Tap for Directions"
        }
    }

    // MARK: Look

    func applyStyle() {
        guard isViewLoaded else { return }
        let theme = NativeSettings.shared.theme
        view.backgroundColor = theme.background
        webView.backgroundColor = theme.background
        results.applyStyle()
        [searchField, fromField, toField].forEach { $0.tintColor = theme.primary }
        swapButton.tintColor = theme.primary
        modeControl.selectedSegmentTintColor = theme.primary
        modeControl.setTitleTextAttributes(
            [.foregroundColor: CampusMapViewController.readableText(on: theme.primary)], for: .selected
        )
        modeControl.setTitleTextAttributes([.foregroundColor: UIColor.label], for: .normal)

        var configuration = UIButton.Configuration.filled()
        configuration.title = "Directions"
        configuration.image = UIImage(systemName: "arrow.triangle.turn.up.right.diamond.fill")
        configuration.imagePadding = 8
        configuration.cornerStyle = .capsule
        configuration.baseBackgroundColor = theme.primary
        configuration.baseForegroundColor = CampusMapViewController.readableText(on: theme.primary)
        directionsButton.configuration = configuration
    }

    /// White on a dark colour, black on a light one.
    private static func readableText(on color: UIColor) -> UIColor {
        var red: CGFloat = 0
        var green: CGFloat = 0
        var blue: CGFloat = 0
        var alpha: CGFloat = 0
        guard color.getRed(&red, green: &green, blue: &blue, alpha: &alpha) else { return .white }
        let luminance = 0.2126 * red + 0.7152 * green + 0.0722 * blue
        return luminance > 0.62 ? .black : .white
    }
}

// MARK: - Search results

final class CampusSearchResultsController: UITableViewController {
    /// A place, or (nil) "My location" at the top of a route's list.
    var onPick: ((CampusPlace?) -> Void)?
    private var items: [CampusPlace?] = []
    private let message = UILabel()
    private static let rowHeight: CGFloat = 72

    /// How tall the list is when every match is shown (every row is the same height).
    var contentHeight: CGFloat {
        CGFloat(items.count) * CampusSearchResultsController.rowHeight
    }

    init() {
        super.init(style: .plain)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "place")
        tableView.keyboardDismissMode = .onDrag
        tableView.rowHeight = CampusSearchResultsController.rowHeight
        tableView.separatorInset = UIEdgeInsets(top: 0, left: 68, bottom: 0, right: 0)
        message.textAlignment = .center
        message.numberOfLines = 0
        message.font = UIFont.preferredFont(forTextStyle: .subheadline)
        message.textColor = .secondaryLabel
        tableView.backgroundView = message
        applyStyle()
    }

    func applyStyle() {
        guard isViewLoaded else { return }
        // The card behind is the material; the list itself is see-through.
        tableView.backgroundColor = .clear
        tableView.reloadData()
    }

    func show(entries: [CampusPlace?], query: String, hasPlaces: Bool, failed: Bool, detail: String = "") {
        items = entries
        if !items.isEmpty {
            message.text = nil
        } else if failed {
            message.text = "The Campus places could not be loaded.\nCheck your connection and try again."
                + (detail.isEmpty ? "" : "\n(\(detail))")
        } else if !hasPlaces {
            message.text = "Loading the Campus places…"
        } else {
            message.text = "Nothing on the Ngee Ann Campus matches “\(query)”."
        }
        if isViewLoaded {
            tableView.reloadData()
        }
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        items.count
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "place", for: indexPath)
        var content = cell.defaultContentConfiguration()
        if let place = items[indexPath.row] {
            content.text = place.name
            content.secondaryText = place.detail.isEmpty ? nil : place.detail
            content.image = CampusSearchResultsController.badge(for: place)
        } else {
            content.text = "My location"
            content.secondaryText = "Where you are now"
            content.image = UIImage(systemName: "location.circle.fill")
            content.imageProperties.tintColor = .systemBlue
        }
        // Room for both lines: the name and, under it, what the place is (nothing is cut off).
        content.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 10, leading: 16, bottom: 10, trailing: 16)
        content.textProperties.numberOfLines = 1
        content.secondaryTextProperties.numberOfLines = 1
        content.secondaryTextProperties.font = UIFont.preferredFont(forTextStyle: .footnote)
        content.secondaryTextProperties.color = .secondaryLabel
        content.textToSecondaryTextVerticalPadding = 3
        cell.contentConfiguration = content
        cell.backgroundColor = .clear
        return cell
    }

    /// The badge of a place, drawn as on the map: a circle in the place's colour with its block
    /// number or car park letter, or a sign for what it is.
    static func badge(for place: CampusPlace) -> UIImage {
        let side: CGFloat = 36
        let canvas = CGSize(width: side, height: side)
        let fill = place.color ?? UIColor.systemGray
        let ring: CGFloat = 2.5
        return UIGraphicsImageRenderer(size: canvas).image { _ in
            UIColor.white.setFill()
            UIBezierPath(ovalIn: CGRect(origin: .zero, size: canvas)).fill()
            fill.setFill()
            UIBezierPath(ovalIn: CGRect(x: ring, y: ring, width: side - 2 * ring, height: side - 2 * ring)).fill()
            if !place.mark.isEmpty {
                let count = place.mark.count
                let attributes: [NSAttributedString.Key: Any] = [
                    .font: UIFont.systemFont(ofSize: side * (count > 2 ? 0.34 : (count > 1 ? 0.42 : 0.5)), weight: .bold),
                    .foregroundColor: place.ink,
                ]
                let text = place.mark as NSString
                let box = text.size(withAttributes: attributes)
                text.draw(at: CGPoint(x: (side - box.width) / 2, y: (side - box.height) / 2), withAttributes: attributes)
            } else {
                let configuration = UIImage.SymbolConfiguration(pointSize: side * 0.42, weight: .semibold)
                if let glyph = (UIImage(systemName: symbol(for: place.glyph.isEmpty ? place.kind : place.glyph), withConfiguration: configuration)
                    ?? UIImage(systemName: symbol(for: place.kind), withConfiguration: configuration))?
                    .withTintColor(place.ink, renderingMode: .alwaysOriginal) {
                    let box = glyph.size
                    glyph.draw(in: CGRect(x: (side - box.width) / 2, y: (side - box.height) / 2, width: box.width, height: box.height))
                }
            }
        }.withRenderingMode(.alwaysOriginal)
    }

    private static func symbol(for kind: String) -> String {
        switch kind {
        case "gate": return "door.left.hand.open"
        case "bus": return "bus.fill"
        case "entrance": return "arrow.right.to.line"
        case "food": return "fork.knife"
        case "store": return "storefront"
        case "facility": return "building.2.fill"
        default: return "mappin"
        }
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard indexPath.row < items.count else { return }
        onPick?(items[indexPath.row])
    }
}
