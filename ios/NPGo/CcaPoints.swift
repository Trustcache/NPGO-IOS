import UIKit
import Security
import WebKit

// CCA Points as a native page. NPal Student (the school's portal) keeps the records; this page loads
// "Inquire CCA Records" in a web view nobody sees, presses Search, reads the table that comes back
// and shows it as a list with the total. The web view shares the app's sign-in: when the school asks
// for a sign-in it is shown so it can be done, then hidden again. If the table cannot be read, the
// original page is one tap away.

/// Runs in the NPal page, again and again until it has an answer. It presses "Search" once, reads
/// the biggest table that then shows (headers from <th>, rows from <td>) and works out each record's
/// title, details, points and component. It answers with JSON: { state, total, records, categories }.
private let ccaDriverScript = #"""
(function () {
  // When Search was pressed is kept in sessionStorage, so a page that reloads itself after the press
  // (the table then comes on a new page) does not press it again.
  var KEY = 'npCcaClickedAt';
  var W = { clicked: false, at: 0 };
  try {
    var saved = parseInt(sessionStorage.getItem(KEY) || '0', 10);
    if (saved > 0 && Date.now() - saved < 120000) { W.clicked = true; W.at = saved; }
  } catch (e) {}
  function clean(s) { return String(s === undefined || s === null ? '' : s).replace(/\s+/g, ' ').trim(); }
  function text(e) { return clean(e.innerText !== undefined ? e.innerText : e.textContent); }
  function shown(e) { return !!(e.offsetWidth || e.offsetHeight || (e.getClientRects && e.getClientRects().length)); }
  function num(s) { s = clean(s); return /^[-+]?\d+(\.\d+)?$/.test(s) ? parseFloat(s) : null; }
  function docs() {
    var out = [document], fr = document.querySelectorAll('iframe');
    for (var i = 0; i < fr.length; i++) {
      try { var d = fr[i].contentDocument; if (d && d.body) { out.push(d); } } catch (e) {}
    }
    return out;
  }
  function grid() {
    var found = [];
    docs().forEach(function (d) {
      var ts = d.querySelectorAll('table');
      for (var i = 0; i < ts.length; i++) {
        var t = ts[i];
        if (t.querySelector('table') || t.querySelector('select, input[type=text], input[type=search]') || !shown(t)) { continue; }
        var trs = t.querySelectorAll('tr'), headers = [], data = [];
        for (var r = 0; r < trs.length; r++) {
          var ths = trs[r].querySelectorAll('th'), tds = trs[r].querySelectorAll('td');
          if (ths.length && !tds.length) { if (!headers.length) { headers = [].map.call(ths, text); } continue; }
          if (!tds.length) { continue; }
          data.push([].map.call(tds, text));
        }
        var good = data.filter(function (c) { return c.filter(Boolean).length >= 2; });
        // A table with headers is a result with one row; one without needs two (a lone row of two
        // cells is more likely the name and number banner at the top of the page).
        if ((headers.length && good.length) || good.length >= 2) { found.push({ headers: headers, rows: good }); }
      }
    });
    found.sort(function (a, b) { return b.rows.length - a.rows.length; });
    return found[0] || null;
  }
  function records(g) {
    var h = g.headers.map(function (x) { return x.toLowerCase(); }), rows = g.rows, n = 0;
    rows.forEach(function (r) { n = Math.max(n, r.length); });
    function find(re) { for (var i = 0; i < h.length; i++) { if (re.test(h[i])) { return i; } } return -1; }
    var p = find(/point|pts/);
    if (p < 0) {
      for (var c = n - 1; c >= 0 && p < 0; c--) {
        var ok = true, any = false;
        rows.forEach(function (r) { if (clean(r[c])) { any = true; if (num(r[c]) === null) { ok = false; } } });
        if (ok && any) { p = c; }
      }
    }
    var cat = find(/component|categor|pearls|type/);
    var t = find(/activit|event|cca|club|programme|name|descr|title/);
    if (t < 0 || t === p) {
      var best = -1, size = 0;
      for (var k = 0; k < n; k++) {
        if (k === p || k === cat) { continue; }
        var total = 0;
        rows.forEach(function (r) { if (num(r[k]) === null) { total += clean(r[k]).length; } });
        if (total > size) { size = total; best = k; }
      }
      t = best;
    }
    var out = [], message = '';
    rows.forEach(function (r) {
      var title = t >= 0 ? clean(r[t]) : '';
      if (!title) { return; }
      // NPal answers an empty search with a row that says so ("No Data Found"); it is not a record.
      if (/^no (data|record|result|matching)/i.test(title)) { message = title; return; }
      var detail = [];
      for (var k = 0; k < r.length; k++) {
        var v = clean(r[k]);
        if (k !== t && k !== p && v && num(v) === null) { detail.push(v); }
      }
      out.push({ title: title, detail: detail.join(' \u00b7 '), points: p >= 0 ? num(r[p]) : null, category: cat >= 0 ? clean(r[cat]) : '' });
    });
    return { list: out, message: message };
  }
  function searchButton() {
    var ds = docs(), best = null;
    for (var i = 0; i < ds.length && !best; i++) {
      var els = ds[i].querySelectorAll('input[type=button], input[type=submit], button, a, [role=button], span');
      for (var j = 0; j < els.length && !best; j++) {
        var e = els[j];
        if (/^search$/i.test(clean(e.value || text(e))) && shown(e)) {
          best = e.closest ? (e.closest('a, button, [role=button], input') || e) : e;
        }
      }
    }
    return best;
  }
  function reply(o) { return JSON.stringify(o); }

  if (!W.clicked) {
    var b = searchButton();
    if (!b) { return reply({ state: 'form' }); }
    W.clicked = true; W.at = Date.now();
    try { sessionStorage.setItem(KEY, String(W.at)); } catch (e) {}
    b.click();
    return reply({ state: 'searching' });
  }
  var g = grid();
  if (g) {
    var made = records(g), list = made.list, total = null, groups = {}, order = [];
    if (!list.length) { return reply({ state: 'empty', message: made.message }); }
    list.forEach(function (r) {
      if (r.points === null) { return; }
      total = (total || 0) + r.points;
      if (r.category) { if (!(r.category in groups)) { groups[r.category] = 0; order.push(r.category); } groups[r.category] += r.points; }
    });
    return reply({ state: 'results', total: total, records: list, categories: order.map(function (k) { return { name: k, points: groups[k] }; }) });
  }
  var body = docs().map(function (d) { return text(d.body); }).join(' ');
  var said = /no (matching|record|data|result)[^.]*/i.exec(body);
  if (Date.now() - W.at > 3000 && said) { return reply({ state: 'empty', message: clean(said[0]) }); }
  return reply({ state: 'searching' });
})()
"""#


// MARK: - PEARLS

/// The five parts of NP's CCA scheme (the toggles on NPal's "Inquire CCA Records" page).
private enum Pearl: CaseIterable {
    case participation, enrichment, achievement, leadership, service

    var code: String {
        switch self {
        case .participation: return "P"
        case .enrichment: return "E"
        case .achievement: return "AR"
        case .leadership: return "L"
        case .service: return "S"
        }
    }

    var shortName: String {
        switch self {
        case .participation: return "Participation"
        case .enrichment: return "Enrichment"
        case .achievement: return "Achievement"
        case .leadership: return "Leadership"
        case .service: return "Service"
        }
    }

    var fullName: String {
        self == .achievement ? "Achievement and/or Representation" : shortName
    }

    var color: UIColor {
        switch self {
        case .participation: return .systemBlue
        case .enrichment: return .systemTeal
        case .achievement: return .systemPurple
        case .leadership: return .systemPink
        case .service: return .systemGreen
        }
    }

    /// "Participation", "P - Participation", "P", "Community Service" … → its part, if it is one.
    static func from(_ raw: String) -> Pearl? {
        let text = raw.trimmingCharacters(in: .whitespaces).lowercased()
        if text.isEmpty { return nil }
        if text == "ar" || text.hasPrefix("ar ") || text.hasPrefix("ar-")
            || text.contains("achievement") || text.contains("representation") { return .achievement }
        if text.contains("particip") || text == "p" || text.hasPrefix("p -") || text.hasPrefix("p-") { return .participation }
        if text.contains("enrich") || text == "e" || text.hasPrefix("e -") || text.hasPrefix("e-") { return .enrichment }
        if text.contains("leader") || text == "l" || text.hasPrefix("l -") || text.hasPrefix("l-") { return .leadership }
        if text.contains("service") || text.contains("community") || text == "s"
            || text.hasPrefix("s -") || text.hasPrefix("s-") { return .service }
        return nil
    }
}

struct CcaRecord {
    let title: String
    let detail: String
    let points: Double?
    let category: String
}

/// "3" for a whole number, "2.5" otherwise.
private func ccaNumber(_ value: Double) -> String {
    value == value.rounded() ? String(Int(value)) : String(format: "%.1f", value)
}

// MARK: - Keeping the Microsoft sign-in

/// The school signs people in through Microsoft. WebKit forgets a sign-in that was not made
/// "persistent" when the app is closed, which means signing in again on every visit. After a good
/// visit the Microsoft cookies are kept here (in the Keychain, on this iPhone only) and put back
/// the next time the jar has none.
private enum CcaIdentityVault {
    private static let service = "com.apprewrite.npgo.cca-identity"
    private static let hosts = ["login.microsoftonline.com", "login.live.com"]

    static func isIdentity(_ cookie: HTTPCookie) -> Bool {
        let domain = cookie.domain.trimmingCharacters(in: CharacterSet(charactersIn: ".")).lowercased()
        return hosts.contains { domain == $0 || domain.hasSuffix("." + $0) }
    }

    /// Is a Microsoft sign-in cookie in the jar already?
    static func hasSignIn(_ cookies: [HTTPCookie]) -> Bool {
        cookies.contains { isIdentity($0) && $0.name.uppercased().hasPrefix("ESTSAUTH") }
    }

    static func save(_ cookies: [HTTPCookie]) {
        let kept = cookies.filter { isIdentity($0) && ($0.expiresDate == nil || $0.expiresDate! > Date()) }
        guard hasSignIn(kept) else { return }
        let items: [[String: Any]] = kept.compactMap { cookie in
            guard let properties = cookie.properties else { return nil }
            var item: [String: Any] = [:]
            for (key, value) in properties { item[key.rawValue] = value }
            return item
        }
        guard let data = try? PropertyListSerialization.data(fromPropertyList: items, format: .binary, options: 0) else { return }
        let base: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: "microsoft",
        ]
        SecItemDelete(base as CFDictionary)
        var add = base
        add[kSecValueData as String] = data
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(add as CFDictionary, nil)
    }

    static func load() -> [HTTPCookie] {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: "microsoft",
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess,
              let data = found as? Data,
              let items = (try? PropertyListSerialization.propertyList(from: data, options: [], format: nil)) as? [[String: Any]]
        else { return [] }
        return items.compactMap { item in
            var properties: [HTTPCookiePropertyKey: Any] = [:]
            for (key, value) in item { properties[HTTPCookiePropertyKey(rawValue: key)] = value }
            // A cookie that had no end date lived for one visit; give it a week.
            if properties[.expires] == nil && properties[.maximumAge] == nil {
                properties[.expires] = Date(timeIntervalSinceNow: 7 * 86_400)
            }
            guard let cookie = HTTPCookie(properties: properties),
                  cookie.expiresDate.map({ $0 > Date() }) ?? true else { return nil }
            return cookie
        }
    }

    static func forget() {
        SecItemDelete([
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: "microsoft",
        ] as CFDictionary)
    }
}

// MARK: - Views

private final class GradientView: UIView {
    override class var layerClass: AnyClass { CAGradientLayer.self }

    func set(colors: [UIColor]) {
        guard let layer = layer as? CAGradientLayer else { return }
        layer.colors = colors.map { $0.cgColor }
        layer.startPoint = CGPoint(x: 0, y: 0)
        layer.endPoint = CGPoint(x: 1, y: 1)
    }
}

private final class CcaCell: UITableViewCell {
    private let badge = UILabel()
    private let titleLabel = UILabel()
    private let detailLabel = UILabel()
    private let pill = UIView()
    private let pillLabel = UILabel()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none

        badge.font = .systemFont(ofSize: 14, weight: .bold)
        badge.textAlignment = .center
        badge.layer.cornerRadius = 20
        badge.layer.masksToBounds = true
        badge.translatesAutoresizingMaskIntoConstraints = false

        titleLabel.font = .systemFont(ofSize: 16, weight: .semibold)
        titleLabel.numberOfLines = 0
        detailLabel.font = .systemFont(ofSize: 13)
        detailLabel.textColor = .secondaryLabel
        detailLabel.numberOfLines = 0
        let texts = UIStackView(arrangedSubviews: [titleLabel, detailLabel])
        texts.axis = .vertical
        texts.spacing = 2
        texts.translatesAutoresizingMaskIntoConstraints = false

        pill.backgroundColor = UIColor.systemOrange.withAlphaComponent(0.16)
        pill.layer.cornerRadius = 12
        pill.translatesAutoresizingMaskIntoConstraints = false
        pillLabel.font = .systemFont(ofSize: 14, weight: .bold)
        pillLabel.textColor = .systemOrange
        pillLabel.translatesAutoresizingMaskIntoConstraints = false
        pill.addSubview(pillLabel)
        pill.setContentHuggingPriority(.required, for: .horizontal)
        pill.setContentCompressionResistancePriority(.required, for: .horizontal)

        contentView.addSubview(badge)
        contentView.addSubview(texts)
        contentView.addSubview(pill)
        NSLayoutConstraint.activate([
            badge.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 16),
            badge.centerYAnchor.constraint(equalTo: contentView.centerYAnchor),
            badge.widthAnchor.constraint(equalToConstant: 40),
            badge.heightAnchor.constraint(equalToConstant: 40),

            texts.leadingAnchor.constraint(equalTo: badge.trailingAnchor, constant: 12),
            texts.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 12),
            texts.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -12),
            texts.trailingAnchor.constraint(equalTo: pill.leadingAnchor, constant: -10),

            pill.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -16),
            pill.centerYAnchor.constraint(equalTo: contentView.centerYAnchor),
            pillLabel.topAnchor.constraint(equalTo: pill.topAnchor, constant: 4),
            pillLabel.bottomAnchor.constraint(equalTo: pill.bottomAnchor, constant: -4),
            pillLabel.leadingAnchor.constraint(equalTo: pill.leadingAnchor, constant: 10),
            pillLabel.trailingAnchor.constraint(equalTo: pill.trailingAnchor, constant: -10),
            contentView.heightAnchor.constraint(greaterThanOrEqualToConstant: 64),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    func configure(_ record: CcaRecord) {
        let pearl = Pearl.from(record.category)
        let color = pearl?.color ?? .systemGray
        badge.text = pearl?.code ?? "•"
        badge.textColor = color
        badge.backgroundColor = color.withAlphaComponent(0.16)
        titleLabel.text = record.title
        detailLabel.text = record.detail
        detailLabel.isHidden = record.detail.isEmpty
        if let points = record.points {
            pillLabel.text = "+\(ccaNumber(points))"
            pill.isHidden = false
        } else {
            pill.isHidden = true
        }
    }
}

// MARK: - The page

final class CcaPointsViewController: UIViewController, WKNavigationDelegate, WKUIDelegate,
    UITableViewDataSource
{
    private let startUrl: URL
    private var webView: WKWebView!
    private let table = UITableView(frame: .zero, style: .insetGrouped)
    private let spinner = UIActivityIndicatorView(style: .large)
    private let statusIcon = UIImageView()
    private let statusLabel = UILabel()
    private let retryButton = UIButton(type: .system)
    private let originalButton = UIButton(type: .system)
    private var pollTimer: Timer?
    private var startedAt = Date()
    private var finished = false
    private var loadStarted = false
    private var records: [CcaRecord] = []

    private let host = "npalstudent.np.edu.sg"

    init(url: URL) {
        startUrl = url
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    deinit {
        pollTimer?.invalidate()
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemGroupedBackground

        let config = WKWebViewConfiguration()
        config.websiteDataStore = WKWebsiteDataStore.default()
        config.defaultWebpagePreferences.allowsContentJavaScript = true
        webView = WKWebView(frame: .zero, configuration: config)
        webView.customUserAgent = npalUserAgent()
        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.translatesAutoresizingMaskIntoConstraints = false

        let header = UIView()
        header.backgroundColor = .secondarySystemBackground
        header.translatesAutoresizingMaskIntoConstraints = false

        let titleLabel = UILabel()
        titleLabel.text = "CCA Points"
        titleLabel.font = .systemFont(ofSize: 17, weight: .semibold)
        titleLabel.translatesAutoresizingMaskIntoConstraints = false

        func button(_ symbol: String, _ label: String, _ action: Selector) -> UIButton {
            let b = UIButton(type: .system)
            b.setImage(UIImage(systemName: symbol), for: .normal)
            b.accessibilityLabel = label
            b.addTarget(self, action: action, for: .touchUpInside)
            b.translatesAutoresizingMaskIntoConstraints = false
            return b
        }
        let closeButton = button("xmark", "Close", #selector(closeTapped))
        let refreshButton = button("arrow.clockwise", "Refresh", #selector(refreshTapped))

        table.dataSource = self
        table.allowsSelection = false
        table.isHidden = true
        table.backgroundColor = .clear
        table.separatorInset = UIEdgeInsets(top: 0, left: 68, bottom: 0, right: 0)
        table.translatesAutoresizingMaskIntoConstraints = false
        let refresh = UIRefreshControl()
        refresh.addTarget(self, action: #selector(refreshTapped), for: .valueChanged)
        table.refreshControl = refresh

        spinner.hidesWhenStopped = true
        spinner.translatesAutoresizingMaskIntoConstraints = false

        statusIcon.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: 44, weight: .regular)
        statusIcon.tintColor = .tertiaryLabel
        statusIcon.contentMode = .scaleAspectFit
        statusIcon.isHidden = true
        statusIcon.translatesAutoresizingMaskIntoConstraints = false

        statusLabel.textColor = .secondaryLabel
        statusLabel.font = .systemFont(ofSize: 15)
        statusLabel.textAlignment = .center
        statusLabel.numberOfLines = 0
        statusLabel.translatesAutoresizingMaskIntoConstraints = false

        retryButton.setTitle("Try again", for: .normal)
        retryButton.addTarget(self, action: #selector(refreshTapped), for: .touchUpInside)
        retryButton.isHidden = true
        retryButton.translatesAutoresizingMaskIntoConstraints = false

        originalButton.setTitle("Open the original page", for: .normal)
        originalButton.addTarget(self, action: #selector(originalTapped), for: .touchUpInside)
        originalButton.isHidden = true
        originalButton.translatesAutoresizingMaskIntoConstraints = false

        header.addSubview(titleLabel)
        header.addSubview(closeButton)
        header.addSubview(refreshButton)
        // The web view sits underneath: it is nearly invisible while it reads, shown for a sign-in.
        view.addSubview(webView)
        view.addSubview(table)
        view.addSubview(spinner)
        view.addSubview(statusIcon)
        view.addSubview(statusLabel)
        view.addSubview(retryButton)
        view.addSubview(originalButton)
        view.addSubview(header)

        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: safe.topAnchor),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            header.heightAnchor.constraint(equalToConstant: 48),

            titleLabel.leadingAnchor.constraint(equalTo: header.leadingAnchor, constant: 16),
            titleLabel.centerYAnchor.constraint(equalTo: header.centerYAnchor),

            closeButton.trailingAnchor.constraint(equalTo: header.trailingAnchor, constant: -8),
            closeButton.centerYAnchor.constraint(equalTo: header.centerYAnchor),
            closeButton.widthAnchor.constraint(equalToConstant: 40),
            closeButton.heightAnchor.constraint(equalToConstant: 40),

            refreshButton.trailingAnchor.constraint(equalTo: closeButton.leadingAnchor, constant: -2),
            refreshButton.centerYAnchor.constraint(equalTo: header.centerYAnchor),
            refreshButton.widthAnchor.constraint(equalToConstant: 40),
            refreshButton.heightAnchor.constraint(equalToConstant: 40),

            webView.topAnchor.constraint(equalTo: header.bottomAnchor),
            webView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            webView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            webView.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            table.topAnchor.constraint(equalTo: header.bottomAnchor),
            table.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            table.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            table.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            spinner.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            spinner.centerYAnchor.constraint(equalTo: view.centerYAnchor, constant: -50),

            statusIcon.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            statusIcon.centerYAnchor.constraint(equalTo: view.centerYAnchor, constant: -50),

            statusLabel.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 24),
            statusLabel.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -24),
            statusLabel.topAnchor.constraint(equalTo: spinner.bottomAnchor, constant: 18),

            retryButton.topAnchor.constraint(equalTo: statusLabel.bottomAnchor, constant: 12),
            retryButton.centerXAnchor.constraint(equalTo: view.centerXAnchor),

            originalButton.topAnchor.constraint(equalTo: retryButton.bottomAnchor, constant: 8),
            originalButton.centerXAnchor.constraint(equalTo: view.centerXAnchor),
        ])

        start()
    }

    // MARK: Reading the page

    private func start() {
        finished = false
        loadStarted = false
        startedAt = Date()
        records = []
        table.isHidden = true
        table.refreshControl?.endRefreshing()
        retryButton.isHidden = true
        originalButton.isHidden = true
        statusIcon.isHidden = true
        statusLabel.text = "Loading your CCA records…"
        statusLabel.isHidden = false
        spinner.startAnimating()
        setSignIn(false)
        pollTimer?.invalidate()
        pollTimer = Timer.scheduledTimer(withTimeInterval: 0.8, repeats: true) { [weak self] _ in
            self?.poll()
        }
        // Put the saved Microsoft sign-in back if the jar has lost it, then look.
        let store = webView.configuration.websiteDataStore.httpCookieStore
        store.getAllCookies { [weak self] cookies in
            guard let self else { return }
            let restore = CcaIdentityVault.hasSignIn(cookies) ? [] : CcaIdentityVault.load()
            let group = DispatchGroup()
            for cookie in restore {
                group.enter()
                store.setCookie(cookie) { group.leave() }
            }
            group.notify(queue: .main) { [weak self] in
                guard let self else { return }
                // A new look starts with a new press of Search.
                self.webView.evaluateJavaScript("try { sessionStorage.removeItem('npCcaClickedAt'); } catch (e) {}", completionHandler: nil)
                self.loadStarted = true
                self.webView.load(URLRequest(url: self.startUrl))
            }
        }
    }

    /// Show the web view (for the school's sign-in) or put it back out of sight.
    private func setSignIn(_ needed: Bool) {
        webView.alpha = needed ? 1 : 0.01
        webView.isUserInteractionEnabled = needed
        if needed {
            spinner.stopAnimating()
            statusLabel.isHidden = true
            statusIcon.isHidden = true
            table.isHidden = true
        } else if !finished {
            spinner.startAnimating()
            statusLabel.isHidden = false
        }
    }

    private func poll() {
        guard !finished, loadStarted, !webView.isLoading else { return }
        let current = webView.url?.host?.lowercased() ?? ""
        if !current.isEmpty && current != host {
            // The school's sign-in page (Microsoft): the person signs in here; the clock waits.
            setSignIn(true)
            startedAt = Date()
            // "Stay signed in?": yes, so the sign-in lasts (the person is already signing in).
            webView.evaluateJavaScript("""
            (function () {
              var ask = document.getElementById('KmsiDescription'), yes = document.getElementById('idSIButton9');
              if (ask && yes && (yes.offsetWidth || yes.offsetHeight)) { yes.click(); }
            })()
            """, completionHandler: nil)
            return
        }
        setSignIn(false)
        if Date().timeIntervalSince(startedAt) > 60 {
            fail("Your CCA records could not be read from NPal Student.")
            return
        }
        webView.evaluateJavaScript(ccaDriverScript) { [weak self] result, _ in
            guard let self, !self.finished,
                  let json = result as? String,
                  let data = json.data(using: .utf8),
                  let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
            else { return }
            switch object["state"] as? String {
            case "results": self.show(object)
            case "empty": self.showEmpty(object["message"] as? String ?? "")
            default: break
            }
        }
    }

    /// The sign-in worked: keep it for next time.
    private func keepSignIn() {
        webView.configuration.websiteDataStore.httpCookieStore.getAllCookies { cookies in
            CcaIdentityVault.save(cookies)
        }
    }

    private func show(_ object: [String: Any]) {
        let list = (object["records"] as? [[String: Any]] ?? []).map { item in
            CcaRecord(
                title: item["title"] as? String ?? "",
                detail: item["detail"] as? String ?? "",
                points: (item["points"] as? NSNumber)?.doubleValue,
                category: item["category"] as? String ?? ""
            )
        }
        guard !list.isEmpty else { return }
        finished = true
        pollTimer?.invalidate()
        keepSignIn()
        records = list
        let total = (object["total"] as? NSNumber)?.doubleValue
        table.tableHeaderView = summaryView(total: total, records: list)
        table.reloadData()
        table.refreshControl?.endRefreshing()
        spinner.stopAnimating()
        statusLabel.isHidden = true
        statusIcon.isHidden = true
        table.alpha = 0
        table.isHidden = false
        UIView.animate(withDuration: 0.25) { self.table.alpha = 1 }
    }

    private func showEmpty(_ message: String) {
        keepSignIn()
        let said = message.isEmpty ? "" : "\nNPal said: \u{201C}\(message)\u{201D}."
        fail("No CCA records were found.\(said)", retry: true, symbol: "tray")
    }

    private func fail(_ message: String, retry: Bool = true, symbol: String = "exclamationmark.triangle") {
        finished = true
        pollTimer?.invalidate()
        table.refreshControl?.endRefreshing()
        spinner.stopAnimating()
        table.isHidden = true
        statusIcon.image = UIImage(systemName: symbol)
        statusIcon.isHidden = false
        statusLabel.text = message
        statusLabel.isHidden = false
        retryButton.isHidden = !retry
        originalButton.isHidden = false
    }

    // MARK: Summary

    private func summaryView(total: Double?, records: [CcaRecord]) -> UIView {
        let container = UIView()

        let card = GradientView()
        card.set(colors: [UIColor(red: 1.0, green: 0.62, blue: 0.1, alpha: 1), UIColor(red: 1.0, green: 0.36, blue: 0.22, alpha: 1)])
        card.layer.cornerRadius = 24
        card.layer.masksToBounds = true
        card.translatesAutoresizingMaskIntoConstraints = false

        let caption = UILabel()
        caption.text = total == nil ? "CCA RECORDS" : "TOTAL CCA POINTS"
        caption.font = .systemFont(ofSize: 12, weight: .semibold)
        caption.textColor = UIColor.white.withAlphaComponent(0.85)

        let big = UILabel()
        big.text = total.map(ccaNumber) ?? String(records.count)
        big.font = .systemFont(ofSize: 64, weight: .bold)
        big.textColor = .white

        let sub = UILabel()
        sub.text = records.count == 1 ? "from 1 activity" : "from \(records.count) activities"
        sub.font = .systemFont(ofSize: 14, weight: .medium)
        sub.textColor = UIColor.white.withAlphaComponent(0.9)

        let cardStack = UIStackView(arrangedSubviews: [caption, big, sub])
        cardStack.axis = .vertical
        cardStack.alignment = .leading
        cardStack.spacing = 2
        cardStack.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(cardStack)

        // One chip per part of PEARLS, with the points earned in it.
        var sums: [Pearl: Double] = [:]
        for record in records {
            if let pearl = Pearl.from(record.category), let points = record.points {
                sums[pearl, default: 0] += points
            }
        }
        let chips = UIStackView()
        chips.axis = .horizontal
        chips.distribution = .fillEqually
        chips.spacing = 8
        chips.translatesAutoresizingMaskIntoConstraints = false
        for pearl in Pearl.allCases {
            chips.addArrangedSubview(chip(for: pearl, points: sums[pearl] ?? 0))
        }

        let heading = UILabel()
        heading.text = "ACTIVITIES"
        heading.font = .systemFont(ofSize: 13, weight: .semibold)
        heading.textColor = .secondaryLabel
        heading.translatesAutoresizingMaskIntoConstraints = false

        container.addSubview(card)
        container.addSubview(chips)
        container.addSubview(heading)
        NSLayoutConstraint.activate([
            card.topAnchor.constraint(equalTo: container.topAnchor, constant: 8),
            card.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: 16),
            card.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -16),

            cardStack.topAnchor.constraint(equalTo: card.topAnchor, constant: 20),
            cardStack.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -20),
            cardStack.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 22),
            cardStack.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -22),

            chips.topAnchor.constraint(equalTo: card.bottomAnchor, constant: 12),
            chips.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: 16),
            chips.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -16),

            heading.topAnchor.constraint(equalTo: chips.bottomAnchor, constant: 22),
            heading.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: 32),
            heading.bottomAnchor.constraint(equalTo: container.bottomAnchor, constant: -6),
        ])
        let width = UIScreen.main.bounds.width
        let height = container.systemLayoutSizeFitting(
            CGSize(width: width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        ).height
        container.frame = CGRect(x: 0, y: 0, width: width, height: height)
        return container
    }

    private func chip(for pearl: Pearl, points: Double) -> UIView {
        let box = UIView()
        box.backgroundColor = .secondarySystemGroupedBackground
        box.layer.cornerRadius = 14
        box.isAccessibilityElement = true
        box.accessibilityLabel = "\(pearl.fullName), \(ccaNumber(points)) points"

        let code = UILabel()
        code.text = pearl.code
        code.font = .systemFont(ofSize: 13, weight: .heavy)
        code.textColor = pearl.color

        let value = UILabel()
        value.text = ccaNumber(points)
        value.font = .systemFont(ofSize: 20, weight: .bold)
        value.textColor = points > 0 ? .label : .tertiaryLabel

        let name = UILabel()
        name.text = pearl.shortName
        name.font = .systemFont(ofSize: 9, weight: .medium)
        name.textColor = .secondaryLabel
        name.adjustsFontSizeToFitWidth = true
        name.minimumScaleFactor = 0.7

        let stack = UIStackView(arrangedSubviews: [code, value, name])
        stack.axis = .vertical
        stack.alignment = .center
        stack.spacing = 1
        stack.translatesAutoresizingMaskIntoConstraints = false
        box.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: box.topAnchor, constant: 10),
            stack.bottomAnchor.constraint(equalTo: box.bottomAnchor, constant: -10),
            stack.leadingAnchor.constraint(equalTo: box.leadingAnchor, constant: 2),
            stack.trailingAnchor.constraint(equalTo: box.trailingAnchor, constant: -2),
        ])
        return box
    }

    // MARK: Actions

    @objc private func closeTapped() {
        pollTimer?.invalidate()
        dismiss(animated: true)
    }

    @objc private func refreshTapped() {
        start()
    }

    @objc private func originalTapped() {
        present(NpalPageViewController(url: startUrl, title: "CCA Points"), animated: true)
    }

    // MARK: UITableViewDataSource

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        records.count
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "cca") as? CcaCell
            ?? CcaCell(style: .default, reuseIdentifier: "cca")
        cell.configure(records[indexPath.row])
        return cell
    }

    // MARK: WKUIDelegate

    func webView(
        _ webView: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if navigationAction.targetFrame == nil { webView.load(navigationAction.request) }
        return nil
    }
}
