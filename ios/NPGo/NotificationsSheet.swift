import UIKit

// MARK: - Notifications, as a system sheet
//
// Notifications used to be drawn by the app's own renderer, frame by frame, which is why its
// slide never felt like Apple's. This is the real thing: a UINavigationController presented as a
// page sheet (UISheetPresentationController), so the rise, the spring, the rounded top corners,
// the dimmed page behind and the swipe down to close are the system's own, at the screen's full
// refresh rate.
//
// Rust still owns every piece of data. It sends a JSON snapshot (open / update) through the same
// calls as the native Settings screens, and this file reports what the student does back
// (notif_open, notif_back, notif_more, notif_ack, notif_poll, notif_submit, closed).
//
// Navigation inside the sheet belongs to UIKit: a tapped row pushes its page at once and tells
// Rust afterwards; Rust's screen is only used to decide what to show when the sheet opens.

// MARK: Model

struct NotifQuestion {
    let id: Int
    let text: String
    let options: [String]
    let choice: Int
}

struct NotifItem {
    let id: Int
    let kind: String
    let isPoll: Bool
    let title: String
    let date: String
    let body: String
    let preview: String
    let unread: Bool
    let opened: Bool
    let mandatory: Bool
    let acknowledged: Bool
    let questions: [NotifQuestion]
}

struct NotifModel {
    var raw: NSDictionary = [:]
    var screen = "notifications"
    var detailId = 0
    var blocked = false
    var error = ""
    var emptyHint = ""
    var total = 0
    var shown = 0
    var pollStatus = ""
    var status = ""
    var items: [NotifItem] = []

    init() {}

    init(json: String) {
        guard let data = json.data(using: .utf8),
              let top = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else { return }
        raw = top as NSDictionary
        screen = top["screen"] as? String ?? "notifications"
        detailId = (top["detail_id"] as? NSNumber)?.intValue ?? 0
        let page = top["notifications"] as? [String: Any] ?? [:]
        blocked = (page["blocked"] as? NSNumber)?.boolValue ?? false
        error = page["error"] as? String ?? ""
        emptyHint = page["empty_hint"] as? String ?? ""
        total = (page["total"] as? NSNumber)?.intValue ?? 0
        shown = (page["shown"] as? NSNumber)?.intValue ?? 0
        pollStatus = page["poll_status"] as? String ?? ""
        status = page["status"] as? String ?? ""
        for entry in page["items"] as? [[String: Any]] ?? [] {
            var questions: [NotifQuestion] = []
            for question in entry["questions"] as? [[String: Any]] ?? [] {
                questions.append(
                    NotifQuestion(
                        id: (question["id"] as? NSNumber)?.intValue ?? 0,
                        text: question["question"] as? String ?? "",
                        options: question["options"] as? [String] ?? [],
                        choice: (question["choice"] as? NSNumber)?.intValue ?? 0
                    )
                )
            }
            items.append(
                NotifItem(
                    id: (entry["id"] as? NSNumber)?.intValue ?? 0,
                    kind: entry["kind"] as? String ?? "",
                    isPoll: (entry["is_poll"] as? NSNumber)?.boolValue ?? false,
                    title: entry["title"] as? String ?? "",
                    date: entry["date"] as? String ?? "",
                    body: entry["body"] as? String ?? "",
                    preview: entry["preview"] as? String ?? "",
                    unread: (entry["unread"] as? NSNumber)?.boolValue ?? false,
                    opened: (entry["opened"] as? NSNumber)?.boolValue ?? false,
                    mandatory: (entry["mandatory"] as? NSNumber)?.boolValue ?? false,
                    acknowledged: (entry["acknowledged"] as? NSNumber)?.boolValue ?? false,
                    questions: questions
                )
            )
        }
    }

    func item(_ id: Int) -> NotifItem? {
        items.first(where: { $0.id == id })
    }
}

// MARK: Presenter

final class NotificationsSheet: NSObject, UIAdaptivePresentationControllerDelegate, UINavigationControllerDelegate {
    static let shared = NotificationsSheet()

    /// The sheet is on screen or on its way up.
    private(set) var isActive = false
    private(set) var model = NotifModel()

    private var nav: UINavigationController?
    private var list: NotifListViewController?
    private var detail: NotifDetailViewController?
    private var openAttempts = 0
    private var closeWhenShown = false

    // MARK: From Rust

    func open(json: String) {
        model = NotifModel(json: json)
        if isActive {
            reload()
            return
        }
        guard let root = activeKeyWindow()?.rootViewController else { return }
        // Another full-screen page (a sign-in window, say) is up: try again shortly.
        if root.presentedViewController != nil {
            openAttempts += 1
            guard openAttempts < 40 else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
                guard let self, !self.isActive else { return }
                self.open(json: json)
            }
            return
        }
        openAttempts = 0

        let list = NotifListViewController(sheet: self)
        let nav = UINavigationController(rootViewController: list)
        nav.delegate = self
        nav.navigationBar.prefersLargeTitles = true
        nav.modalPresentationStyle = .pageSheet
        if let sheet = nav.sheetPresentationController {
            sheet.detents = [.large()]
            sheet.prefersGrabberVisible = false
        }
        nav.presentationController?.delegate = self
        self.list = list
        self.nav = nav
        isActive = true
        closeWhenShown = false
        applyStyle()
        // Opened while a notification was already showing: start on its page.
        if model.screen == "notification_detail", model.item(model.detailId) != nil {
            let page = NotifDetailViewController(sheet: self, id: model.detailId)
            detail = page
            nav.setViewControllers([list, page], animated: false)
        }
        root.present(nav, animated: true) { [weak self] in
            guard let self else { return }
            if self.closeWhenShown {
                self.close()
                return
            }
            NativeSettings.shared.change("shown", "notifications")
        }
    }

    func update(json: String) {
        let fresh = NotifModel(json: json)
        guard !fresh.raw.isEqual(model.raw) else { return }
        model = fresh
        reload()
    }

    /// Rust took the app to another page: go away. Nothing is reported back.
    func close() {
        guard isActive else { return }
        guard let nav else {
            reset()
            return
        }
        if nav.presentingViewController == nil {
            // Not up yet: leave as soon as it is.
            closeWhenShown = true
            return
        }
        nav.presentingViewController?.dismiss(animated: true)
        reset()
    }

    func applyStyle() {
        let theme = NativeSettings.shared.theme
        nav?.overrideUserInterfaceStyle = theme.dark ? .dark : .light
        nav?.view.tintColor = theme.primary
        list?.applyStyle()
        detail?.applyStyle()
    }

    private func reload() {
        list?.reload()
        detail?.reload()
    }

    private func reset() {
        isActive = false
        nav = nil
        list = nil
        detail = nil
        closeWhenShown = false
    }

    // MARK: From the pages

    func closeTapped() {
        guard isActive, let nav else { return }
        Haptics.light()
        nav.presentingViewController?.dismiss(animated: true) { [weak self] in
            self?.dismissed()
        }
    }

    func openDetail(id: Int) {
        guard let nav, detail == nil, nav.transitionCoordinator == nil else { return }
        let page = NotifDetailViewController(sheet: self, id: id)
        detail = page
        nav.pushViewController(page, animated: true)
        NativeSettings.shared.change("notif_open", String(id))
    }

    func loadMore() {
        Haptics.light()
        NativeSettings.shared.change("notif_more", "")
    }

    func acknowledge(id: Int) {
        Haptics.light()
        NativeSettings.shared.change("notif_ack", String(id))
    }

    func choose(id: Int, question: Int, option: Int) {
        Haptics.selection()
        NativeSettings.shared.change("notif_poll", "\(id):\(question):\(option)")
    }

    func submit(id: Int) {
        Haptics.light()
        NativeSettings.shared.change("notif_submit", String(id))
    }

    /// The student closed the sheet (the X or a swipe down): the app follows.
    private func dismissed() {
        guard isActive else { return }
        reset()
        NativeSettings.shared.change("closed", "")
    }

    // MARK: Delegates

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        dismissed()
    }

    func navigationController(
        _ navigationController: UINavigationController,
        didShow viewController: UIViewController,
        animated: Bool
    ) {
        // Back to the list, by the button or by the swipe.
        if viewController === list, detail != nil {
            detail = nil
            NativeSettings.shared.change("notif_back", "")
        }
    }
}

// MARK: - Shared bits

/// A small rounded tag: the kind of notification, NEW, ACTION REQUIRED...
private final class NotifPill: UILabel {
    private let inset = UIEdgeInsets(top: 3, left: 9, bottom: 3, right: 9)

    init(_ text: String, color: UIColor, solid: Bool) {
        super.init(frame: .zero)
        self.text = text
        font = UIFont.systemFont(ofSize: 11, weight: .bold)
        textAlignment = .center
        layer.masksToBounds = true
        layer.cornerCurve = .continuous
        if solid {
            textColor = .white
            backgroundColor = color
        } else {
            textColor = color
            backgroundColor = color.withAlphaComponent(0.16)
        }
        setContentHuggingPriority(.required, for: .horizontal)
        setContentCompressionResistancePriority(.required, for: .horizontal)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override var intrinsicContentSize: CGSize {
        let base = super.intrinsicContentSize
        return CGSize(width: base.width + inset.left + inset.right, height: base.height + inset.top + inset.bottom)
    }

    override func drawText(in rect: CGRect) {
        super.drawText(in: rect.inset(by: inset))
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        layer.cornerRadius = bounds.height / 2
    }
}

/// A horizontal row of pills that does not stretch them.
private func pillRow(for item: NotifItem, includeUnread: Bool, includeOpened: Bool) -> UIStackView {
    let primary = NativeSettings.shared.theme.primary
    let row = UIStackView()
    row.axis = .horizontal
    row.alignment = .center
    row.spacing = 6
    row.addArrangedSubview(NotifPill(item.kind.uppercased(), color: primary, solid: false))
    if includeUnread, item.unread {
        row.addArrangedSubview(NotifPill("NEW", color: primary, solid: true))
    }
    if item.mandatory, !item.acknowledged {
        row.addArrangedSubview(NotifPill("ACTION REQUIRED", color: .systemRed, solid: false))
    }
    if item.acknowledged {
        row.addArrangedSubview(NotifPill("ACKNOWLEDGED", color: .systemGreen, solid: false))
    } else if includeOpened, item.opened {
        row.addArrangedSubview(NotifPill("OPENED", color: .systemBlue, solid: false))
    }
    let spacer = UIView()
    spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
    row.addArrangedSubview(spacer)
    return row
}

private func clearArranged(_ stack: UIStackView) {
    for view in stack.arrangedSubviews {
        stack.removeArrangedSubview(view)
        view.removeFromSuperview()
    }
}

/// A line of centred, tinted text on a plain row (Load more, Submit, Acknowledge).
private func buttonContent(_ title: String, symbol: String?, color: UIColor) -> UIListContentConfiguration {
    var content = UIListContentConfiguration.cell()
    content.text = title
    content.textProperties.alignment = .center
    content.textProperties.color = color
    content.textProperties.font = UIFont.systemFont(ofSize: 17, weight: .semibold)
    if let symbol {
        content.image = UIImage(systemName: symbol)
        content.imageProperties.tintColor = color
    }
    return content
}

// MARK: - The list

private final class NotifCell: UITableViewCell {
    private let stack = UIStackView()
    private let pills = UIStackView()
    private let titleLabel = UILabel()
    private let dateLabel = UILabel()
    private let previewLabel = UILabel()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        accessoryType = .disclosureIndicator
        titleLabel.font = UIFont.systemFont(ofSize: 16, weight: .semibold)
        titleLabel.numberOfLines = 0
        dateLabel.font = UIFont.systemFont(ofSize: 13)
        dateLabel.textColor = .secondaryLabel
        previewLabel.font = UIFont.systemFont(ofSize: 14)
        previewLabel.textColor = .secondaryLabel
        previewLabel.numberOfLines = 2
        pills.axis = .vertical
        stack.axis = .vertical
        stack.spacing = 5
        stack.translatesAutoresizingMaskIntoConstraints = false
        for view in [pills, titleLabel, dateLabel, previewLabel] {
            stack.addArrangedSubview(view)
        }
        contentView.addSubview(stack)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 12),
            stack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -12),
            stack.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(_ item: NotifItem) {
        clearArranged(pills)
        pills.addArrangedSubview(pillRow(for: item, includeUnread: true, includeOpened: true))
        titleLabel.text = item.title
        dateLabel.text = item.date
        dateLabel.isHidden = item.date.isEmpty
        previewLabel.text = item.preview
        previewLabel.isHidden = item.preview.isEmpty
        accessibilityLabel = [item.kind, item.unread ? "new" : "", item.title, item.date, item.preview]
            .filter { !$0.isEmpty }
            .joined(separator: ", ")
    }
}

/// "No notifications": a plain symbol, a title and a line, centred.
private final class NotifEmptyCell: UITableViewCell {
    private let icon = UIImageView()
    private let titleLabel = UILabel()
    private let hintLabel = UILabel()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        icon.image = UIImage(systemName: "bell.slash")
        icon.contentMode = .scaleAspectFit
        icon.tintColor = .label
        icon.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: 38, weight: .regular)
        titleLabel.text = "No notifications"
        titleLabel.font = UIFont.systemFont(ofSize: 22, weight: .bold)
        titleLabel.textAlignment = .center
        hintLabel.font = UIFont.systemFont(ofSize: 16)
        hintLabel.textColor = .secondaryLabel
        hintLabel.textAlignment = .center
        hintLabel.numberOfLines = 0
        let stack = UIStackView(arrangedSubviews: [icon, titleLabel, hintLabel])
        stack.axis = .vertical
        stack.alignment = .fill
        stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(stack)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            icon.heightAnchor.constraint(equalToConstant: 48),
            stack.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 26),
            stack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -26),
            stack.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(hint: String) {
        hintLabel.text = hint
        hintLabel.isHidden = hint.isEmpty
        accessibilityLabel = ["No notifications", hint].filter { !$0.isEmpty }.joined(separator: ", ")
    }
}

private enum NotifListRow {
    case notice(symbol: String, tint: UIColor, text: String)
    case empty(hint: String)
    case item(NotifItem)
    case more
}

final class NotifListViewController: UIViewController, UITableViewDataSource, UITableViewDelegate {
    private unowned let sheet: NotificationsSheet
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private var sections: [[NotifListRow]] = []
    private var footer = ""

    init(sheet: NotificationsSheet) {
        self.sheet = sheet
        super.init(nibName: nil, bundle: nil)
        title = "Notifications"
        navigationItem.largeTitleDisplayMode = .always
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            barButtonSystemItem: .close, target: self, action: #selector(closeTapped)
        )
        rebuild()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func loadView() {
        view = tableView
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.dataSource = self
        tableView.delegate = self
        tableView.cellLayoutMarginsFollowReadableWidth = true
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 110
        tableView.register(NotifCell.self, forCellReuseIdentifier: "item")
        tableView.register(NotifEmptyCell.self, forCellReuseIdentifier: "empty")
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "plain")
        applyStyle()
    }

    @objc private func closeTapped() {
        sheet.closeTapped()
    }

    func applyStyle() {
        guard isViewLoaded else { return }
        let theme = NativeSettings.shared.theme
        tableView.backgroundColor = theme.background
        tableView.separatorColor = theme.divider
        tableView.reloadData()
    }

    func reload() {
        rebuild()
        if isViewLoaded {
            tableView.reloadData()
        }
    }

    private func rebuild() {
        let model = sheet.model
        var built: [[NotifListRow]] = []
        var notices: [NotifListRow] = []
        if model.blocked {
            notices.append(.notice(
                symbol: "exclamationmark.triangle.fill", tint: .systemOrange,
                text: "Notifications are blocked for this student account by the server."
            ))
        }
        if !model.error.isEmpty {
            notices.append(.notice(symbol: "exclamationmark.triangle.fill", tint: .systemOrange, text: model.error))
        }
        if !notices.isEmpty {
            built.append(notices)
        }
        if model.items.isEmpty {
            built.append([.empty(hint: model.emptyHint)])
        } else {
            built.append(model.items.map { NotifListRow.item($0) })
        }
        if model.shown < model.total {
            built.append([.more])
        }
        sections = built
        footer = model.status
    }

    // MARK: Table

    func numberOfSections(in tableView: UITableView) -> Int {
        sections.count
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        sections[section].count
    }

    func tableView(_ tableView: UITableView, titleForFooterInSection section: Int) -> String? {
        guard section == sections.count - 1, !footer.isEmpty else { return nil }
        return footer
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let theme = NativeSettings.shared.theme
        switch sections[indexPath.section][indexPath.row] {
        case .item(let item):
            let cell = tableView.dequeueReusableCell(withIdentifier: "item", for: indexPath) as! NotifCell
            cell.configure(item)
            cell.backgroundColor = theme.surface
            return cell
        case .empty(let hint):
            let cell = tableView.dequeueReusableCell(withIdentifier: "empty", for: indexPath) as! NotifEmptyCell
            cell.configure(hint: hint)
            cell.backgroundColor = theme.surface
            return cell
        case .notice(let symbol, let tint, let text):
            let cell = tableView.dequeueReusableCell(withIdentifier: "plain", for: indexPath)
            var content = UIListContentConfiguration.cell()
            content.text = text
            content.textProperties.numberOfLines = 0
            content.image = UIImage(systemName: symbol)
            content.imageProperties.tintColor = tint
            cell.contentConfiguration = content
            cell.accessoryType = .none
            cell.selectionStyle = .none
            cell.backgroundColor = theme.surface
            return cell
        case .more:
            let cell = tableView.dequeueReusableCell(withIdentifier: "plain", for: indexPath)
            cell.contentConfiguration = buttonContent("Load more", symbol: nil, color: theme.primary)
            cell.accessoryType = .none
            cell.selectionStyle = .default
            cell.backgroundColor = theme.surface
            return cell
        }
    }

    func tableView(_ tableView: UITableView, shouldHighlightRowAt indexPath: IndexPath) -> Bool {
        switch sections[indexPath.section][indexPath.row] {
        case .item, .more: return true
        default: return false
        }
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        switch sections[indexPath.section][indexPath.row] {
        case .item(let item):
            Haptics.selection()
            sheet.openDetail(id: item.id)
        case .more:
            sheet.loadMore()
        default:
            break
        }
    }
}

// MARK: - One notification

private final class NotifHeaderCell: UITableViewCell {
    private let stack = UIStackView()
    private let pills = UIStackView()
    private let titleLabel = UILabel()
    private let dateLabel = UILabel()
    private let bodyView = UITextView()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        titleLabel.font = UIFont.systemFont(ofSize: 21, weight: .bold)
        titleLabel.numberOfLines = 0
        dateLabel.font = UIFont.systemFont(ofSize: 13)
        dateLabel.textColor = .secondaryLabel
        bodyView.isEditable = false
        bodyView.isScrollEnabled = false
        bodyView.backgroundColor = .clear
        bodyView.textContainerInset = .zero
        bodyView.textContainer.lineFragmentPadding = 0
        bodyView.dataDetectorTypes = [.link, .phoneNumber]
        bodyView.font = UIFont.systemFont(ofSize: 16)
        bodyView.textColor = .label
        pills.axis = .vertical
        stack.axis = .vertical
        stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false
        for view in [pills, titleLabel, dateLabel, bodyView] {
            stack.addArrangedSubview(view)
        }
        stack.setCustomSpacing(12, after: dateLabel)
        contentView.addSubview(stack)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 14),
            stack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -14),
            stack.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(_ item: NotifItem, tint: UIColor) {
        clearArranged(pills)
        pills.addArrangedSubview(pillRow(for: item, includeUnread: false, includeOpened: false))
        titleLabel.text = item.title
        dateLabel.text = item.date
        dateLabel.isHidden = item.date.isEmpty
        bodyView.text = item.body
        bodyView.linkTextAttributes = [.foregroundColor: tint]
        bodyView.isHidden = item.body.isEmpty
    }
}

private enum NotifDetailRow {
    case header(NotifItem)
    case option(question: NotifQuestion, index: Int)
    case submit
    case acknowledge(NotifItem)
    case message(String)
}

final class NotifDetailViewController: UIViewController, UITableViewDataSource, UITableViewDelegate {
    private unowned let sheet: NotificationsSheet
    private let id: Int
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private var sections: [(title: String, rows: [NotifDetailRow])] = []
    private var footer = ""

    init(sheet: NotificationsSheet, id: Int) {
        self.sheet = sheet
        self.id = id
        super.init(nibName: nil, bundle: nil)
        title = "Notification"
        navigationItem.largeTitleDisplayMode = .never
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            barButtonSystemItem: .close, target: self, action: #selector(closeTapped)
        )
        rebuild()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func loadView() {
        view = tableView
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.dataSource = self
        tableView.delegate = self
        tableView.cellLayoutMarginsFollowReadableWidth = true
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 60
        tableView.register(NotifHeaderCell.self, forCellReuseIdentifier: "header")
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "plain")
        applyStyle()
    }

    @objc private func closeTapped() {
        sheet.closeTapped()
    }

    func applyStyle() {
        guard isViewLoaded else { return }
        let theme = NativeSettings.shared.theme
        tableView.backgroundColor = theme.background
        tableView.separatorColor = theme.divider
        tableView.reloadData()
    }

    func reload() {
        rebuild()
        if isViewLoaded {
            tableView.reloadData()
        }
    }

    private func rebuild() {
        let model = sheet.model
        var built: [(title: String, rows: [NotifDetailRow])] = []
        guard let item = model.item(id) else {
            built.append((title: "", rows: [.message(model.emptyHint.isEmpty ? "This notification is no longer available." : model.emptyHint)]))
            sections = built
            footer = ""
            return
        }
        built.append((title: "", rows: [.header(item)]))
        for (number, question) in item.questions.enumerated() {
            let rows = question.options.indices.map { NotifDetailRow.option(question: question, index: $0) }
            built.append((title: "\(number + 1). \(question.text)", rows: rows))
        }
        if !item.questions.isEmpty {
            built.append((title: "", rows: [.submit]))
        }
        built.append((title: "", rows: [.acknowledge(item)]))
        sections = built
        var notes: [String] = []
        if !model.pollStatus.isEmpty { notes.append(model.pollStatus) }
        if !model.status.isEmpty { notes.append(model.status) }
        footer = notes.joined(separator: "\n")
    }

    // MARK: Table

    func numberOfSections(in tableView: UITableView) -> Int {
        sections.count
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        sections[section].rows.count
    }

    func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        let text = sections[section].title
        return text.isEmpty ? nil : text
    }

    func tableView(_ tableView: UITableView, titleForFooterInSection section: Int) -> String? {
        guard section == sections.count - 1, !footer.isEmpty else { return nil }
        return footer
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let theme = NativeSettings.shared.theme
        let row = sections[indexPath.section].rows[indexPath.row]
        if case .header(let item) = row {
            let cell = tableView.dequeueReusableCell(withIdentifier: "header", for: indexPath) as! NotifHeaderCell
            cell.configure(item, tint: theme.primary)
            cell.backgroundColor = theme.surface
            return cell
        }
        let cell = tableView.dequeueReusableCell(withIdentifier: "plain", for: indexPath)
        cell.backgroundColor = theme.surface
        cell.accessoryType = .none
        cell.selectionStyle = .default
        switch row {
        case .option(let question, let index):
            let selected = question.choice == index
            var content = UIListContentConfiguration.cell()
            content.text = question.options[index]
            content.textProperties.numberOfLines = 0
            content.image = UIImage(systemName: selected ? "largecircle.fill.circle" : "circle")
            content.imageProperties.tintColor = selected ? theme.primary : UIColor.tertiaryLabel
            cell.contentConfiguration = content
        case .submit:
            cell.contentConfiguration = buttonContent("Submit answers", symbol: nil, color: theme.primary)
        case .acknowledge(let item):
            if item.acknowledged {
                cell.contentConfiguration = buttonContent("Acknowledged", symbol: "checkmark.circle.fill", color: .systemGreen)
                cell.selectionStyle = .none
            } else {
                cell.contentConfiguration = buttonContent("Acknowledge", symbol: nil, color: theme.primary)
            }
        case .message(let text):
            var content = UIListContentConfiguration.cell()
            content.text = text
            content.textProperties.numberOfLines = 0
            content.textProperties.color = .secondaryLabel
            cell.contentConfiguration = content
            cell.selectionStyle = .none
        case .header:
            break
        }
        return cell
    }

    func tableView(_ tableView: UITableView, shouldHighlightRowAt indexPath: IndexPath) -> Bool {
        switch sections[indexPath.section].rows[indexPath.row] {
        case .option, .submit: return true
        case .acknowledge(let item): return !item.acknowledged
        default: return false
        }
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        switch sections[indexPath.section].rows[indexPath.row] {
        case .option(let question, let index):
            sheet.choose(id: id, question: question.id, option: index)
        case .submit:
            sheet.submit(id: id)
        case .acknowledge(let item):
            if !item.acknowledged {
                sheet.acknowledge(id: id)
            }
        default:
            break
        }
    }
}
