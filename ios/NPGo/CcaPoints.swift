import UIKit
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
    var out = [];
    rows.forEach(function (r) {
      var title = t >= 0 ? clean(r[t]) : '';
      if (!title) { return; }
      var detail = [];
      for (var k = 0; k < r.length; k++) {
        var v = clean(r[k]);
        if (k !== t && k !== p && v && num(v) === null) { detail.push(v); }
      }
      out.push({ title: title, detail: detail.join(' \u00b7 '), points: p >= 0 ? num(r[p]) : null, category: cat >= 0 ? clean(r[cat]) : '' });
    });
    return out;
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
    var list = records(g), total = null, groups = {}, order = [];
    list.forEach(function (r) {
      if (r.points === null) { return; }
      total = (total || 0) + r.points;
      if (r.category) { if (!(r.category in groups)) { groups[r.category] = 0; order.push(r.category); } groups[r.category] += r.points; }
    });
    return reply({ state: 'results', total: total, records: list, categories: order.map(function (k) { return { name: k, points: groups[k] }; }) });
  }
  var body = docs().map(function (d) { return text(d.body); }).join(' ');
  if (Date.now() - W.at > 3000 && /no (matching|record|data|result)|not found/i.test(body)) { return reply({ state: 'empty' }); }
  return reply({ state: 'searching' });
})()
"""#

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

final class CcaPointsViewController: UIViewController, WKNavigationDelegate, WKUIDelegate,
    UITableViewDataSource
{
    private let startUrl: URL
    private var webView: WKWebView!
    private let table = UITableView(frame: .zero, style: .insetGrouped)
    private let spinner = UIActivityIndicatorView(style: .large)
    private let statusLabel = UILabel()
    private let retryButton = UIButton(type: .system)
    private let originalButton = UIButton(type: .system)
    private var pollTimer: Timer?
    private var startedAt = Date()
    private var finished = false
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
        table.translatesAutoresizingMaskIntoConstraints = false

        spinner.hidesWhenStopped = true
        spinner.translatesAutoresizingMaskIntoConstraints = false

        statusLabel.text = "Loading your CCA records…"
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
            spinner.centerYAnchor.constraint(equalTo: view.centerYAnchor, constant: -40),

            statusLabel.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 24),
            statusLabel.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -24),
            statusLabel.topAnchor.constraint(equalTo: spinner.bottomAnchor, constant: 16),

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
        startedAt = Date()
        records = []
        table.isHidden = true
        retryButton.isHidden = true
        originalButton.isHidden = true
        statusLabel.text = "Loading your CCA records…"
        statusLabel.isHidden = false
        spinner.startAnimating()
        setSignIn(false)
        // A new look starts with a new press of Search.
        webView.evaluateJavaScript("try { sessionStorage.removeItem('npCcaClickedAt'); } catch (e) {}", completionHandler: nil)
        webView.load(URLRequest(url: startUrl))
        pollTimer?.invalidate()
        pollTimer = Timer.scheduledTimer(withTimeInterval: 0.8, repeats: true) { [weak self] _ in
            self?.poll()
        }
    }

    /// Show the web view (for the school's sign-in) or put it back out of sight.
    private func setSignIn(_ needed: Bool) {
        webView.alpha = needed ? 1 : 0.01
        webView.isUserInteractionEnabled = needed
        if needed {
            spinner.stopAnimating()
            statusLabel.isHidden = true
            table.isHidden = true
        } else if !finished {
            spinner.startAnimating()
            statusLabel.isHidden = false
        }
    }

    private func poll() {
        guard !finished, !webView.isLoading else { return }
        let current = webView.url?.host?.lowercased() ?? ""
        if !current.isEmpty && current != host {
            // The school's sign-in page (Microsoft): the person signs in here; the clock waits.
            setSignIn(true)
            startedAt = Date()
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
            case "empty": self.showEmpty()
            default: break
            }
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
        records = list
        let total = (object["total"] as? NSNumber)?.doubleValue
        let groups = (object["categories"] as? [[String: Any]] ?? []).compactMap { item -> String? in
            guard let name = item["name"] as? String, let points = (item["points"] as? NSNumber)?.doubleValue else { return nil }
            return "\(name) \(ccaNumber(points))"
        }
        table.tableHeaderView = summaryView(total: total, count: list.count, groups: groups)
        table.reloadData()
        spinner.stopAnimating()
        statusLabel.isHidden = true
        table.isHidden = false
        originalButton.isHidden = true
    }

    private func showEmpty() {
        fail("No CCA records were found.", retry: false)
    }

    private func fail(_ message: String, retry: Bool = true) {
        finished = true
        pollTimer?.invalidate()
        spinner.stopAnimating()
        table.isHidden = true
        statusLabel.text = message
        statusLabel.isHidden = false
        retryButton.isHidden = !retry
        originalButton.isHidden = false
    }

    private func summaryView(total: Double?, count: Int, groups: [String]) -> UIView {
        let container = UIView()
        let stack = UIStackView()
        stack.axis = .vertical
        stack.alignment = .center
        stack.spacing = 4
        stack.translatesAutoresizingMaskIntoConstraints = false

        let caption = UILabel()
        caption.text = total == nil ? "CCA RECORDS" : "TOTAL CCA POINTS"
        caption.font = .systemFont(ofSize: 12, weight: .semibold)
        caption.textColor = .secondaryLabel

        let big = UILabel()
        big.text = total.map(ccaNumber) ?? String(count)
        big.font = .systemFont(ofSize: 56, weight: .bold)
        big.textColor = .systemOrange

        let sub = UILabel()
        sub.text = count == 1 ? "1 record" : "\(count) records"
        sub.font = .systemFont(ofSize: 14)
        sub.textColor = .secondaryLabel

        stack.addArrangedSubview(caption)
        stack.addArrangedSubview(big)
        stack.addArrangedSubview(sub)
        if !groups.isEmpty {
            let line = UILabel()
            line.text = groups.joined(separator: "   ·   ")
            line.font = .systemFont(ofSize: 13, weight: .medium)
            line.textColor = .label
            line.numberOfLines = 0
            line.textAlignment = .center
            stack.setCustomSpacing(10, after: sub)
            stack.addArrangedSubview(line)
        }
        container.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: container.topAnchor, constant: 20),
            stack.bottomAnchor.constraint(equalTo: container.bottomAnchor, constant: -16),
            stack.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: 20),
            stack.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -20),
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
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        let record = records[indexPath.row]
        cell.textLabel?.text = record.title
        cell.textLabel?.font = .systemFont(ofSize: 16, weight: .semibold)
        cell.textLabel?.numberOfLines = 0
        cell.detailTextLabel?.text = record.detail
        cell.detailTextLabel?.font = .systemFont(ofSize: 13)
        cell.detailTextLabel?.textColor = .secondaryLabel
        cell.detailTextLabel?.numberOfLines = 0
        if let points = record.points {
            let label = UILabel()
            label.text = "\(ccaNumber(points)) pt" + (points == 1 ? "" : "s")
            label.font = .systemFont(ofSize: 15, weight: .bold)
            label.textColor = .systemOrange
            label.sizeToFit()
            cell.accessoryView = label
        }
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
