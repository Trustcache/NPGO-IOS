import CoreLocation
import UIKit
import WebKit

// The campus map: OneMap's own map tiles (Singapore Land Authority) shown with Leaflet in a web
// view that cannot leave the Ngee Ann campus, a search over the named places inside the campus
// outline, and the student's own position. It is a page of the same navigation stack as the
// native Settings (see NativeSettings), so it pushes, swipes back and animates like any iPhone
// screen.
//
// The page (`campusmap.html`, with Leaflet next to it) reads the places inside the campus from
// OpenStreetMap once and hands them to this controller; they are kept on disk, so searching
// works offline afterwards.

struct CampusPlace {
    let id: String
    let name: String
    let alt: String
    let detail: String
    let lat: Double
    let lng: Double

    init?(json: [String: Any]) {
        guard let id = json["id"] as? String, let name = json["name"] as? String, !name.isEmpty,
              let lat = (json["lat"] as? NSNumber)?.doubleValue,
              let lng = (json["lng"] as? NSNumber)?.doubleValue
        else { return nil }
        self.id = id
        self.name = name
        self.alt = json["alt"] as? String ?? ""
        self.detail = json["detail"] as? String ?? ""
        self.lat = lat
        self.lng = lng
    }

    /// What a search looks at, lower-cased and without accents.
    var haystack: String {
        "\(name) \(alt) \(detail)".folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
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

final class CampusMapViewController: UIViewController, WKScriptMessageHandler, WKNavigationDelegate,
    CLLocationManagerDelegate, UISearchBarDelegate
{
    private let webView: WKWebView
    private let locationManager = CLLocationManager()
    private let locateButton = ScannerGlassButton(symbol: "location.fill", adaptive: true)
    private let results = CampusSearchResultsController()
    /// The search field floats over the top of the map, in plain sight. (The system search
    /// controller puts its field at the bottom of the screen on iOS 26, behind the tab bar.)
    private let searchBar = UISearchBar()
    private let searchCard = UIVisualEffectView(effect: UIBlurEffect(style: .systemThinMaterial))
    private var resultsShown = false
    private var places: [CampusPlace] = []
    private var loadFailed = false
    private var pageReady = false
    private var lastLocation: CLLocation?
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
        content.add(WeakScriptHandler(self), name: "np")
        content.addUserScript(
            WKUserScript(source: CampusMapViewController.cacheScript(), injectionTime: .atDocumentStart, forMainFrameOnly: true)
        )
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    deinit {
        locationManager.stopUpdatingLocation()
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "np")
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
        guard let url = campusPlacesURL(),
              let places = body["places"], let bounds = body["bounds"]
        else { return }
        let saved: [String: Any] = [
            "savedAt": Date().timeIntervalSince1970,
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

            locateButton.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -16),
            locateButton.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -16),
            locateButton.widthAnchor.constraint(equalToConstant: 54),
            locateButton.heightAnchor.constraint(equalToConstant: 54),
        ])

        // The search field, a rounded blurred card just under the navigation bar.
        searchCard.translatesAutoresizingMaskIntoConstraints = false
        searchCard.clipsToBounds = true
        searchCard.layer.cornerRadius = 24
        searchCard.layer.cornerCurve = .continuous
        searchBar.translatesAutoresizingMaskIntoConstraints = false
        searchBar.searchBarStyle = .minimal
        searchBar.placeholder = "Search Ngee Ann campus"
        searchBar.autocapitalizationType = .none
        searchBar.autocorrectionType = .no
        searchBar.returnKeyType = .search
        searchBar.delegate = self
        searchCard.contentView.addSubview(searchBar)
        view.addSubview(searchCard)

        // The matches, a card of its own under the field while searching.
        addChild(results)
        let resultsView: UIView = results.view
        resultsView.translatesAutoresizingMaskIntoConstraints = false
        resultsView.clipsToBounds = true
        resultsView.layer.cornerRadius = 20
        resultsView.layer.cornerCurve = .continuous
        resultsView.alpha = 0
        resultsView.isHidden = true
        view.addSubview(resultsView)
        results.didMove(toParent: self)
        results.onPick = { [weak self] place in self?.select(place) }

        NSLayoutConstraint.activate([
            searchCard.topAnchor.constraint(equalTo: safe.topAnchor, constant: 8),
            searchCard.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 16),
            searchCard.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -16),
            searchCard.heightAnchor.constraint(equalToConstant: 48),

            searchBar.topAnchor.constraint(equalTo: searchCard.contentView.topAnchor),
            searchBar.bottomAnchor.constraint(equalTo: searchCard.contentView.bottomAnchor),
            searchBar.leadingAnchor.constraint(equalTo: searchCard.contentView.leadingAnchor),
            searchBar.trailingAnchor.constraint(equalTo: searchCard.contentView.trailingAnchor),

            resultsView.topAnchor.constraint(equalTo: searchCard.bottomAnchor, constant: 8),
            resultsView.leadingAnchor.constraint(equalTo: searchCard.leadingAnchor),
            resultsView.trailingAnchor.constraint(equalTo: searchCard.trailingAnchor),
            // Above the tab bar, and above the keyboard while typing: whichever is higher.
            resultsView.bottomAnchor.constraint(lessThanOrEqualTo: safe.bottomAnchor, constant: -8),
            resultsView.bottomAnchor.constraint(lessThanOrEqualTo: view.keyboardLayoutGuide.topAnchor, constant: -8),
        ])
        let resultsBottom = resultsView.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -8)
        resultsBottom.priority = .defaultHigh
        resultsBottom.isActive = true

        locationManager.delegate = self
        locationManager.desiredAccuracy = kCLLocationAccuracyBest
        locationManager.distanceFilter = 3

        if let url = Bundle.main.url(forResource: "campusmap", withExtension: "html") {
            webView.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
        }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        startLocation()
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        if isMovingFromParent || navigationController == nil {
            locationManager.stopUpdatingLocation()
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        pushInsets()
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

    private func startLocation() {
        switch locationManager.authorizationStatus {
        case .notDetermined:
            locationManager.requestWhenInUseAuthorization()
        case .authorizedWhenInUse, .authorizedAlways:
            locationManager.startUpdatingLocation()
        default:
            break
        }
    }

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        startLocation()
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let location = locations.last, location.horizontalAccuracy >= 0 else { return }
        lastLocation = location
        sendLocation(location)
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
                message: "Allow location for NP GO in Settings to see where you are on the campus map.",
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
            shownBottomInset = -1
            pushInsets()
            if let location = lastLocation {
                sendLocation(location)
            }
        case "places":
            guard let list = body["places"] as? [[String: Any]] else { return }
            places = list.compactMap(CampusPlace.init(json:))
            loadFailed = false
            if (body["fresh"] as? Bool) == true {
                saveCache(body)
            }
            refreshResults()
        case "error":
            if places.isEmpty {
                loadFailed = true
                refreshResults()
            }
        default:
            break
        }
    }

    // MARK: Search

    func searchBarTextDidBeginEditing(_ searchBar: UISearchBar) {
        searchBar.setShowsCancelButton(true, animated: true)
        showResults(true)
        if places.isEmpty {
            loadFailed = false
            webView.evaluateJavaScript("window.npReload && window.npReload()", completionHandler: nil)
        }
        refreshResults()
    }

    func searchBar(_ searchBar: UISearchBar, textDidChange searchText: String) {
        refreshResults()
    }

    func searchBarSearchButtonClicked(_ searchBar: UISearchBar) {
        // The keyboard goes; the matches stay to be picked from.
        searchBar.resignFirstResponder()
    }

    func searchBarCancelButtonClicked(_ searchBar: UISearchBar) {
        searchBar.text = ""
        searchBar.setShowsCancelButton(false, animated: true)
        searchBar.resignFirstResponder()
        showResults(false)
    }

    private func showResults(_ show: Bool) {
        guard show != resultsShown else { return }
        resultsShown = show
        let resultsView: UIView = results.view
        if show {
            resultsView.isHidden = false
        }
        UIView.animate(
            withDuration: 0.2, delay: 0, options: [.curveEaseOut, .allowUserInteraction],
            animations: { resultsView.alpha = show ? 1 : 0 },
            completion: { [weak self] _ in
                if self?.resultsShown == false {
                    resultsView.isHidden = true
                }
            }
        )
    }

    private func refreshResults() {
        let query = searchBar.text ?? ""
        results.show(matches: matches(for: query), query: query, hasPlaces: !places.isEmpty, failed: loadFailed)
    }

    private func matches(for query: String) -> [CampusPlace] {
        let folded = query.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
        let tokens = folded.split(whereSeparator: { $0.isWhitespace }).map(String.init)
        if tokens.isEmpty {
            return Array(places.prefix(60))
        }
        let found = places.filter { place in
            let text = place.haystack
            return tokens.allSatisfy { text.contains($0) }
        }
        // Names that start with the search come first.
        let ranked = found.sorted { left, right in
            let a = left.haystack.hasPrefix(tokens[0])
            let b = right.haystack.hasPrefix(tokens[0])
            if a != b { return a }
            return left.name.localizedCaseInsensitiveCompare(right.name) == .orderedAscending
        }
        return Array(ranked.prefix(60))
    }

    private func select(_ place: CampusPlace) {
        Haptics.light()
        searchBar.text = place.name
        searchBar.setShowsCancelButton(false, animated: true)
        searchBar.resignFirstResponder()
        showResults(false)
        // Ids are made by the page (a letter and digits); anything else is not sent.
        let safe = place.id.filter { $0.isLetter || $0.isNumber }
        guard safe == place.id else { return }
        webView.evaluateJavaScript("window.npFocus && window.npFocus('\(safe)')", completionHandler: nil)
    }

    // MARK: Look

    func applyStyle() {
        let theme = NativeSettings.shared.theme
        guard isViewLoaded else { return }
        view.backgroundColor = theme.background
        webView.backgroundColor = theme.background
        results.applyStyle()
    }
}

// MARK: - Search results

final class CampusSearchResultsController: UITableViewController {
    var onPick: ((CampusPlace) -> Void)?
    private var items: [CampusPlace] = []
    private let message = UILabel()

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
        message.textAlignment = .center
        message.numberOfLines = 0
        message.font = UIFont.preferredFont(forTextStyle: .subheadline)
        message.textColor = .secondaryLabel
        tableView.backgroundView = message
        applyStyle()
    }

    func applyStyle() {
        guard isViewLoaded else { return }
        tableView.backgroundColor = NativeSettings.shared.theme.background
    }

    func show(matches: [CampusPlace], query: String, hasPlaces: Bool, failed: Bool) {
        items = matches
        if !items.isEmpty {
            message.text = nil
        } else if failed {
            message.text = "The campus places could not be loaded.\nCheck your connection and try again."
        } else if !hasPlaces {
            message.text = "Loading the campus places…"
        } else {
            message.text = "Nothing on the Ngee Ann campus matches “\(query)”."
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
        let place = items[indexPath.row]
        var content = cell.defaultContentConfiguration()
        content.text = place.name
        content.secondaryText = place.detail.isEmpty ? nil : place.detail
        content.image = UIImage(systemName: "mappin.circle.fill")
        content.imageProperties.tintColor = NativeSettings.shared.theme.primary
        cell.contentConfiguration = content
        cell.backgroundColor = NativeSettings.shared.theme.surface
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard indexPath.row < items.count else { return }
        onPick?(items[indexPath.row])
    }
}
