import UIKit

import WebKit
import os.log

/// Errors that only mean the network is not up yet. Right after the phone is unlocked or the app
/// is reopened the first request often fails this way; giving up there is what sent people to
/// the sign-in screen, so those loads are tried again a few times first.
private func isNetworkNotReady(_ error: NSError) -> Bool {
    guard error.domain == NSURLErrorDomain else { return false }
    return [
        NSURLErrorNotConnectedToInternet, NSURLErrorNetworkConnectionLost, NSURLErrorTimedOut,
        NSURLErrorCannotFindHost, NSURLErrorCannotConnectToHost, NSURLErrorDNSLookupFailed,
        NSURLErrorDataNotAllowed,
    ].contains(error.code)
}

private let ssoLog = OSLog(subsystem: "com.apprewrite.npgo", category: "NPGoSSO")

/// The user agent Mobile Safari sends. A web view that does not say it is Safari gets the school's
/// "System Message" error page where Safari gets the sign-in, so the sign-in windows introduce
/// themselves the way Safari does (Safari freezes the OS it reports at 18.6 from iOS 26 on).
private func safariUserAgent() -> String {
    let parts = UIDevice.current.systemVersion.split(separator: ".").compactMap { Int($0) }
    let major = parts.first ?? 18
    let minor = parts.count > 1 ? parts[1] : 0
    let reported = major >= 26 ? "18_6" : "\(major)_\(minor)"
    let version = "\(major).\(minor)"
    return "Mozilla/5.0 (iPhone; CPU iPhone OS \(reported) like Mac OS X) AppleWebKit/605.1.15 "
        + "(KHTML, like Gecko) Version/\(version) Mobile/15E148 Safari/604.1"
}

private let savedEmailKey = "npgo.microsoftEmail"

/// The Microsoft address shown on the sign-in page once it has been accepted ("Enter password"
/// and the later steps). Typed-but-unconfirmed text is never read, so a half-typed address is
/// never remembered.
private let microsoftEmailScript = """
(function () {
  if (location.hostname.indexOf('login.microsoft') !== 0) { return ''; }
  var el = document.querySelector('#displayName');
  var t = el ? (el.innerText || el.textContent || '') : '';
  return (t || '').trim().toLowerCase();
})()
"""

private func isPlausibleEmail(_ text: String) -> Bool {
    guard text.count <= 120, !text.contains(" "), let at = text.firstIndex(of: "@") else { return false }
    let domain = text[text.index(after: at)...]
    return text.distance(from: text.startIndex, to: at) >= 2 && domain.contains(".") && domain.count >= 5
}

/// Microsoft's sign-in link with the remembered address added as `login_hint`, so the email step
/// is skipped. Only a plain GET to the authorize/saml2 endpoint is touched; the original text of
/// the link is kept as it is (a SAML request must not be re-encoded).
private func urlWithLoginHint(_ request: URLRequest) -> URL? {
    guard request.httpMethod == nil || request.httpMethod == "GET",
          let url = request.url,
          let host = url.host?.lowercased(),
          host == "login.microsoftonline.com" || host == "login.microsoft.com",
          let email = UserDefaults.standard.string(forKey: savedEmailKey), isPlausibleEmail(email) else {
        return nil
    }
    let lowerPath = url.path.lowercased()
    guard lowerPath.contains("/authorize") || lowerPath.contains("/saml2") else { return nil }
    let text = url.absoluteString
    if text.contains("login_hint=") || text.contains("#") { return nil }
    let encoded = email.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""
    guard !encoded.isEmpty else { return nil }
    return URL(string: text + (url.query == nil ? "?" : "&") + "login_hint=" + encoded)
}

private enum SsoScripts {
    static let siteUrl = "https://osapps.np.edu.sg/NPGo/"
    static let siteHost = "osapps.np.edu.sg"
    static let callbackPrefix = "com.apprewrite.npgo://"
    static let originalCallbackPrefix = "sg.edu.np.npgo://"
    // Polled twice as often as before, over the same four seconds: the session is noticed as soon
    // as it exists instead of up to half a second later.
    // A session is adopted the moment the signed-in greeting shows. Without one (the page may
    // never render it) the wait is long, 8 s, because the school's sign-in passes through an
    // interstitial page ("ngee ann polytechnic") on the NPGo site that already carries the
    // session cookie but is not the signed-in dashboard; the 12 s budget is then spent. Adopting
    // earlier is what handed the app a session that could not load anything.
    //
    // First sign-ins on a fresh install were the unreliable ones: the school's server is slowest
    // then (the student's account is set up on the first visit), and a session taken while the
    // page was still working was rejected by the app's own requests a moment later, which left
    // an empty Home that only "Sign out" got you out of. So: with the greeting, the page must
    // also have stopped loading for a second (or 3 s at most) before the session is taken; and
    // without the greeting the wait is 20 s of a quiet page, inside a 30 s budget.
    static let authProbeAttempts = 120
    static let authProbeDelay: TimeInterval = 0.25
    static let authProbeSettleAttempts = 80
    static let greetingSettleAttempts = 4
    static let greetingPatienceAttempts = 12
    static let silentTimeout: TimeInterval = 30.0

    static let nameScript = """
    (function(){
      var t = document.body && document.body.innerText ? document.body.innerText : '';
      var m = t.match(/Hello,\\s*([^\\n\\r]+)/i);
      var n = m ? m[1].trim() : '';
      var login = t.toLowerCase().indexOf('login with email') >= 0;
      return JSON.stringify({name: n, login: login});
    })()
    """

    /// The school's own error page ("System Message"), served instead of the sign-in when the site
    /// dislikes what the browser sends, which is what a leftover cookie from an earlier sign-in does.
    static let siteErrorScript = """
    (function(){
      var t = document.body && document.body.innerText ? document.body.innerText : '';
      return t.indexOf('The system was unable to complete your request') >= 0;
    })()
    """

    static let autoClickScript = """
    (function(){
      var t = 'login with email';
      var e = document.querySelectorAll('button,a,input[type=submit],[role=button]');
      for (var i = 0; i < e.length; i++) {
        var x = e[i];
        var s = ((x.innerText || '') + ' ' + (x.value || '') + ' ' + (x.textContent || '')).toLowerCase();
        if (s.indexOf(t) >= 0) { x.click(); return 'clicked'; }
      }
      return 'waiting';
    })()
    """

    static let needsUserScript = """
    (function(){
      var s = 'input[type=password],input[name=loginfmt],input[type=email],#tilesHolder,[data-test-id=accountTile],#otc,input[name=otc]';
      var n = document.querySelectorAll(s);
      for (var i = 0; i < n.length; i++) {
        var e = n[i];
        if (e.offsetWidth > 0 || e.offsetHeight > 0 || e.getClientRects().length > 0) return true;
      }
      return false;
    })()
    """
}

private struct AuthProbe {
    let name: String?
    let loginPrompt: Bool
}

private func parseAuthProbe(_ raw: Any?) -> AuthProbe {
    guard let text = raw as? String,
          let data = text.data(using: .utf8),
          let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
        return AuthProbe(name: nil, loginPrompt: false)
    }
    let rawName = (obj["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let validName: String? = (!rawName.isEmpty && rawName.count <= 80 && !rawName.hasPrefix("<")
        && !rawName.contains("\n") && !rawName.contains("\r")) ? rawName : nil
    let loginPrompt = obj["login"] as? Bool ?? false
    return AuthProbe(name: validName, loginPrompt: loginPrompt)
}

private func isWebUrl(_ url: String?) -> Bool {
    guard let url else { return false }
    return url.hasPrefix("https://") || url.hasPrefix("http://")
}

private func isCallbackUrl(_ url: String?) -> Bool {
    guard let url else { return false }
    return url.hasPrefix(SsoScripts.callbackPrefix) || url.hasPrefix(SsoScripts.originalCallbackPrefix)
}

private func isNpgoSite(_ urlString: String?) -> Bool {
    guard let urlString, let url = URL(string: urlString),
          url.scheme?.lowercased() == "https",
          url.host?.lowercased() == SsoScripts.siteHost else {
        return false
    }
    let path = url.path
    return path == "/NPGo" || path.hasPrefix("/NPGo/")
}

private func isNpgoLoginUrl(_ urlString: String?) -> Bool {
    guard isNpgoSite(urlString), let urlString, let url = URL(string: urlString) else {
        return false
    }
    let lower = url.path.lowercased()
    return lower.hasPrefix("/npgo/") && lower.contains("login")
}

private func fetchNpgoCookiesAsync(_ completion: @escaping (String) -> Void) {
    WKWebsiteDataStore.default().httpCookieStore.getAllCookies { cookies in
        // Keep the shared snapshot current: Rust reads it (without waiting) when it
        // saves the account's Microsoft sign-in cookies right after this hand-off.
        CookieJarCache.shared.replace(with: cookies)
        completion(formatNpgoCookieHeader(from: cookies))
    }
}

private func clearNpgoAuthCookiesAsync(_ completion: @escaping () -> Void) {
    CookieJarCache.shared.mutate { store, done in
        let authNames = Set(["nr1users", "nr2users", "asp.net_sessionid", "users.sid"])
        store.getAllCookies { cookies in
            let targets = cookies.filter { c in
                let d = c.domain.trimmingCharacters(in: CharacterSet(charactersIn: ".")).lowercased()
                let hostMatch = d == SsoScripts.siteHost || SsoScripts.siteHost.hasSuffix("." + d)
                return hostMatch && authNames.contains(c.name.lowercased())
            }
            guard !targets.isEmpty else {
                done()
                return
            }
            let group = DispatchGroup()
            for c in targets {
                group.enter()
                store.delete(c) { group.leave() }
            }
            group.notify(queue: .main) { done() }
        }
    }
    // Load only once this clear AND any queued cookie restore have landed.
    CookieJarCache.shared.whenSettled(completion)
}

/// Remove everything the NPGo site has stored in the web view: every cookie of its domain, plus its
/// local storage and caches. A leftover from an earlier sign-in (a stale session or token cookie)
/// makes the school's server answer with its "System Message" error page instead of the sign-in,
/// which is why signing in used to work reliably only on a fresh install. Microsoft's cookies stay,
/// so the Microsoft step is still quick.
private func clearAllNpgoSiteDataAsync(keepCache: Bool = false, _ completion: @escaping () -> Void) {
    CookieJarCache.shared.mutate { store, done in
        store.getAllCookies { cookies in
            let targets = cookies.filter { c in
                let d = c.domain.trimmingCharacters(in: CharacterSet(charactersIn: ".")).lowercased()
                return d == SsoScripts.siteHost || SsoScripts.siteHost.hasSuffix("." + d)
            }
            let group = DispatchGroup()
            for c in targets {
                group.enter()
                store.delete(c) { group.leave() }
            }
            group.notify(queue: .main) {
                // Storage and caches (cookies were handled above and must not be touched again
                // once the page has started loading).
                let dataStore = WKWebsiteDataStore.default()
                var skip: Set<String> = [WKWebsiteDataTypeCookies]
                if keepCache {
                    skip.formUnion([WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache])
                }
                let types = WKWebsiteDataStore.allWebsiteDataTypes().subtracting(skip)
                dataStore.fetchDataRecords(ofTypes: types) { records in
                    let mine = records.filter { $0.displayName.lowercased().contains("np.edu.sg") }
                    guard !mine.isEmpty else {
                        done()
                        return
                    }
                    dataStore.removeData(ofTypes: types, for: mine) { done() }
                }
            }
        }
    }
    CookieJarCache.shared.whenSettled(completion)
}

// MARK: - Visible SsoViewController

final class SsoViewController: UIViewController, WKNavigationDelegate {
    private let initialUrl: String
    private let autoLogin: Bool
    private let silent: Bool
    private let clearNpgo: Bool

    private var webView: WKWebView!
    private var errorLabel: UILabel!
    private var delivered = false
    private var completed = false
    private var destroyed = false
    private var probeGeneration = 0
    private var probeAttempt = 0
    private var autoClicks = 0
    private var loadRetries = 0
    /// Set once the page has gone to a site other than NPGo's (Microsoft). The NPGo site hands an
    /// `nr2Users` cookie to anyone who opens it, signed in or not, so a cookie alone proves
    /// nothing: until the Microsoft round trip happened (or the signed-in greeting shows), the
    /// session is not adopted.
    private var leftSite = false
    /// The probe attempt at which the greeting first showed on the current page.
    private var greetingSeenAt: Int?
    private var siteErrorRetries = 0
    private var finishButton: UIButton?
    private var emailTimer: Timer?

    init(initialUrl: String, autoLogin: Bool, silent: Bool, clearNpgo: Bool) {
        self.initialUrl = isWebUrl(initialUrl) ? initialUrl : SsoScripts.siteUrl
        self.autoLogin = autoLogin
        self.silent = silent
        self.clearNpgo = clearNpgo
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = silent ? .clear : .systemBackground

        let config = WKWebViewConfiguration()
        config.websiteDataStore = .default()
        config.defaultWebpagePreferences.allowsContentJavaScript = true
        // The phone page on an iPad too: the sign-in scripts are written for it.
        config.defaultWebpagePreferences.preferredContentMode = .mobile

        webView = WKWebView(frame: .zero, configuration: config)
        webView.customUserAgent = safariUserAgent()
        webView.navigationDelegate = self
        webView.translatesAutoresizingMaskIntoConstraints = false
        if silent {
            webView.alpha = 0.01
            webView.isUserInteractionEnabled = false
        }

        errorLabel = UILabel()
        errorLabel.textColor = .systemRed
        errorLabel.numberOfLines = 0
        errorLabel.font = .systemFont(ofSize: 14)
        errorLabel.isHidden = true
        errorLabel.translatesAutoresizingMaskIntoConstraints = false

        if !silent {
            let header = UIView()
            header.backgroundColor = .secondarySystemBackground
            header.translatesAutoresizingMaskIntoConstraints = false

            let titleLabel = UILabel()
            titleLabel.text = "Microsoft sign-in"
            titleLabel.font = .systemFont(ofSize: 16, weight: .semibold)
            titleLabel.translatesAutoresizingMaskIntoConstraints = false

            let finishBtn = UIButton(type: .system)
            finishBtn.setTitle("Finish sign-in", for: .normal)
            finishBtn.titleLabel?.font = .systemFont(ofSize: 14, weight: .medium)
            finishBtn.addTarget(self, action: #selector(onFinishTapped), for: .touchUpInside)
            finishBtn.translatesAutoresizingMaskIntoConstraints = false
            // Before the Microsoft step there is nothing to finish: tapping it then only hands
            // the app the site's anonymous cookie, which is a dead session.
            finishBtn.isHidden = true
            finishButton = finishBtn

            let closeBtn = UIButton(type: .system)
            closeBtn.setTitle("✕", for: .normal)
            closeBtn.titleLabel?.font = .systemFont(ofSize: 18, weight: .medium)
            closeBtn.addTarget(self, action: #selector(onCloseTapped), for: .touchUpInside)
            closeBtn.translatesAutoresizingMaskIntoConstraints = false

            header.addSubview(titleLabel)
            header.addSubview(finishBtn)
            header.addSubview(closeBtn)
            view.addSubview(header)
            view.addSubview(webView)
            view.addSubview(errorLabel)

            let safe = view.safeAreaLayoutGuide
            NSLayoutConstraint.activate([
                header.topAnchor.constraint(equalTo: safe.topAnchor),
                header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
                header.trailingAnchor.constraint(equalTo: view.trailingAnchor),
                header.heightAnchor.constraint(equalToConstant: 48),

                titleLabel.leadingAnchor.constraint(equalTo: header.leadingAnchor, constant: 14),
                titleLabel.centerYAnchor.constraint(equalTo: header.centerYAnchor),

                closeBtn.trailingAnchor.constraint(equalTo: header.trailingAnchor, constant: -10),
                closeBtn.centerYAnchor.constraint(equalTo: header.centerYAnchor),
                closeBtn.widthAnchor.constraint(equalToConstant: 36),

                finishBtn.trailingAnchor.constraint(equalTo: closeBtn.leadingAnchor, constant: -8),
                finishBtn.centerYAnchor.constraint(equalTo: header.centerYAnchor),

                webView.topAnchor.constraint(equalTo: header.bottomAnchor),
                webView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
                webView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
                webView.bottomAnchor.constraint(equalTo: errorLabel.topAnchor),

                errorLabel.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 14),
                errorLabel.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -14),
                errorLabel.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -8),
            ])
        } else {
            view.addSubview(webView)
            NSLayoutConstraint.activate([
                webView.topAnchor.constraint(equalTo: view.topAnchor),
                webView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
                webView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
                webView.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            ])
            DispatchQueue.main.asyncAfter(deadline: .now() + SsoScripts.silentTimeout) { [weak self] in
                guard let self, !self.delivered, !self.destroyed else { return }
                self.closeCancelled()
            }
        }

        let startLoad = { [weak self] in
            guard let self, !self.destroyed, let url = URL(string: self.initialUrl) else { return }
            self.webView.load(URLRequest(url: url))
        }

        if !silent {
            emailTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] timer in
                guard let self, !self.destroyed else {
                    timer.invalidate()
                    return
                }
                self.webView.evaluateJavaScript(microsoftEmailScript) { value, _ in
                    guard let text = value as? String, isPlausibleEmail(text) else { return }
                    UserDefaults.standard.set(text, forKey: savedEmailKey)
                }
            }
        }

        if clearNpgo || !silent {
            // A sign-in the student watches keeps the site's downloaded files, so its page does
            // not fetch itself again; the error page's retry still clears everything.
            clearAllNpgoSiteDataAsync(keepCache: !silent, startLoad)
        } else {
            // A restored Microsoft identity may still be landing in the cookie jar.
            CookieJarCache.shared.whenSettled(startLoad)
        }
    }

    /// Go away: a visible sign-in is dismissed; a silent one was never presented (see
    /// `showSilently`) and is simply taken out of the app view.
    private func leave() {
        if presentingViewController != nil || isBeingPresented {
            dismiss(animated: !silent)
        } else if parent != nil {
            destroyed = true
            reportCancelledIfNeeded()
            willMove(toParent: nil)
            view.removeFromSuperview()
            removeFromParent()
        }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if isBeingDismissed {
            destroyed = true
            emailTimer?.invalidate()
            reportCancelledIfNeeded()
        }
    }

    @objc private func onFinishTapped() {
        guard !destroyed, !delivered else { return }
        delivered = true
        let currentUrl = webView.url?.absoluteString ?? ""
        fetchNpgoCookiesAsync { [weak self] cookies in
            guard let self, !self.destroyed else { return }
            self.webView.evaluateJavaScript(SsoScripts.nameScript) { result, _ in
                guard !self.destroyed else { return }
                let probe = parseAuthProbe(result)
                self.handoff(cookies: cookies, url: currentUrl, name: probe.name)
            }
        }
    }

    @objc private func onCloseTapped() {
        closeCancelled()
    }

    private func closeCancelled() {
        guard !destroyed else { return }
        reportCancelledIfNeeded()
        leave()
    }

    private func reportCancelledIfNeeded() {
        guard !completed else { return }
        completed = true
        npgo_ios_on_sso_cancelled()
    }

    private func handoff(cookies: String, url: String, name: String?) {
        guard !destroyed, !completed else { return }
        completed = true
        cookies.withCString { cCookies in
            url.withCString { cUrl in
                (name ?? "").withCString { cName in
                    npgo_ios_on_web_session(cCookies, cUrl, cName)
                }
            }
        }
        leave()
    }

    private func deliverCallback(url: String) {
        guard !destroyed, !delivered else { return }
        delivered = true
        fetchNpgoCookiesAsync { [weak self] cookies in
            guard let self, !self.destroyed, !self.completed else { return }
            self.completed = true
            url.withCString { cUrl in
                cookies.withCString { cCookies in
                    npgo_ios_on_sso_callback(cUrl, cCookies)
                }
            }
            self.leave()
        }
    }

    // MARK: WKNavigationDelegate

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        let urlStr = navigationAction.request.url?.absoluteString
        if isCallbackUrl(urlStr), let urlStr {
            decisionHandler(.cancel)
            deliverCallback(url: urlStr)
            return
        }
        if !isWebUrl(urlStr) {
            decisionHandler(.cancel)
            return
        }
        if navigationAction.targetFrame?.isMainFrame ?? true, !isNpgoSite(urlStr) {
            leftSite = true
            finishButton?.isHidden = false
        }
        if !silent, navigationAction.targetFrame?.isMainFrame ?? true,
           let hinted = urlWithLoginHint(navigationAction.request) {
            decisionHandler(.cancel)
            webView.load(URLRequest(url: hinted))
            return
        }
        decisionHandler(.allow)
    }

    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        probeGeneration += 1
        greetingSeenAt = nil
        if let urlStr = webView.url?.absoluteString, isCallbackUrl(urlStr) {
            webView.stopLoading()
            deliverCallback(url: urlStr)
        }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard let urlStr = webView.url?.absoluteString else { return }
        guard URL(string: urlStr)?.host?.lowercased() == SsoScripts.siteHost else {
            tryAdoptWebSession(url: urlStr)
            return
        }
        webView.evaluateJavaScript(SsoScripts.siteErrorScript) { [weak self] value, _ in
            guard let self, !self.destroyed, !self.delivered else { return }
            if (value as? Bool) == true {
                self.retryAfterSiteError()
            } else {
                if !self.silent { self.errorLabel.isHidden = true }
                self.tryAdoptWebSession(url: urlStr)
            }
        }
    }

    /// The school's site answered with its error page. Start again from a clean slate, up to three
    /// times, instead of leaving a dead page (or a dead session) behind.
    private func retryAfterSiteError() {
        guard !destroyed, !delivered else { return }
        probeGeneration += 1
        guard siteErrorRetries < 3 else {
            if silent {
                closeCancelled()
            } else {
                errorLabel.text = "The school's site is returning an error. Close this window and try again in a minute."
                errorLabel.isHidden = false
            }
            return
        }
        siteErrorRetries += 1
        if !silent {
            errorLabel.text = "The school's site returned an error. Trying again (\(siteErrorRetries)/3)…"
            errorLabel.isHidden = false
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
            guard let self, !self.destroyed, !self.delivered else { return }
            clearAllNpgoSiteDataAsync { [weak self] in
                guard let self, !self.destroyed, !self.delivered, let url = URL(string: self.initialUrl) else { return }
                self.leftSite = false
                self.webView.load(URLRequest(url: url))
            }
        }
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        let nsErr = error as NSError
        if nsErr.code == NSURLErrorCancelled { return }
        if isNetworkNotReady(nsErr), loadRetries < 4, !destroyed, !delivered {
            loadRetries += 1
            let failing = (nsErr.userInfo[NSURLErrorFailingURLErrorKey] as? URL) ?? URL(string: initialUrl)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8 * Double(loadRetries)) { [weak self] in
                guard let self, !self.destroyed, !self.delivered, let url = failing else { return }
                self.webView.load(URLRequest(url: url))
            }
            return
        }
        if silent {
            closeCancelled()
            return
        }
        errorLabel.text = "Could not load sign-in page: \(error.localizedDescription)"
        errorLabel.isHidden = false
    }

    private func tryAdoptWebSession(url: String) {
        guard !destroyed, !delivered, isNpgoSite(url) else { return }
        fetchNpgoCookiesAsync { [weak self] cookies in
            guard let self, !self.destroyed, !self.delivered else { return }
            let hasSession = cookies.contains("nr2Users")
            if isNpgoLoginUrl(url) {
                if self.autoLogin && hasSession {
                    self.autoClickLogin()
                }
                return
            }
            guard hasSession else {
                if self.autoLogin {
                    self.autoClickLogin()
                }
                return
            }
            self.probeGeneration += 1
            self.probeAttempt = 0
            self.greetingSeenAt = nil
            self.probeAuthentication(generation: self.probeGeneration)
        }
    }

    private func probeAuthentication(generation: Int) {
        guard !destroyed, !delivered, generation == probeGeneration else { return }
        probeAttempt += 1
        let attempt = probeAttempt
        webView.evaluateJavaScript(SsoScripts.nameScript) { [weak self] value, _ in
            guard let self, !self.destroyed, !self.delivered, generation == self.probeGeneration else { return }
            let probe = parseAuthProbe(value)
            let currentUrl = self.webView.url?.absoluteString ?? ""
            let urlIsLogin = isNpgoLoginUrl(currentUrl)
            fetchNpgoCookiesAsync { [weak self] cookies in
                guard let self, !self.destroyed, !self.delivered, generation == self.probeGeneration else { return }
                let hasCookie = cookies.contains("nr2Users")
                if urlIsLogin || probe.loginPrompt {
                    if self.autoLogin {
                        self.autoClickLogin()
                    }
                    return
                }
                if hasCookie && probe.name != nil {
                    // The greeting is there; take the session once the page has gone quiet, so
                    // the cookies are the ones the server finished with.
                    let seen = self.greetingSeenAt ?? attempt
                    self.greetingSeenAt = seen
                    let waited = attempt - seen
                    let quiet = !self.webView.isLoading && waited >= SsoScripts.greetingSettleAttempts
                    if quiet || waited >= SsoScripts.greetingPatienceAttempts {
                        self.delivered = true
                        self.handoff(cookies: cookies, url: currentUrl, name: probe.name)
                        return
                    }
                    DispatchQueue.main.asyncAfter(deadline: .now() + SsoScripts.authProbeDelay) { [weak self] in
                        self?.probeAuthentication(generation: generation)
                    }
                    return
                }
                // No greeting yet. Only a session that has been through Microsoft is taken without
                // one; an anonymous cookie on a page that is still starting up is not a sign-in.
                if hasCookie && self.leftSite && !self.webView.isLoading
                    && attempt >= SsoScripts.authProbeSettleAttempts {
                    self.delivered = true
                    self.handoff(cookies: cookies, url: currentUrl, name: nil)
                    return
                }
                if attempt >= SsoScripts.authProbeAttempts {
                    if self.silent {
                        self.closeCancelled()
                    }
                    return
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + SsoScripts.authProbeDelay) { [weak self] in
                    self?.probeAuthentication(generation: generation)
                }
            }
        }
    }

    private func autoClickLogin() {
        guard autoLogin, !destroyed, !delivered else { return }
        guard autoClicks < 30 else {
            if silent { closeCancelled() }
            return
        }
        autoClicks += 1
        webView.evaluateJavaScript(SsoScripts.autoClickScript) { [weak self] result, _ in
            guard let self, !self.destroyed, !self.delivered else { return }
            if (result as? String) != "clicked" {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in
                    self?.autoClickLogin()
                }
            }
        }
    }
}

// MARK: - Headless BackgroundSsoRefresh

private final class BackgroundSsoRefresh: NSObject, WKNavigationDelegate {
    private static var active: BackgroundSsoRefresh?

    private let initialUrl: String
    private var webView: WKWebView?
    private var done = false
    private var probeGeneration = 0
    private var pageGeneration = 0
    private var autoClicks = 0
    private var loadRetries = 0
    private var autoClickLoop = false
    private var leftSite = false
    private var greetingSeenAt: Int?
    private var siteErrorRetries = 0
    private var timeoutWork: DispatchWorkItem?

    private init(url: String) {
        self.initialUrl = isWebUrl(url) ? url : SsoScripts.siteUrl
    }

    static func start(url: String) {
        DispatchQueue.main.async {
            active?.dispose()
            let instance = BackgroundSsoRefresh(url: url)
            active = instance
            instance.begin()
        }
    }

    static func cancel() {
        DispatchQueue.main.async {
            active?.dispose()
        }
    }

    private func begin() {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .default()
        config.defaultWebpagePreferences.allowsContentJavaScript = true
        // The phone page on an iPad too: the sign-in scripts are written for it.
        config.defaultWebpagePreferences.preferredContentMode = .mobile

        let view = WKWebView(frame: CGRect(x: -2000, y: 0, width: 1080, height: 1920), configuration: config)
        view.customUserAgent = safariUserAgent()
        view.navigationDelegate = self
        view.alpha = 0.01
        view.isUserInteractionEnabled = false
        if let window = activeKeyWindow() {
            window.addSubview(view)
        }
        webView = view

        let timeout = DispatchWorkItem { [weak self] in
            guard let self, !self.done else { return }
            os_log("background refresh timed out", log: ssoLog, type: .info)
            self.fallBack()
        }
        timeoutWork = timeout
        DispatchQueue.main.asyncAfter(deadline: .now() + SsoScripts.silentTimeout, execute: timeout)

        // Only the sign-in cookies go (as before): the site's own files stay cached, so the page
        // that follows the sign-in starts at once instead of downloading itself again. The
        // complete clean-up is kept for when the school's error page shows up.
        clearNpgoAuthCookiesAsync { [weak self] in
            guard let self, !self.done, let url = URL(string: self.initialUrl) else { return }
            self.webView?.load(URLRequest(url: url))
        }
    }

    private func dispose() {
        done = true
        timeoutWork?.cancel()
        timeoutWork = nil
        if BackgroundSsoRefresh.active === self {
            BackgroundSsoRefresh.active = nil
        }
        if let view = webView {
            webView = nil
            view.stopLoading()
            view.navigationDelegate = nil
            view.removeFromSuperview()
        }
    }

    private func handoff(name: String?) {
        guard !done else { return }
        done = true
        let pageUrl = webView?.url?.absoluteString ?? ""
        fetchNpgoCookiesAsync { [weak self] cookies in
            guard let self else { return }
            cookies.withCString { cCookies in
                pageUrl.withCString { cUrl in
                    (name ?? "").withCString { cName in
                        npgo_ios_on_web_session(cCookies, cUrl, cName)
                    }
                }
            }
            self.dispose()
        }
    }

    private func fail(_ reason: String) {
        guard !done else { return }
        done = true
        os_log("background refresh failed: %{public}@", log: ssoLog, type: .info, reason)
        npgo_ios_on_sso_cancelled()
        dispose()
    }

    private func fallBack() {
        guard !done else { return }
        done = true
        let targetUrl = initialUrl
        dispose()
        let vc = SsoViewController(initialUrl: targetUrl, autoLogin: true, silent: true, clearNpgo: true)
        if !showSilently(vc) {
            npgo_ios_on_sso_cancelled()
        }
    }

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        let target = navigationAction.request.url?.absoluteString
        decisionHandler(isWebUrl(target) ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        probeGeneration += 1
        pageGeneration += 1
        greetingSeenAt = nil
        autoClickLoop = false
        if let pageUrl = webView.url?.absoluteString, isWebUrl(pageUrl), !isNpgoSite(pageUrl) {
            leftSite = true
        }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard !done, let pageUrl = webView.url?.absoluteString else { return }
        if URL(string: pageUrl)?.host?.lowercased() == SsoScripts.siteHost {
            let gen = pageGeneration
            webView.evaluateJavaScript(SsoScripts.siteErrorScript) { [weak self] value, _ in
                guard let self, !self.done, gen == self.pageGeneration else { return }
                if (value as? Bool) == true {
                    self.retryAfterSiteError()
                } else {
                    self.adoptOrWait(pageUrl: pageUrl)
                }
            }
            return
        }
        adoptOrWait(pageUrl: pageUrl)
    }

    /// The school's site answered with its error page: start again clean, twice, then give up and
    /// let the visible fallback (or the student) take over.
    private func retryAfterSiteError() {
        guard !done else { return }
        probeGeneration += 1
        guard siteErrorRetries < 2 else {
            fallBack()
            return
        }
        siteErrorRetries += 1
        leftSite = false
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in
            guard let self, !self.done else { return }
            clearAllNpgoSiteDataAsync { [weak self] in
                guard let self, !self.done, let url = URL(string: self.initialUrl) else { return }
                self.webView?.load(URLRequest(url: url))
            }
        }
    }

    private func adoptOrWait(pageUrl: String) {
        guard !done else { return }
        if !isNpgoSite(pageUrl) {
            leftSite = true
            let gen = pageGeneration
            DispatchQueue.main.asyncAfter(deadline: .now() + 2.5) { [weak self] in
                self?.checkNeedsUser(generation: gen)
            }
            return
        }
        tryAdopt(pageUrl: pageUrl)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        let nsErr = error as NSError
        if nsErr.code == NSURLErrorCancelled { return }
        if isNetworkNotReady(nsErr), loadRetries < 4, !done {
            loadRetries += 1
            let failing = (nsErr.userInfo[NSURLErrorFailingURLErrorKey] as? URL) ?? URL(string: initialUrl)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8 * Double(loadRetries)) { [weak self] in
                guard let self, !self.done, let url = failing else { return }
                self.webView?.load(URLRequest(url: url))
            }
            return
        }
        fail("load error \(nsErr.code)")
    }

    private func checkNeedsUser(generation: Int) {
        guard !done, generation == pageGeneration, let webView else { return }
        webView.evaluateJavaScript(SsoScripts.needsUserScript) { [weak self] value, _ in
            guard let self, !self.done, generation == self.pageGeneration else { return }
            if (value as? Bool) == true {
                self.fail("Microsoft sign-in needs user input")
            }
        }
    }

    private func tryAdopt(pageUrl: String) {
        guard !done else { return }
        fetchNpgoCookiesAsync { [weak self] cookies in
            guard let self, !self.done else { return }
            if isNpgoLoginUrl(pageUrl) || !cookies.contains("nr2Users") {
                self.autoClickLogin()
                return
            }
            self.probeGeneration += 1
            self.probeAuthentication(generation: self.probeGeneration, attempt: 1)
        }
    }

    private func probeAuthentication(generation: Int, attempt: Int) {
        guard !done, generation == probeGeneration, let webView else { return }
        webView.evaluateJavaScript(SsoScripts.nameScript) { [weak self] value, _ in
            guard let self, !self.done, generation == self.probeGeneration else { return }
            let probe = parseAuthProbe(value)
            let urlIsLogin = isNpgoLoginUrl(self.webView?.url?.absoluteString)
            fetchNpgoCookiesAsync { [weak self] cookies in
                guard let self, !self.done, generation == self.probeGeneration else { return }
                let fresh = cookies.contains("nr2Users")
                // The greeting proves a signed-in dashboard. Without it, a page that has been through
                // Microsoft is trusted only once it has stayed put for 6 s: the sign-in's interstitial
                // page already carries the cookie and must not be mistaken for the dashboard.
                // With the greeting the page must also have been quiet for a second (3 s at most), so
                // the cookies are the ones the server finished with.
                // A refresh of a known account takes the session the moment the greeting shows
                // (the first-sign-in settling wait is for the visible sign-in, not for this).
                let greetingReady = fresh && probe.name != nil
                let proven = greetingReady
                    || (fresh && probe.name == nil && self.leftSite && attempt >= 30 && !webView.isLoading)
                if urlIsLogin || probe.loginPrompt {
                    self.autoClickLogin()
                    return
                }
                if proven {
                    self.handoff(name: probe.name)
                    return
                }
                if attempt >= 50 {
                    self.fallBack()
                    return
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak self] in
                    self?.probeAuthentication(generation: generation, attempt: attempt + 1)
                }
            }
        }
    }

    private func autoClickLogin() {
        guard !done, !autoClickLoop else { return }
        autoClickLoop = true
        clickLogin()
    }

    private func clickLogin() {
        guard !done, let webView else {
            autoClickLoop = false
            return
        }
        let gen = pageGeneration
        if autoClicks >= 50 {
            fallBack()
            return
        }
        autoClicks += 1
        webView.evaluateJavaScript(SsoScripts.autoClickScript) { [weak self] result, _ in
            guard let self, !self.done else { return }
            if (result as? String) == "clicked" {
                self.autoClickLoop = false
            } else if gen == self.pageGeneration {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak self] in
                    self?.clickLogin()
                }
            } else {
                self.autoClickLoop = false
            }
        }
    }
}

/// Run a silent sign-in inside the app's own view, out of sight and untouchable, rather than
/// presenting it. While any view controller is presented, the app's glass controls (tab bar,
/// header buttons, segmented controls) have to hide, so an invisible presented sign-in used to
/// make the whole interface vanish for as long as it took.
private func showSilently(_ vc: SsoViewController) -> Bool {
    guard let root = activeKeyWindow()?.rootViewController else { return false }
    root.addChild(vc)
    vc.view.frame = root.view.bounds
    vc.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    vc.view.isUserInteractionEnabled = false
    // Just above the app's drawing, under every glass view.
    root.view.insertSubview(vc.view, at: min(1, root.view.subviews.count))
    vc.didMove(toParent: root)
    return true
}

// MARK: - FFI Entry Points

@_cdecl("npgo_ios_open_sso")
public func npgo_ios_open_sso(
    _ urlPtr: UnsafePointer<CChar>?,
    _ autoLogin: Bool,
    _ silent: Bool,
    _ clearNpgo: Bool
) -> Bool {
    let url = urlPtr.map { String(cString: $0) } ?? SsoScripts.siteUrl
    DispatchQueue.main.async {
        if silent {
            let vc = SsoViewController(
                initialUrl: url, autoLogin: autoLogin, silent: true, clearNpgo: clearNpgo
            )
            if !showSilently(vc) {
                npgo_ios_on_sso_cancelled()
            }
            return
        }
        guard let presenter = topViewController() else {
            npgo_ios_on_sso_cancelled()
            return
        }
        let vc = SsoViewController(
            initialUrl: url,
            autoLogin: autoLogin,
            silent: silent,
            clearNpgo: clearNpgo
        )
        presenter.present(vc, animated: !silent)
    }
    return true
}

@_cdecl("npgo_ios_start_background_refresh")
public func npgo_ios_start_background_refresh(_ urlPtr: UnsafePointer<CChar>?) {
    let url = urlPtr.map { String(cString: $0) } ?? SsoScripts.siteUrl
    BackgroundSsoRefresh.start(url: url)
}

@_cdecl("npgo_ios_cancel_background_refresh")
public func npgo_ios_cancel_background_refresh() {
    BackgroundSsoRefresh.cancel()
}
