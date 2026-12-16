import UIKit
import WebKit

// The Library tab: the library's own room and seat booking site (LibCal) in a web view, with the
// student's Microsoft sign-in kept between launches. The page sits above the egui view and below
// the tab bar, like the native Settings screens; Rust only says when it is showing.

@_cdecl("npgo_ios_show_library")
public func npgo_ios_show_library(_ visible: Bool, _ dark: Bool) {
    DispatchQueue.main.async { NativeLibrary.shared.show(visible: visible, dark: dark) }
}

private let libraryBase = "https://np-sg.libcal.com"

private let libraryCategories: [(title: String, path: String)] = [
    ("Discussion", "/reserve/discussion"),
    ("Collab", "/reserve/collab"),
    ("Study", "/reserve/study"),
    ("Pods", "/reserve/recordingpod"),
]

/// Hides the booking site's own banner, footer and breadcrumbs, which the app already provides.
private let libraryStyleScript = """
var style = document.createElement('style');
style.textContent = '#s-lc-public-header, #s-lc-public-footer, .s-lc-public-header-banner { display: none !important; } body { -webkit-text-size-adjust: 100%; }';
(document.head || document.documentElement).appendChild(style);
"""

final class NativeLibrary: NSObject {
    static let shared = NativeLibrary()

    private var wantsVisible = false
    private var dark = true
    private var page: LibraryPageView?

    func show(visible: Bool, dark: Bool) {
        wantsVisible = visible
        self.dark = dark
        if let page {
            page.apply(theme: NativeSettings.shared.theme, dark: dark)
            page.setShown(visible)
        } else if visible, let host = LiquidGlass.hostView() {
            install(in: host)
        }
    }

    private func install(in host: UIView) {
        let view = LibraryPageView()
        page = view
        host.addSubview(view)
        view.apply(theme: NativeSettings.shared.theme, dark: dark)
        view.setShown(true)
    }

    /// Called every frame by the tab bar: keep the page just under the bar and clear of it.
    func keepBelow(_ cover: UIView, in host: UIView, barTop: CGFloat) {
        guard wantsVisible else { return }
        if page == nil {
            install(in: host)
        }
        guard let view = page else { return }
        if view.superview !== host {
            host.addSubview(view)
        }
        let subviews = host.subviews
        if subviews.count < 2 || subviews[subviews.count - 2] !== view || subviews.last !== cover {
            host.insertSubview(view, belowSubview: cover)
        }
        if view.frame != host.bounds {
            view.frame = host.bounds
        }
        view.setInsets(top: host.safeAreaInsets.top, bottom: max(0, host.bounds.height - barTop))
    }
}

private final class LibraryPageView: UIView, WKNavigationDelegate, WKUIDelegate {
    private let header = UIView()
    private let titleLabel = UILabel()
    private let segmented = UISegmentedControl(items: libraryCategories.map { $0.title })
    /// A tick for every category the finger slides over, like the other segmented controls.
    private var dragHaptics: DragHaptics?
    private let progress = UIProgressView(progressViewStyle: .bar)
    private let webView: WKWebView
    private let refresh = UIRefreshControl()
    private var progressObservation: NSKeyValueObservation?
    private var topInset: CGFloat = 0
    private var bottomInset: CGFloat = 0
    private var loadedOnce = false

    override init(frame: CGRect) {
        let configuration = WKWebViewConfiguration()
        // The default store keeps the Microsoft and LibCal cookies between launches.
        configuration.websiteDataStore = WKWebsiteDataStore.default()
        configuration.allowsInlineMediaPlayback = true
        let script = WKUserScript(source: libraryStyleScript, injectionTime: .atDocumentEnd, forMainFrameOnly: true)
        configuration.userContentController.addUserScript(script)
        webView = WKWebView(frame: .zero, configuration: configuration)
        super.init(frame: frame)

        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.allowsBackForwardNavigationGestures = true
        webView.scrollView.contentInsetAdjustmentBehavior = .never
        webView.scrollView.refreshControl = refresh
        refresh.addTarget(self, action: #selector(reload), for: .valueChanged)
        progressObservation = webView.observe(\.estimatedProgress, options: [.new]) { [weak self] view, _ in
            self?.progressChanged(view.estimatedProgress)
        }
        addSubview(webView)

        titleLabel.text = "Library"
        titleLabel.font = UIFont.systemFont(ofSize: 34, weight: .bold)
        header.addSubview(titleLabel)

        segmented.selectedSegmentIndex = 0
        segmented.addTarget(self, action: #selector(categoryChanged), for: .valueChanged)
        dragHaptics = DragHaptics(on: segmented) { [weak self] in self?.segmented.numberOfSegments ?? 0 }
        header.addSubview(segmented)

        progress.progress = 0
        progress.alpha = 0
        header.addSubview(progress)
        addSubview(header)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func apply(theme: NativeSettingsTheme, dark: Bool) {
        let style: UIUserInterfaceStyle = dark ? .dark : .light
        if overrideUserInterfaceStyle != style {
            overrideUserInterfaceStyle = style
        }
        backgroundColor = theme.background
        header.backgroundColor = theme.background
        webView.isOpaque = false
        webView.backgroundColor = theme.background
        webView.scrollView.backgroundColor = theme.background
        titleLabel.textColor = dark ? .white : .black
        progress.progressTintColor = theme.primary
    }

    func setShown(_ shown: Bool) {
        if shown {
            isHidden = false
            if !loadedOnce {
                loadedOnce = true
                loadCategory(0)
            }
            if alpha < 1 {
                UIView.animate(withDuration: 0.15) { self.alpha = 1 }
            }
        } else {
            isHidden = true
            alpha = 0
        }
    }

    func setInsets(top: CGFloat, bottom: CGFloat) {
        guard abs(top - topInset) > 0.5 || abs(bottom - bottomInset) > 0.5 else { return }
        topInset = top
        bottomInset = bottom
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let width = bounds.width
        let titleTop = topInset + 8
        titleLabel.frame = CGRect(x: 20, y: titleTop, width: max(0, width - 40), height: 41)
        segmented.frame = CGRect(x: 20, y: titleLabel.frame.maxY + 8, width: max(0, width - 40), height: 36)
        let headerHeight = segmented.frame.maxY + 12
        header.frame = CGRect(x: 0, y: 0, width: width, height: headerHeight)
        progress.frame = CGRect(x: 0, y: headerHeight - 2, width: width, height: 2)
        webView.frame = CGRect(x: 0, y: headerHeight, width: width, height: max(0, bounds.height - headerHeight))
        let insets = UIEdgeInsets(top: 0, left: 0, bottom: bottomInset, right: 0)
        if webView.scrollView.contentInset != insets {
            webView.scrollView.contentInset = insets
            webView.scrollView.scrollIndicatorInsets = insets
        }
    }

    private func loadCategory(_ index: Int) {
        guard index >= 0, index < libraryCategories.count,
              let url = URL(string: libraryBase + libraryCategories[index].path)
        else { return }
        webView.load(URLRequest(url: url))
    }

    @objc private func categoryChanged() {
        if dragHaptics?.justTicked(segmented.selectedSegmentIndex) != true {
            Haptics.selection()
        }
        loadCategory(segmented.selectedSegmentIndex)
    }

    @objc private func reload() {
        if webView.url == nil {
            loadCategory(segmented.selectedSegmentIndex)
        } else {
            webView.reload()
        }
    }

    private func progressChanged(_ value: Double) {
        progress.setProgress(Float(value), animated: true)
        UIView.animate(withDuration: 0.2) {
            self.progress.alpha = value >= 1 ? 0 : 1
        }
    }

    // MARK: WKNavigationDelegate

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        guard let url = navigationAction.request.url, let scheme = url.scheme?.lowercased() else {
            decisionHandler(.allow)
            return
        }
        // Web pages (including the Microsoft sign-in) stay in the page; phone, mail and other
        // app links go to the system.
        if scheme == "http" || scheme == "https" || scheme == "about" || scheme == "blob" || scheme == "data" {
            decisionHandler(.allow)
        } else {
            UIApplication.shared.open(url, options: [:], completionHandler: nil)
            decisionHandler(.cancel)
        }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        refresh.endRefreshing()
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        refresh.endRefreshing()
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        refresh.endRefreshing()
    }

    // MARK: WKUIDelegate

    /// Links that ask for a new window open in the same page.
    func webView(
        _ webView: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if navigationAction.targetFrame == nil || navigationAction.targetFrame?.isMainFrame == false {
            webView.load(navigationAction.request)
        }
        return nil
    }
}
