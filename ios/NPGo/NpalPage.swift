import UIKit
import WebKit

// An NPal Student page (the school's PeopleSoft portal, e.g. "Inquire CCA Records") shown inside the
// app. It shares the web view data store with the other sign-in pages, so the Microsoft sign-in
// the app already has is used, and a sign-in done here is kept for next time.

/// True for the addresses that open in this page rather than in Safari.
func isNpalUrl(_ url: URL) -> Bool {
    guard url.scheme?.lowercased() == "https", let host = url.host?.lowercased() else { return false }
    return host == "npalstudent.np.edu.sg"
}

private func npalUserAgent() -> String {
    let parts = UIDevice.current.systemVersion.split(separator: ".").compactMap { Int($0) }
    let major = parts.first ?? 18
    let minor = parts.count > 1 ? parts[1] : 0
    let reported = major >= 26 ? "18_6" : "\(major)_\(minor)"
    return "Mozilla/5.0 (iPhone; CPU iPhone OS \(reported) like Mac OS X) AppleWebKit/605.1.15 "
        + "(KHTML, like Gecko) Version/\(major).\(minor) Mobile/15E148 Safari/604.1"
}

/// A stripped copy of the page as it is now (and of any frames in it): tags, ids, classes and text, with
/// scripts, pictures, hidden fields (session tokens) and the address's query removed. It lets the
/// page's layout be read, so the points can be shown natively.
private let npalDumpScript = #"""
(function () {
  var KEEP = { id: 1, 'class': 1, name: 1, type: 1, 'for': 1, title: 1, 'aria-label': 1, role: 1, value: 1 };
  function clean(doc) {
    if (!doc || !doc.body) { return ''; }
    var b = doc.body.cloneNode(true);
    var drop = b.querySelectorAll('script, style, svg, img, link, noscript, input[type=hidden]');
    for (var i = 0; i < drop.length; i++) { drop[i].parentNode.removeChild(drop[i]); }
    var all = b.querySelectorAll('*');
    for (var j = 0; j < all.length; j++) {
      var e = all[j], names = [];
      for (var k = 0; k < e.attributes.length; k++) { names.push(e.attributes[k].name); }
      for (var m = 0; m < names.length; m++) { if (!KEEP[names[m]]) { e.removeAttribute(names[m]); } }
    }
    return b.outerHTML.replace(/\s+/g, ' ');
  }
  function where(loc) { return loc.origin + loc.pathname; }
  var out = ['PAGE ' + where(location), clean(document)];
  var frames = document.querySelectorAll('iframe');
  for (var f = 0; f < frames.length; f++) {
    try {
      var d = frames[f].contentDocument;
      if (d && d.body) { out.push('FRAME ' + f + ' ' + (frames[f].id || '') + ' ' + where(d.location)); out.push(clean(d)); }
    } catch (e) { out.push('FRAME ' + f + ' blocked'); }
  }
  return out.join('\n');
})()
"""#

final class NpalPageViewController: UIViewController, WKNavigationDelegate, WKUIDelegate {
    private let startUrl: URL
    private let pageTitle: String
    private var webView: WKWebView!
    private let spinner = UIActivityIndicatorView(style: .medium)
    private let errorLabel = UILabel()
    private let retryButton = UIButton(type: .system)

    init(url: URL, title: String) {
        startUrl = url
        pageTitle = title
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground

        let config = WKWebViewConfiguration()
        config.websiteDataStore = WKWebsiteDataStore.default()
        config.defaultWebpagePreferences.allowsContentJavaScript = true
        webView = WKWebView(frame: .zero, configuration: config)
        webView.customUserAgent = npalUserAgent()
        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.allowsBackForwardNavigationGestures = true
        webView.translatesAutoresizingMaskIntoConstraints = false

        let header = UIView()
        header.backgroundColor = .secondarySystemBackground
        header.translatesAutoresizingMaskIntoConstraints = false

        let titleLabel = UILabel()
        titleLabel.text = pageTitle
        titleLabel.font = .systemFont(ofSize: 17, weight: .semibold)
        titleLabel.translatesAutoresizingMaskIntoConstraints = false

        let closeButton = UIButton(type: .system)
        closeButton.setImage(UIImage(systemName: "xmark"), for: .normal)
        closeButton.accessibilityLabel = "Close"
        closeButton.addTarget(self, action: #selector(closeTapped), for: .touchUpInside)
        closeButton.translatesAutoresizingMaskIntoConstraints = false

        let copyButton = UIButton(type: .system)
        copyButton.setImage(UIImage(systemName: "doc.on.doc"), for: .normal)
        copyButton.accessibilityLabel = "Copy page layout"
        copyButton.addTarget(self, action: #selector(copyTapped), for: .touchUpInside)
        copyButton.translatesAutoresizingMaskIntoConstraints = false

        let safariButton = UIButton(type: .system)
        safariButton.setImage(UIImage(systemName: "safari"), for: .normal)
        safariButton.accessibilityLabel = "Open in Safari"
        safariButton.addTarget(self, action: #selector(safariTapped), for: .touchUpInside)
        safariButton.translatesAutoresizingMaskIntoConstraints = false

        spinner.hidesWhenStopped = true
        spinner.translatesAutoresizingMaskIntoConstraints = false

        errorLabel.textColor = .secondaryLabel
        errorLabel.font = .systemFont(ofSize: 15)
        errorLabel.textAlignment = .center
        errorLabel.numberOfLines = 0
        errorLabel.isHidden = true
        errorLabel.translatesAutoresizingMaskIntoConstraints = false

        retryButton.setTitle("Try again", for: .normal)
        retryButton.addTarget(self, action: #selector(retryTapped), for: .touchUpInside)
        retryButton.isHidden = true
        retryButton.translatesAutoresizingMaskIntoConstraints = false

        header.addSubview(titleLabel)
        header.addSubview(closeButton)
        header.addSubview(safariButton)
        header.addSubview(copyButton)
        view.addSubview(webView)
        view.addSubview(header)
        view.addSubview(spinner)
        view.addSubview(errorLabel)
        view.addSubview(retryButton)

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

            safariButton.trailingAnchor.constraint(equalTo: closeButton.leadingAnchor, constant: -2),
            safariButton.centerYAnchor.constraint(equalTo: header.centerYAnchor),
            safariButton.widthAnchor.constraint(equalToConstant: 40),
            safariButton.heightAnchor.constraint(equalToConstant: 40),

            copyButton.trailingAnchor.constraint(equalTo: safariButton.leadingAnchor, constant: -2),
            copyButton.centerYAnchor.constraint(equalTo: header.centerYAnchor),
            copyButton.widthAnchor.constraint(equalToConstant: 40),
            copyButton.heightAnchor.constraint(equalToConstant: 40),

            webView.topAnchor.constraint(equalTo: header.bottomAnchor),
            webView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            webView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            webView.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            spinner.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            spinner.centerYAnchor.constraint(equalTo: view.centerYAnchor),

            errorLabel.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 24),
            errorLabel.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -24),
            errorLabel.centerYAnchor.constraint(equalTo: view.centerYAnchor, constant: -20),

            retryButton.topAnchor.constraint(equalTo: errorLabel.bottomAnchor, constant: 12),
            retryButton.centerXAnchor.constraint(equalTo: view.centerXAnchor),
        ])

        load()
    }

    private func load() {
        errorLabel.isHidden = true
        retryButton.isHidden = true
        webView.load(URLRequest(url: startUrl))
    }

    @objc private func closeTapped() {
        dismiss(animated: true)
    }

    @objc private func safariTapped() {
        UIApplication.shared.open(webView.url ?? startUrl, options: [:], completionHandler: nil)
    }

    @objc private func copyTapped() {
        webView.evaluateJavaScript(npalDumpScript) { [weak self] result, error in
            guard let self else { return }
            let text = (result as? String) ?? ""
            let message: String
            if text.isEmpty {
                message = "Nothing could be read from this page" + (error.map { ": \($0.localizedDescription)" } ?? ".")
            } else {
                let capped = text.count > 150_000 ? String(text.prefix(150_000)) : text
                UIPasteboard.general.string = capped
                message = "Copied \(capped.count) characters of the page layout. It can contain your name and records; look it over before sharing."
            }
            let alert = UIAlertController(title: "Page layout", message: message, preferredStyle: .alert)
            alert.addAction(UIAlertAction(title: "OK", style: .default))
            self.present(alert, animated: true)
        }
    }

    @objc private func retryTapped() {
        load()
    }

    // MARK: WKNavigationDelegate

    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        spinner.startAnimating()
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        spinner.stopAnimating()
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        showFailure(error)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        showFailure(error)
    }

    private func showFailure(_ error: Error) {
        spinner.stopAnimating()
        // A navigation replaced by another one is not a failure.
        if (error as NSError).code == NSURLErrorCancelled { return }
        errorLabel.text = "NPal Student could not be opened.\n\(error.localizedDescription)"
        errorLabel.isHidden = false
        retryButton.isHidden = false
    }

    // MARK: WKUIDelegate

    /// A link that asks for a new window (target="_blank") opens in this page.
    func webView(
        _ webView: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if navigationAction.targetFrame == nil {
            webView.load(navigationAction.request)
        }
        return nil
    }
}

/// Opens an NPal Student address in the app. False if it is not one.
func showNpalPage(_ url: URL, title: String) -> Bool {
    guard isNpalUrl(url) else { return false }
    DispatchQueue.main.async {
        guard let presenter = topViewController() else {
            UIApplication.shared.open(url, options: [:], completionHandler: nil)
            return
        }
        presenter.present(NpalPageViewController(url: url, title: title), animated: true)
    }
    return true
}
