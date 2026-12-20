import UIKit
import Security
import WebKit
import SafariServices

// CCA Points, a page of the app (pushed like Exam Results). NPal Student, the school's portal, keeps
// the records: this page loads "Inquire CCA Records" in a web view nobody sees, presses Search, reads
// the table that comes back and draws it natively. The web view shares the app's sign-in; only when
// the school asks for a sign-in is it shown, so it can be done, and then it is hidden again.

/// Runs in the NPal page, again and again until it has an answer. It presses "Search" once, reads
/// the biggest table that then shows (headers from <th>, rows from <td>) and works out each record's
/// title, role, term, points and component. It answers with JSON: { state, total, records, categories }.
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
    var term = find(/term|year|sem/);
    var p = find(/point|pts/);
    if (p < 0) {
      for (var c = n - 1; c >= 0 && p < 0; c--) {
        if (c === term) { continue; }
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
        if (k === p || k === cat || k === term) { continue; }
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
      var role = [];
      for (var k = 0; k < r.length; k++) {
        var v = clean(r[k]);
        if (k !== t && k !== p && k !== cat && k !== term && v && num(v) === null) { role.push(v); }
      }
      out.push({
        title: title, role: role.join(' \u00b7 '), points: p >= 0 ? num(r[p]) : null,
        category: cat >= 0 ? clean(r[cat]) : '', term: term >= 0 ? clean(r[term]) : ''
      });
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
    let role: String
    let category: String
    let term: String
    let points: Double?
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
    private static let service = "com.apprewrite.npgo.cca-identity2"
    /// The first version of the vault (it also held school cookies, which piled up).
    private static let oldService = "com.apprewrite.npgo.cca-identity"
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

    /// Drop the first version's saved cookies for good.
    static func dropOldVault() {
        SecItemDelete([
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: oldService,
            kSecAttrAccount as String: "microsoft",
        ] as CFDictionary)
    }

    static func forget() {
        SecItemDelete([
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: "microsoft",
        ] as CFDictionary)
    }
}


// MARK: - Look

private func ccaPadded(_ value: Double) -> String {
    value == value.rounded() ? String(format: "%03d", Int(value)) : ccaNumber(value)
}

private func ccaShade(_ color: UIColor, _ factor: CGFloat) -> UIColor {
    var hue: CGFloat = 0, saturation: CGFloat = 0, brightness: CGFloat = 0, alpha: CGFloat = 0
    guard color.getHue(&hue, saturation: &saturation, brightness: &brightness, alpha: &alpha) else { return color }
    return UIColor(hue: hue, saturation: saturation, brightness: max(0, min(1, brightness * factor)), alpha: alpha)
}

/// White or black, whichever reads better on `color`.
private func ccaInk(on color: UIColor) -> UIColor {
    var red: CGFloat = 0, green: CGFloat = 0, blue: CGFloat = 0, alpha: CGFloat = 0
    guard color.getRed(&red, green: &green, blue: &blue, alpha: &alpha) else { return .white }
    return (0.299 * red + 0.587 * green + 0.114 * blue) > 0.62 ? .black : .white
}

/// A rounded card with a colour that shades from one corner to the other.
private final class CcaCard: UIView {
    override class var layerClass: AnyClass { CAGradientLayer.self }

    let captionLabel = UILabel()
    let numberLabel = UILabel()
    let noteLabel = UILabel()
    private let iconView = UIImageView()

    init(symbol: String) {
        super.init(frame: .zero)
        layer.cornerRadius = 20
        layer.masksToBounds = true
        if let gradient = layer as? CAGradientLayer {
            gradient.startPoint = CGPoint(x: 0, y: 0)
            gradient.endPoint = CGPoint(x: 1, y: 1)
        }

        captionLabel.font = .systemFont(ofSize: 13, weight: .semibold)
        numberLabel.font = .systemFont(ofSize: 56, weight: .bold)
        numberLabel.adjustsFontSizeToFitWidth = true
        numberLabel.minimumScaleFactor = 0.5
        noteLabel.font = .systemFont(ofSize: 14, weight: .medium)
        noteLabel.numberOfLines = 0

        iconView.image = UIImage(systemName: symbol)
        iconView.contentMode = .scaleAspectFit
        iconView.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: 54, weight: .regular)
        iconView.setContentHuggingPriority(.required, for: .horizontal)

        let texts = UIStackView(arrangedSubviews: [captionLabel, numberLabel, noteLabel])
        texts.axis = .vertical
        texts.spacing = 2
        let row = UIStackView(arrangedSubviews: [texts, iconView])
        row.axis = .horizontal
        row.alignment = .center
        row.spacing = 12
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 20),
            row.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -20),
            row.topAnchor.constraint(equalTo: topAnchor, constant: 16),
            row.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -16),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func paint(_ color: UIColor) {
        let ink = ccaInk(on: color)
        (layer as? CAGradientLayer)?.colors = [color.cgColor, ccaShade(color, 0.72).cgColor]
        captionLabel.textColor = ink.withAlphaComponent(0.85)
        numberLabel.textColor = ink
        noteLabel.textColor = ink.withAlphaComponent(0.85)
        iconView.tintColor = ink.withAlphaComponent(0.35)
    }
}

/// A row of small pills, one per term ("All" first), shown only when there is more than one term.
private final class CcaTermChips: UIScrollView {
    private let stack = UIStackView()
    var onPick: ((String?) -> Void)?

    override init(frame: CGRect) {
        super.init(frame: frame)
        showsHorizontalScrollIndicator = false
        stack.axis = .horizontal
        stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: contentLayoutGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: contentLayoutGuide.trailingAnchor),
            stack.topAnchor.constraint(equalTo: contentLayoutGuide.topAnchor),
            stack.bottomAnchor.constraint(equalTo: contentLayoutGuide.bottomAnchor),
            stack.heightAnchor.constraint(equalTo: frameLayoutGuide.heightAnchor),
            heightAnchor.constraint(equalToConstant: 34),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func show(terms: [String], selected: String?, color: UIColor) {
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let entries: [(String, String?)] = [("All", nil)] + terms.map { ($0, Optional($0)) }
        for (title, value) in entries {
            let on = value == selected
            var configuration = UIButton.Configuration.filled()
            configuration.cornerStyle = .capsule
            configuration.title = title
            configuration.baseBackgroundColor = on ? color : UIColor.secondarySystemFill
            configuration.baseForegroundColor = on ? ccaInk(on: color) : UIColor.label
            let button = UIButton(configuration: configuration, primaryAction: UIAction { [weak self] _ in
                Haptics.light()
                self?.onPick?(value)
            })
            stack.addArrangedSubview(button)
        }
    }
}

/// One activity (or one part of PEARLS): a bold title, two small lines and the points on the right.
private final class CcaCell: UITableViewCell {
    private let titleLabel = UILabel()
    private let roleIcon = UIImageView(image: UIImage(systemName: "person.fill"))
    private let roleLabel = UILabel()
    private let tagIcon = UIImageView(image: UIImage(systemName: "tag.fill"))
    private let tagLabel = UILabel()
    private let roleRow = UIStackView()
    private let tagRow = UIStackView()
    private let pointsLabel = UILabel()
    private let unitLabel = UILabel()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        for item in [roleIcon, roleLabel] { roleRow.addArrangedSubview(item) }
        for item in [tagIcon, tagLabel] { tagRow.addArrangedSubview(item) }
        selectionStyle = .none

        titleLabel.font = .systemFont(ofSize: 17, weight: .bold)
        titleLabel.numberOfLines = 0
        for label in [roleLabel, tagLabel] {
            label.font = .systemFont(ofSize: 14)
            label.textColor = .secondaryLabel
            label.numberOfLines = 0
        }
        for icon in [roleIcon, tagIcon] {
            icon.tintColor = .secondaryLabel
            icon.contentMode = .scaleAspectFit
            icon.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: 12, weight: .regular)
            icon.setContentHuggingPriority(.required, for: .horizontal)
            icon.widthAnchor.constraint(equalToConstant: 16).isActive = true
        }
        for row in [roleRow, tagRow] {
            row.axis = .horizontal
            row.spacing = 6
            row.alignment = .firstBaseline
        }
        pointsLabel.font = .systemFont(ofSize: 30, weight: .bold)
        pointsLabel.textAlignment = .right
        unitLabel.font = .systemFont(ofSize: 12, weight: .medium)
        unitLabel.textColor = .secondaryLabel
        unitLabel.textAlignment = .right
        unitLabel.text = "Points"

        let texts = UIStackView(arrangedSubviews: [titleLabel, roleRow, tagRow])
        texts.axis = .vertical
        texts.spacing = 5
        let points = UIStackView(arrangedSubviews: [pointsLabel, unitLabel])
        points.axis = .vertical
        points.alignment = .trailing
        points.setContentCompressionResistancePriority(.required, for: .horizontal)
        points.setContentHuggingPriority(.required, for: .horizontal)
        let row = UIStackView(arrangedSubviews: [texts, points])
        row.axis = .horizontal
        row.alignment = .center
        row.spacing = 12
        row.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.trailingAnchor),
            row.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 14),
            row.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -14),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(
        title: String, role: String, tag: String, tagSymbol: String = "tag.fill",
        tagColor: UIColor = .secondaryLabel, roleSymbol: String = "person.fill",
        roleColor: UIColor = .secondaryLabel, points: String, theme: NativeSettingsTheme
    ) {
        roleIcon.image = UIImage(systemName: roleSymbol)
        roleIcon.tintColor = roleColor
        titleLabel.text = title
        roleLabel.text = role
        roleRow.isHidden = role.isEmpty
        tagLabel.text = tag
        tagRow.isHidden = tag.isEmpty
        tagIcon.image = UIImage(systemName: tagSymbol)
        tagIcon.tintColor = tagColor
        pointsLabel.text = points
        pointsLabel.textColor = theme.primary
        unitLabel.isHidden = points.isEmpty
        backgroundColor = theme.surface
    }
}

// MARK: - The page

private enum CcaState {
    case loading, signIn, ready, failed
}

/// Cookies that pile up on Microsoft's and NPal's addresses end in "Bad Request - Request Too Long"
/// (the browser sends all of them with every request). These helpers count them and clear them.
private enum CcaCookies {
    private static let appCookieNames = Set(["nr1users", "nr2users", "asp.net_sessionid", "users.sid"])

    /// Cookies sent to Microsoft's sign-in or to NPal. The NPGo site's own cookies are never touched.
    static func isSignInCookie(_ cookie: HTTPCookie) -> Bool {
        let domain = cookie.domain.trimmingCharacters(in: CharacterSet(charactersIn: ".")).lowercased()
        if domain == "osapps.np.edu.sg" || appCookieNames.contains(cookie.name.lowercased()) { return false }
        let known = ["microsoftonline.com", "login.live.com", "microsoft.com", "npalstudent.np.edu.sg"]
        if known.contains(where: { domain == $0 || domain.hasSuffix("." + $0) }) { return true }
        return domain == "np.edu.sg"
    }

    /// True only when the cookies one address would be sent are really too many (a server turns a
    /// request away at about 16 KB of headers). Microsoft's normal sign-in is several KB spread over
    /// its addresses, so a low limit here wiped a good sign-in on every refresh and asked for the
    /// password again; the "Request Too Long" page itself is still caught after the fact.
    static func isBloated(_ cookies: [HTTPCookie]) -> Bool {
        let hosts = ["login.microsoftonline.com", "login.live.com", "npalstudent.np.edu.sg"]
        let mine = cookies.filter(isSignInCookie)
        return hosts.contains { host in
            let sent = mine.filter { cookie in
                let domain = cookie.domain.trimmingCharacters(in: CharacterSet(charactersIn: ".")).lowercased()
                return host == domain || host.hasSuffix("." + domain)
            }
            let bytes = sent.reduce(0) { $0 + $1.name.utf8.count + $1.value.utf8.count + 3 }
            return bytes > 12_000 || sent.count > 80
        }
    }

    static func clear(then done: @escaping () -> Void) {
        let store = WKWebsiteDataStore.default().httpCookieStore
        store.getAllCookies { cookies in
            let targets = cookies.filter(isSignInCookie)
            guard !targets.isEmpty else {
                done()
                return
            }
            let group = DispatchGroup()
            for cookie in targets {
                group.enter()
                store.delete(cookie) { group.leave() }
            }
            group.notify(queue: .main) { done() }
        }
    }
}

/// The last list, kept on the phone so the page opens at once and does not read NPal every time.
private enum CcaCache {
    private static var key: String {
        "npgo.cca.cache." + (UserDefaults.standard.string(forKey: "npgo.microsoftEmail") ?? "")
    }

    static func save(_ records: [CcaRecord]) {
        let list: [[String: Any]] = records.map { record in
            var item: [String: Any] = [
                "title": record.title, "role": record.role, "category": record.category, "term": record.term,
            ]
            if let points = record.points { item["points"] = points }
            return item
        }
        UserDefaults.standard.set(["at": Date().timeIntervalSince1970, "records": list], forKey: key)
    }

    static func load() -> (records: [CcaRecord], at: Date)? {
        guard let saved = UserDefaults.standard.dictionary(forKey: key),
              let at = saved["at"] as? TimeInterval,
              let list = saved["records"] as? [[String: Any]]
        else { return nil }
        let records = list.map { item in
            CcaRecord(
                title: (item["title"] as? String) ?? "",
                role: (item["role"] as? String) ?? "",
                category: (item["category"] as? String) ?? "",
                term: (item["term"] as? String) ?? "",
                points: (item["points"] as? NSNumber)?.doubleValue
            )
        }
        return (records, Date(timeIntervalSince1970: at))
    }
}

final class CcaPointsViewController: UIViewController, WKNavigationDelegate, UITableViewDataSource, UITableViewDelegate, SFSafariViewControllerDelegate {
    private static let pageURL = URL(string:
        "https://npalstudent.np.edu.sg/psc/student/EMPLOYEE/SA/c/NUI_FRAMEWORK.PT_AGSTARTPAGE_NUI.GBL"
        + "?CONTEXTIDPARAMS=TEMPLATE_ID%3aPTPPNONOPT&scname=ADMN_STUDENT_DEVELOPMENT"
        + "&PTPPB_GROUPLET_ID=Z_STUD_DEV&CRefName=ADMN_NAVCOLL_3&AJAXTRANSFER=Y")!
    private static let npalHost = "npalstudent.np.edu.sg"
    /// Microsoft's "Stay signed in?" question: yes, so the sign-in lasts.
    /// Microsoft's "Stay signed in?" question: yes, so the sign-in lasts. Everything else on the
    /// sign-in pages (passkey, password, codes) is left to the person.
    private static let staySignedIn = """
    (function(){var d=document.getElementById('KmsiDescription'),b=document.getElementById('idSIButton9');\
    if(d&&b){b.click();return 1;}return 0;})()
    """

    /// On Microsoft's passkey page: "Sign in another way", and on the list of ways: "Use my password".
    /// A passkey cannot run in an app's own web view, so this moves past it. Each page is moved on once;
    /// it answers 2 (chose the password) or 3 (opened the list of ways), 0 when it did nothing.
    private static let skipPasskey = #"""
    (function () {
      function clean(s) { return String(s === undefined || s === null ? '' : s).replace(/\s+/g, ' ').trim(); }
      if (window.__npMoved || !document.body) { return 0; }
      var body = clean(document.body.innerText);
      if (/enter password|forgot my password/i.test(body) && document.querySelector('input[type=password]')) { return 0; }
      function press(re) {
        var els = document.querySelectorAll('[role=button],[role=link],button,a,div,span,input[type=button]');
        var hit = null;
        for (var i = 0; i < els.length; i++) {
          var e = els[i], t = clean(e.innerText || e.value);
          if (re.test(t) && (!hit || t.length <= clean(hit.innerText || hit.value).length)) { hit = e; }
        }
        if (!hit) { return false; }
        var t2 = hit.closest ? hit.closest('[role=button],[role=link],button,a,input') : null;
        (t2 || hit).click();
        return true;
      }
      if (/choose a way to sign in/i.test(body)) {
        if (press(/^use my password$/i)) { window.__npMoved = true; return 2; }
        return 0;
      }
      if (/face, fingerprint, pin or security key/i.test(body)) {
        var other = document.getElementById('signInAnotherWay');
        if (other) { window.__npMoved = true; other.click(); return 3; }
        if (press(/^sign in another way$/i)) { window.__npMoved = true; return 3; }
      }
      return 0;
    })()
    """#

    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private let refresh = UIRefreshControl()
    private var webView: WKWebView?
    private var timer: Timer?

    private let header = UIView()
    private let pointsCard = CcaCard(symbol: "medal.fill")
    private let countCard = CcaCard(symbol: "list.bullet.rectangle.fill")
    private let segments = UISegmentedControl(items: ["Activities", "Components"])
    private let termChips = CcaTermChips()

    private let statusStack = UIStackView()
    private let spinner = UIActivityIndicatorView(style: .medium)
    private let statusLabel = UILabel()
    private let retryButton = UIButton(type: .system)

    private var state = CcaState.loading
    private var failReason = ""
    /// A refresh nobody asked for (the saved list was old): it never shows the sign-in page.
    private var silent = false
    private var updatedAt: Date?
    private var loaded = false
    private var records: [CcaRecord] = []
    private var selectedTerm: String?
    private var startedAt = Date()
    private var missedTicks = 0
    private var headerHeight: CGFloat = 0
    private var onNpalSince: Date?
    private var healed = false
    private static let tooLong = "(function(){var t=document.body?document.body.innerText:'';return /request (header )?too long|size of the request headers is too long/i.test(t);})()"
    private var retargeted = false
    private var lastHost = ""
    private var lastAnswer = ""
    private let reasonLabel = UILabel()
    // Over the school's sign-in page: passkeys cannot run inside an app's web view (iOS only lets
    // Safari do that), so a small button opens the portal in a Safari sheet to use one there.
    private let passkeyButton = UIButton(type: .system)
    private var showingSafari = false
    /// How many times the sign-in page was moved on by itself (past the passkey page); capped so a
    /// page that keeps coming back can never make it loop.
    private var autoSteps = 0

    init() {
        super.init(nibName: nil, bundle: nil)
        title = "CCA Points"
        navigationItem.largeTitleDisplayMode = .always
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    deinit {
        timer?.invalidate()
    }

    // MARK: Building the page

    override func viewDidLoad() {
        super.viewDidLoad()

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.dataSource = self
        tableView.delegate = self
        tableView.cellLayoutMarginsFollowReadableWidth = true
        tableView.allowsSelection = false
        tableView.keyboardDismissMode = .onDrag
        tableView.register(CcaCell.self, forCellReuseIdentifier: "cca")
        refresh.addTarget(self, action: #selector(pulled), for: .valueChanged)
        tableView.refreshControl = refresh
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.topAnchor.constraint(equalTo: view.topAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        setContentScrollView(tableView, for: .top)

        pointsCard.captionLabel.text = "TOTAL POINTS"
        countCard.captionLabel.text = "ACTIVITIES"
        segments.addTarget(self, action: #selector(segmentChanged), for: .valueChanged)
        segments.selectedSegmentIndex = 0
        termChips.onPick = { [weak self] term in
            self?.selectedTerm = term
            self?.render()
        }

        let stack = UIStackView(arrangedSubviews: [pointsCard, countCard, segments, termChips])
        stack.axis = .vertical
        stack.spacing = 14
        stack.translatesAutoresizingMaskIntoConstraints = false
        header.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: header.leadingAnchor, constant: 20),
            stack.trailingAnchor.constraint(equalTo: header.trailingAnchor, constant: -20),
            stack.topAnchor.constraint(equalTo: header.topAnchor, constant: 8),
            stack.bottomAnchor.constraint(equalTo: header.bottomAnchor, constant: -8),
        ])
        header.frame = CGRect(x: 0, y: 0, width: 320, height: 320)
        tableView.tableHeaderView = header

        spinner.hidesWhenStopped = true
        statusLabel.font = .systemFont(ofSize: 15)
        statusLabel.textColor = .secondaryLabel
        statusLabel.textAlignment = .center
        statusLabel.numberOfLines = 0
        retryButton.setTitle("Try again", for: .normal)
        retryButton.titleLabel?.font = .systemFont(ofSize: 17, weight: .semibold)
        retryButton.addTarget(self, action: #selector(retry), for: .touchUpInside)
        statusStack.axis = .vertical
        statusStack.alignment = .center
        statusStack.spacing = 14
        statusStack.addArrangedSubview(spinner)
        statusStack.addArrangedSubview(statusLabel)
        reasonLabel.font = .systemFont(ofSize: 12)
        reasonLabel.textColor = .tertiaryLabel
        reasonLabel.textAlignment = .center
        reasonLabel.numberOfLines = 0
        statusStack.addArrangedSubview(reasonLabel)
        statusStack.addArrangedSubview(retryButton)
        statusStack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(statusStack)
        NSLayoutConstraint.activate([
            statusStack.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            statusStack.centerYAnchor.constraint(equalTo: view.safeAreaLayoutGuide.centerYAnchor),
            statusStack.leadingAnchor.constraint(greaterThanOrEqualTo: view.leadingAnchor, constant: 32),
            statusStack.trailingAnchor.constraint(lessThanOrEqualTo: view.trailingAnchor, constant: -32),
        ])

        passkeyButton.setTitle(" Passkey in Safari", for: .normal)
        passkeyButton.setImage(UIImage(systemName: "key.fill"), for: .normal)
        passkeyButton.titleLabel?.font = .systemFont(ofSize: 14, weight: .semibold)
        passkeyButton.contentEdgeInsets = UIEdgeInsets(top: 7, left: 12, bottom: 7, right: 12)
        passkeyButton.layer.cornerRadius = 16
        passkeyButton.clipsToBounds = true
        passkeyButton.addTarget(self, action: #selector(openInSafari), for: .touchUpInside)
        passkeyButton.translatesAutoresizingMaskIntoConstraints = false
        passkeyButton.isHidden = true
        view.addSubview(passkeyButton)
        NSLayoutConstraint.activate([
            passkeyButton.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            passkeyButton.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
        ])

        if let saved = CcaCache.load() {
            // Show the last list at once. NPal is only read again when you pull down to refresh:
            // nothing reloads by itself (a reload can ask you to sign in again).
            records = saved.records
            updatedAt = saved.at
            loaded = true
            state = .ready
            render()
            applyStyle()
        } else {
            render()
            applyStyle()
            begin()
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        // A table header is not sized by Auto Layout on its own: measure it for this width.
        let width = tableView.bounds.width
        guard width > 0 else { return }
        let fitted = header.systemLayoutSizeFitting(
            CGSize(width: width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        ).height
        if abs(fitted - headerHeight) > 0.5 || header.frame.width != width {
            headerHeight = fitted
            header.frame = CGRect(x: 0, y: 0, width: width, height: fitted)
            tableView.tableHeaderView = header
        }
    }

    func applyStyle() {
        guard isViewLoaded else { return }
        let theme = NativeSettings.shared.theme
        view.backgroundColor = theme.background
        tableView.backgroundColor = theme.background
        tableView.separatorColor = theme.divider
        pointsCard.paint(theme.primary)
        countCard.paint(UIColor(red: 0.26, green: 0.31, blue: 0.45, alpha: 1))
        segments.selectedSegmentTintColor = theme.primary
        segments.setTitleTextAttributes(
            [.foregroundColor: ccaInk(on: theme.primary)], for: .selected
        )
        segments.setTitleTextAttributes([.foregroundColor: UIColor.label], for: .normal)
        retryButton.tintColor = theme.primary
        passkeyButton.backgroundColor = theme.primary
        passkeyButton.tintColor = ccaInk(on: theme.primary)
        passkeyButton.setTitleColor(ccaInk(on: theme.primary), for: .normal)
        tableView.reloadData()
    }

    // MARK: What is shown

    private var visibleRecords: [CcaRecord] {
        records.filter { record in
            selectedTerm == nil || record.term == selectedTerm
        }
    }

    private struct ComponentRow {
        let pearl: Pearl?
        let count: Int
        let points: Double
    }

    private var componentRows: [ComponentRow] {
        let inTerm = records.filter { selectedTerm == nil || $0.term == selectedTerm }
        var rows = Pearl.allCases.map { pearl -> ComponentRow in
            let mine = inTerm.filter { Pearl.from($0.category) == pearl }
            return ComponentRow(pearl: pearl, count: mine.count, points: mine.reduce(0) { $0 + ($1.points ?? 0) })
        }
        let others = inTerm.filter { Pearl.from($0.category) == nil }
        if !others.isEmpty {
            rows.append(ComponentRow(pearl: nil, count: others.count, points: others.reduce(0) { $0 + ($1.points ?? 0) }))
        }
        return rows
    }

    private func render() {
        let showingList = loaded
        tableView.isHidden = !showingList
        statusStack.isHidden = showingList
        switch state {
        case .failed:
            spinner.stopAnimating()
            statusLabel.text = "Couldn't load your CCA points."
            reasonLabel.text = failReason
            reasonLabel.isHidden = failReason.isEmpty
            retryButton.isHidden = false
        default:
            spinner.startAnimating()
            statusLabel.text = "Loading your CCA points…"
            reasonLabel.isHidden = true
            retryButton.isHidden = true
        }

        let pointed = records.compactMap { $0.points }
        let total = pointed.reduce(0, +)
        pointsCard.numberLabel.text = (records.isEmpty || !pointed.isEmpty) ? ccaPadded(total) : "—"
        pointsCard.noteLabel.text = records.isEmpty ? "No points yet" : "From NPal Student"
        let parts = Set(records.compactMap { Pearl.from($0.category) }).count
        countCard.numberLabel.text = String(format: "%03d", records.count)
        countCard.noteLabel.text = records.isEmpty
            ? "Nothing recorded yet"
            : (parts > 0 ? "Across \(parts) component\(parts == 1 ? "" : "s")" : "CCA records")

        let terms = Array(Set(records.map { $0.term }.filter { !$0.isEmpty })).sorted(by: >)
        termChips.isHidden = terms.count < 2
        if selectedTerm != nil, !terms.contains(selectedTerm ?? "") { selectedTerm = nil }
        termChips.show(terms: terms, selected: selectedTerm, color: NativeSettings.shared.theme.primary)

        tableView.reloadData()
        view.setNeedsLayout()
    }

    @objc private func segmentChanged() {
        Haptics.light()
        render()
    }

    @objc private func pulled() {
        Haptics.light()
        reload()
    }

    /// Passkeys work in Safari's own view (not in this app's web view); it opens as a sheet over this page.
    /// The sign-in made there stays in Safari: the app cannot read it, so it is for looking at the
    /// portal, while the list in the app needs a sign-in made in the web view above.
    @objc private func openInSafari() {
        dismissKeyboard()
        let safari = SFSafariViewController(url: CcaPointsViewController.pageURL)
        safari.delegate = self
        safari.modalPresentationStyle = .pageSheet
        showingSafari = true
        present(safari, animated: true)
    }

    func safariViewControllerDidFinish(_ controller: SFSafariViewController) {
        showingSafari = false
        startedAt = Date()
    }

    @objc private func retry() {
        Haptics.light()
        reload()
    }

    // MARK: Table

    func numberOfSections(in tableView: UITableView) -> Int { 1 }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        if segments.selectedSegmentIndex == 1 { return componentRows.count }
        return max(visibleRecords.count, 1)
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let theme = NativeSettings.shared.theme
        let cell = tableView.dequeueReusableCell(withIdentifier: "cca", for: indexPath) as! CcaCell
        if segments.selectedSegmentIndex == 1 {
            let row = componentRows[indexPath.row]
            let name = row.pearl?.fullName ?? "Other"
            cell.configure(
                title: name,
                role: "\(row.count) activit\(row.count == 1 ? "y" : "ies")",
                tag: "",
                roleSymbol: "circle.fill",
                roleColor: row.pearl?.color ?? .secondaryLabel,
                points: ccaNumber(row.points),
                theme: theme
            )
            return cell
        }
        let list = visibleRecords
        if list.isEmpty {
            let filtered = selectedTerm != nil
            cell.configure(
                title: filtered ? "Nothing matches" : "No CCA activities yet",
                role: filtered ? "Try another term." : "Your CCAs and their points show up here.",
                tag: "", points: "", theme: theme
            )
            return cell
        }
        let record = list[indexPath.row]
        let pearl = Pearl.from(record.category)
        cell.configure(
            title: record.title,
            role: record.role,
            tag: record.category,
            tagColor: pearl?.color ?? .secondaryLabel,
            points: record.points.map(ccaNumber) ?? "",
            theme: theme
        )
        return cell
    }

    // MARK: Reading NPal in the background

    private func begin() {
        startedAt = Date()
        missedTicks = 0
        if !loaded { state = .loading }
        let store = WKWebsiteDataStore.default().httpCookieStore
        CcaIdentityVault.dropOldVault()
        store.getAllCookies { [weak self] cookies in
            guard let self else { return }
            if CcaCookies.isBloated(cookies) {
                // Too many cookies make Microsoft answer "Request Too Long": start them afresh.
                CcaCookies.clear { [weak self] in self?.openPage() }
                return
            }
            // WebKit forgets a sign-in that was not made persistent: put back the one kept in the Keychain.
            let restore = CcaIdentityVault.hasSignIn(cookies) ? [] : CcaIdentityVault.load()
            let group = DispatchGroup()
            for cookie in restore {
                group.enter()
                store.setCookie(cookie) { group.leave() }
            }
            group.notify(queue: .main) { [weak self] in
                self?.openPage()
            }
        }
    }

    private func reload() {
        silent = false
        healed = false
        timer?.invalidate()
        timer = nil
        if !loaded { state = .loading }
        render()
        begin()
    }

    private func openPage() {
        removeWebView()
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = WKWebsiteDataStore.default()
        let web = WKWebView(frame: .zero, configuration: configuration)
        web.customUserAgent = npalUserAgent()
        web.navigationDelegate = self
        web.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(web)
        NSLayoutConstraint.activate([
            web.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            web.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            web.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        webView = web
        hideWebView()
        onNpalSince = nil
        autoSteps = 0
        retargeted = false
        lastHost = ""
        lastAnswer = ""
        web.load(URLRequest(url: CcaPointsViewController.pageURL))
        startedAt = Date()
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            self?.tick()
        }
    }

    /// The sign-in page leaves a text field focused; once the page is hidden or gone the keyboard
    /// would stay up over this page, so every way of letting go of it is used.
    private func dismissKeyboard() {
        webView?.evaluateJavaScript(
            "if(document.activeElement){document.activeElement.blur();}", completionHandler: nil
        )
        webView?.endEditing(true)
        view.endEditing(true)
        view.window?.endEditing(true)
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }

    private func removeWebView() {
        passkeyButton.isHidden = true
        dismissKeyboard()
        webView?.stopLoading()
        webView?.navigationDelegate = nil
        webView?.removeFromSuperview()
        webView = nil
    }

    private func hideWebView() {
        passkeyButton.isHidden = true
        dismissKeyboard()
        webView?.alpha = 0.01
        webView?.isUserInteractionEnabled = false
    }

    private func showWebView() {
        guard let web = webView else { return }
        view.bringSubviewToFront(web)
        view.bringSubviewToFront(passkeyButton)
        passkeyButton.isHidden = false
        web.alpha = 1
        web.isUserInteractionEnabled = true
    }

    private func stopReading() {
        timer?.invalidate()
        timer = nil
        removeWebView()
    }

    private func tick() {
        // The Safari view covers this page: that is not leaving it, and nothing here moves meanwhile.
        if showingSafari { startedAt = Date(); return }
        guard view.window != nil else {
            // The page was left (or is going): after a few ticks without a screen, stop for good.
            missedTicks += 1
            if missedTicks >= 3 { stopReading() }
            return
        }
        missedTicks = 0
        guard let web = webView else { return }
        guard let host = web.url?.host?.lowercased() else {
            checkTimeout()
            return
        }
        lastHost = host
        if !healed {
            web.evaluateJavaScript(CcaPointsViewController.tooLong) { [weak self, weak web] result, _ in
                guard let self, let web, web === self.webView, !self.healed, (result as? Bool) == true else { return }
                // "Bad Request - Request Too Long": clear the sign-in cookies and start over, once.
                self.healed = true
                self.timer?.invalidate()
                self.timer = nil
                CcaCookies.clear { [weak self] in
                    self?.startedAt = Date()
                    self?.openPage()
                }
            }
        }
        if host != CcaPointsViewController.npalHost {
            onNpalSince = nil
            if silent {
                // A refresh nobody asked for must not put a sign-in page in front of the list.
                stopReading()
                return
            }
            // The school's sign-in: show it so the person can sign in; the clock waits for them.
            refresh.endRefreshing()
            state = .signIn
            showWebView()
            startedAt = Date()
            web.evaluateJavaScript(CcaPointsViewController.staySignedIn, completionHandler: nil)
            if autoSteps < 4 {
                web.evaluateJavaScript(CcaPointsViewController.skipPasskey) { [weak self] result, _ in
                    if let step = result as? Int, step >= 2 { self?.autoSteps += 1 }
                }
            }
            return
        }
        if onNpalSince == nil { onNpalSince = Date() }
        if state == .signIn {
            state = .loading
            hideWebView()
        }
        web.evaluateJavaScript(ccaDriverScript) { [weak self, weak web] result, _ in
            guard let self, let web, web === self.webView, let text = result as? String else { return }
            self.handle(text)
        }
        checkTimeout()
    }

    private func checkTimeout() {
        guard state != .signIn else { return }
        if Date().timeIntervalSince(startedAt) > 60 {
            fail()
        }
    }

    private func fail(_ reason: String? = nil) {
        failReason = reason ?? (lastHost.isEmpty ? "no page loaded" : "stopped at \(lastHost)\(lastAnswer.isEmpty ? "" : " (\(lastAnswer))")")
        stopReading()
        refresh.endRefreshing()
        if loaded {
            // The list on screen stays; the refresh just did not work.
            state = .ready
        } else {
            state = .failed
            render()
        }
    }

    private func handle(_ text: String) {
        guard let data = text.data(using: .utf8),
              let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let answer = object["state"] as? String
        else { return }
        lastAnswer = answer
        switch answer {
        case "form":
            // After a sign-in NPal often lands on its home page, not on the CCA page: go to the CCA
            // page once if no Search button has shown up a few seconds after arriving on NPal.
            if !retargeted, let since = onNpalSince, Date().timeIntervalSince(since) > 6 {
                retargeted = true
                webView?.load(URLRequest(url: CcaPointsViewController.pageURL))
            }
        case "results":
            let raw = (object["records"] as? [[String: Any]]) ?? []
            records = raw.map { item in
                CcaRecord(
                    title: (item["title"] as? String) ?? "",
                    role: (item["role"] as? String) ?? "",
                    category: (item["category"] as? String) ?? "",
                    term: (item["term"] as? String) ?? "",
                    points: (item["points"] as? NSNumber)?.doubleValue
                )
            }
            finish()
        case "empty":
            records = []
            finish()
        default:
            break
        }
    }

    private func finish() {
        loaded = true
        state = .ready
        silent = false
        updatedAt = Date()
        CcaCache.save(records)
        selectedTerm = nil
        refresh.endRefreshing()
        // Keep the Microsoft sign-in for the next visit, then let the web view go (it costs battery).
        WKWebsiteDataStore.default().httpCookieStore.getAllCookies { cookies in
            CcaIdentityVault.save(cookies)
        }
        stopReading()
        render()
        // The web view takes a moment to let go of the keyboard: ask again once it has.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in
            self?.dismissKeyboard()
        }
    }

    // MARK: WKNavigationDelegate

    /// The app already knows the Microsoft address you signed in with: add it to Microsoft's sign-in
    /// link (as `login_hint`) so the page opens on your account instead of asking for the address.
    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        let request = navigationAction.request
        guard navigationAction.targetFrame?.isMainFrame ?? true,
              request.httpMethod == nil || request.httpMethod == "GET",
              let url = request.url,
              let host = url.host?.lowercased(),
              host == "login.microsoftonline.com" || host == "login.microsoft.com",
              let email = UserDefaults.standard.string(forKey: "npgo.microsoftEmail"),
              email.contains("@"), email.count <= 120, !email.contains(" ")
        else {
            decisionHandler(.allow)
            return
        }
        let path = url.path.lowercased()
        let text = url.absoluteString
        guard path.contains("/authorize") || path.contains("/saml2"),
              !text.contains("login_hint="), !text.contains("#"),
              let encoded = email.addingPercentEncoding(withAllowedCharacters: .alphanumerics),
              let hinted = URL(string: text + (url.query == nil ? "?" : "&") + "login_hint=" + encoded)
        else {
            decisionHandler(.allow)
            return
        }
        decisionHandler(.cancel)
        DispatchQueue.main.async { [weak webView] in
            webView?.load(URLRequest(url: hinted))
        }
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        navigationFailed(error)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        navigationFailed(error)
    }

    private func navigationFailed(_ error: Error) {
        let code = (error as NSError).code
        // A page that was replaced by another is not a failure.
        // (Also WebKit's own "frame load interrupted" 102, which a redirect we replace causes.)
        guard code != NSURLErrorCancelled, !((error as NSError).domain == "WebKitErrorDomain" && code == 102) else { return }
        fail("network error \(code)")
    }
}
