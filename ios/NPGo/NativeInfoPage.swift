import UIKit

// MARK: - Exam results and Balance, as native pages
//
// These two pages are described by Rust as plain data (a title, an optional header card and
// lists of rows) and drawn here with UIKit, pushed through the same navigation stack as
// Settings. UIKit does the slide, so no egui frame has to be built while the page comes in.
//
// Rust owns all data: this file keeps nothing of its own except what is on screen.

/// One snapshot of the page, read leniently from the JSON.
private struct InfoPage {
    struct Row {
        let symbol: String
        let tint: UIColor
        let title: String
        let subtitle: String
        let value: String
        let pill: String
        let spinner: Bool
    }

    struct Section {
        let title: String
        let rows: [Row]
    }

    struct Hero {
        let symbol: String
        let tint: UIColor
        let title: String
        let subtitle: String
        let detail: String
    }

    var title = ""
    var hero: Hero?
    var loading = false
    var sections: [Section] = []

    init() {}

    init(_ raw: [String: Any]) {
        title = raw["title"] as? String ?? ""
        loading = (raw["loading"] as? NSNumber)?.boolValue ?? false
        if let hero = raw["hero"] as? [String: Any] {
            self.hero = Hero(
                symbol: hero["symbol"] as? String ?? "",
                tint: InfoPage.color(hero["tint"]),
                title: hero["title"] as? String ?? "",
                subtitle: hero["subtitle"] as? String ?? "",
                detail: hero["detail"] as? String ?? ""
            )
        }
        for section in raw["sections"] as? [[String: Any]] ?? [] {
            var rows: [Row] = []
            for row in section["rows"] as? [[String: Any]] ?? [] {
                rows.append(
                    Row(
                        symbol: row["symbol"] as? String ?? "",
                        tint: InfoPage.color(row["tint"]),
                        title: row["title"] as? String ?? "",
                        subtitle: row["subtitle"] as? String ?? "",
                        value: row["value"] as? String ?? "",
                        pill: row["pill"] as? String ?? "",
                        spinner: (row["spinner"] as? NSNumber)?.boolValue ?? false
                    )
                )
            }
            sections.append(Section(title: section["title"] as? String ?? "", rows: rows))
        }
    }

    private static func color(_ value: Any?) -> UIColor {
        guard let hex = (value as? NSNumber)?.uint32Value else { return .systemGray }
        return UIColor(
            red: CGFloat((hex >> 16) & 0xFF) / 255,
            green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255,
            alpha: 1
        )
    }
}

final class InfoPageViewController: UIViewController, UITableViewDataSource, UITableViewDelegate {
    /// "exams" or "balance".
    let screen: String

    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private let refresh = UIRefreshControl()
    private var page = InfoPage()
    private var lastRaw: NSDictionary = [:]
    private var pulledAt: Date?

    init(screen: String, values: NativeSettingsValues) {
        self.screen = screen
        super.init(nibName: nil, bundle: nil)
        navigationItem.largeTitleDisplayMode = .always
        read(values)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    /// The table is the page's whole view, so the large title follows its scrolling.
    override func loadView() {
        view = tableView
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.dataSource = self
        tableView.delegate = self
        tableView.cellLayoutMarginsFollowReadableWidth = true
        tableView.allowsSelection = false
        tableView.register(InfoHeroCell.self, forCellReuseIdentifier: "hero")
        tableView.register(InfoRowCell.self, forCellReuseIdentifier: "row")
        refresh.addTarget(self, action: #selector(pulled), for: .valueChanged)
        tableView.refreshControl = refresh
        applyStyle()
    }

    func applyStyle() {
        guard isViewLoaded else { return }
        let theme = NativeSettings.shared.theme
        tableView.backgroundColor = theme.background
        tableView.separatorColor = theme.divider
        for cell in tableView.visibleCells {
            cell.backgroundColor = theme.surface
            (cell as? InfoRowCell)?.applyTint(theme.primary)
        }
    }

    /// Take a new snapshot. Nothing happens when it is the same as the one on screen, so a
    /// page that is being scrolled or dragged is never rebuilt under the finger.
    func apply(values: NativeSettingsValues) {
        let changed = read(values)
        if changed, isViewLoaded {
            tableView.reloadData()
        }
        finishRefreshIfIdle()
    }

    @discardableResult
    private func read(_ values: NativeSettingsValues) -> Bool {
        guard let raw = values.raw["page"] as? [String: Any] else { return false }
        let snapshot = raw as NSDictionary
        guard !snapshot.isEqual(lastRaw) else { return false }
        lastRaw = snapshot
        page = InfoPage(raw)
        title = page.title
        return true
    }

    // MARK: Pull to refresh

    @objc private func pulled() {
        pulledAt = Date()
        Haptics.light()
        NativeSettings.shared.change("refresh", "")
        // Rust does not say when a refresh is over: spin for a moment at least, and until the
        // page stops loading. A refresh that never answers is let go after a while.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) { [weak self] in
            self?.finishRefreshIfIdle()
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 12.0) { [weak self] in
            self?.endRefreshing()
        }
    }

    private func finishRefreshIfIdle() {
        guard refresh.isRefreshing, let pulledAt, !page.loading,
              Date().timeIntervalSince(pulledAt) >= 0.9
        else { return }
        endRefreshing()
    }

    private func endRefreshing() {
        pulledAt = nil
        if refresh.isRefreshing {
            refresh.endRefreshing()
        }
    }

    // MARK: Table

    private var heroOffset: Int { page.hero == nil ? 0 : 1 }

    func numberOfSections(in tableView: UITableView) -> Int {
        heroOffset + page.sections.count
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        if section < heroOffset { return 1 }
        return page.sections[section - heroOffset].rows.count
    }

    func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        if section < heroOffset { return nil }
        let title = page.sections[section - heroOffset].title
        return title.isEmpty ? nil : title
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let theme = NativeSettings.shared.theme
        if indexPath.section < heroOffset, let hero = page.hero {
            let cell = tableView.dequeueReusableCell(withIdentifier: "hero", for: indexPath) as! InfoHeroCell
            cell.configure(hero.symbol, tint: hero.tint, title: hero.title, subtitle: hero.subtitle, detail: hero.detail)
            cell.backgroundColor = theme.surface
            return cell
        }
        let row = page.sections[indexPath.section - heroOffset].rows[indexPath.row]
        let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: indexPath) as! InfoRowCell
        cell.configure(row.symbol, tint: row.tint, title: row.title, subtitle: row.subtitle, value: row.value, pill: row.pill, spinner: row.spinner)
        cell.applyTint(theme.primary)
        cell.backgroundColor = theme.surface
        return cell
    }

    func tableView(_ tableView: UITableView, willDisplayHeaderView view: UIView, forSection section: Int) {
        // Section titles read like Settings: small, secondary, in the app's text colours.
        (view as? UITableViewHeaderFooterView)?.textLabel?.textColor = .secondaryLabel
    }
}

// MARK: - Cells

/// The header card: a coloured symbol tile with the title, subtitle and detail beside it.
private final class InfoHeroCell: UITableViewCell {
    private let tile = UIView()
    private let icon = UIImageView()
    private let titleLabel = UILabel()
    private let subtitleLabel = UILabel()
    private let detailLabel = UILabel()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        isAccessibilityElement = false

        tile.layer.cornerRadius = 16
        tile.layer.cornerCurve = .continuous
        icon.contentMode = .center
        icon.tintColor = .white
        icon.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: 26, weight: .semibold)
        tile.addSubview(icon)
        icon.translatesAutoresizingMaskIntoConstraints = false

        titleLabel.font = UIFont.systemFont(ofSize: 21, weight: .bold)
        titleLabel.numberOfLines = 0
        subtitleLabel.font = UIFont.systemFont(ofSize: 15, weight: .semibold)
        subtitleLabel.textColor = .secondaryLabel
        subtitleLabel.numberOfLines = 0
        detailLabel.font = UIFont.systemFont(ofSize: 14)
        detailLabel.textColor = .secondaryLabel
        detailLabel.numberOfLines = 0

        let texts = UIStackView(arrangedSubviews: [titleLabel, subtitleLabel, detailLabel])
        texts.axis = .vertical
        texts.spacing = 3
        let stack = UIStackView(arrangedSubviews: [tile, texts])
        stack.axis = .horizontal
        stack.alignment = .center
        stack.spacing = 14
        stack.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(stack)

        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            tile.widthAnchor.constraint(equalToConstant: 56),
            tile.heightAnchor.constraint(equalToConstant: 56),
            icon.centerXAnchor.constraint(equalTo: tile.centerXAnchor),
            icon.centerYAnchor.constraint(equalTo: tile.centerYAnchor),
            stack.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 16),
            stack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -16),
            stack.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(_ symbol: String, tint: UIColor, title: String, subtitle: String, detail: String) {
        tile.backgroundColor = tint
        icon.image = UIImage(systemName: symbol)
        titleLabel.text = title
        subtitleLabel.text = subtitle
        subtitleLabel.isHidden = subtitle.isEmpty
        detailLabel.text = detail
        detailLabel.isHidden = detail.isEmpty
    }
}

/// A grade, drawn as a small rounded tag.
private final class InfoPillLabel: UILabel {
    private let inset = UIEdgeInsets(top: 4, left: 11, bottom: 4, right: 11)

    override init(frame: CGRect) {
        super.init(frame: frame)
        font = UIFont.systemFont(ofSize: 15, weight: .semibold)
        textAlignment = .center
        layer.masksToBounds = true
        layer.cornerCurve = .continuous
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override var intrinsicContentSize: CGSize {
        let base = super.intrinsicContentSize
        return CGSize(width: max(base.width + inset.left + inset.right, 38), height: base.height + inset.top + inset.bottom)
    }

    override func drawText(in rect: CGRect) {
        super.drawText(in: rect.inset(by: inset))
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        layer.cornerRadius = bounds.height / 2
    }
}

/// A list row: optional coloured symbol, title with optional subtitle, and a value, a grade
/// tag or a spinner on the right.
private final class InfoRowCell: UITableViewCell {
    private let valueLabel = UILabel()
    private let pillLabel = InfoPillLabel()
    private let spinnerView = UIActivityIndicatorView(style: .medium)

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        valueLabel.font = UIFont.systemFont(ofSize: 17)
        valueLabel.textColor = .secondaryLabel
        valueLabel.textAlignment = .right
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(
        _ symbol: String, tint: UIColor, title: String, subtitle: String,
        value: String, pill: String, spinner: Bool
    ) {
        var content = UIListContentConfiguration.subtitleCell()
        content.text = title
        content.textProperties.numberOfLines = 0
        content.secondaryText = subtitle.isEmpty ? nil : subtitle
        content.secondaryTextProperties.numberOfLines = 0
        content.secondaryTextProperties.color = .secondaryLabel
        content.secondaryTextProperties.font = UIFont.systemFont(ofSize: 14)
        if symbol.isEmpty {
            content.image = nil
        } else {
            content.image = UIImage(systemName: symbol)
            content.imageProperties.tintColor = tint
            content.imageProperties.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: 20, weight: .semibold)
            content.imageProperties.reservedLayoutSize = CGSize(width: 30, height: 30)
        }
        contentConfiguration = content

        if spinner {
            spinnerView.startAnimating()
            accessoryView = spinnerView
        } else if !pill.isEmpty {
            pillLabel.text = pill
            pillLabel.frame = CGRect(origin: .zero, size: pillLabel.intrinsicContentSize)
            accessoryView = pillLabel
        } else if !value.isEmpty {
            valueLabel.text = value
            valueLabel.frame = CGRect(origin: .zero, size: valueLabel.intrinsicContentSize)
            accessoryView = valueLabel
        } else {
            accessoryView = nil
        }
        accessibilityLabel = [title, subtitle, pill, value].filter { !$0.isEmpty }.joined(separator: ", ")
    }

    /// The grade tag takes the app's colour.
    func applyTint(_ color: UIColor) {
        pillLabel.textColor = color
        pillLabel.backgroundColor = color.withAlphaComponent(0.16)
    }
}
