import UIKit

// MARK: - A menu that stays open while its rows are ticked
//
// A system menu (`UIMenu`) closes the moment a row is tapped. The filters (the Deadlines tab's
// kinds, the campus map's kinds of mark) are ticked several at a time, so they use this popover
// instead: it shows the rows with their check marks, flips a mark the moment a row is tapped, and
// stays until the student taps outside it. A row without a mark (an action) closes it.

/// One row: the check mark column, the title and, if given, an icon at the right.
private final class PopoverRow: UIControl {
    private let check = UIImageView(
        image: UIImage(systemName: "checkmark", withConfiguration: UIImage.SymbolConfiguration(weight: .semibold))
    )

    init(title: String, symbol: String?, checked: Bool?) {
        super.init(frame: .zero)
        let label = UILabel()
        label.text = title
        label.font = UIFont.preferredFont(forTextStyle: .body)
        label.textColor = .label
        label.numberOfLines = 1
        check.tintColor = .label
        check.contentMode = .scaleAspectFit
        check.setContentHuggingPriority(.required, for: .horizontal)
        check.widthAnchor.constraint(equalToConstant: 20).isActive = true
        check.alpha = checked == true ? 1 : 0
        var parts: [UIView] = [check, label]
        if let symbol, let image = UIImage(systemName: symbol) {
            let icon = UIImageView(image: image)
            icon.tintColor = .secondaryLabel
            icon.contentMode = .scaleAspectFit
            icon.setContentHuggingPriority(.required, for: .horizontal)
            parts.append(icon)
        }
        let stack = UIStackView(arrangedSubviews: parts)
        stack.axis = .horizontal
        stack.alignment = .center
        stack.spacing = 10
        stack.isUserInteractionEnabled = false
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 16),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -16),
            stack.topAnchor.constraint(equalTo: topAnchor, constant: 11),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -11),
            heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
        ])
        isAccessibilityElement = true
        accessibilityLabel = title
        accessibilityTraits = .button
        updateAccessibility(checked: checked)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override var isHighlighted: Bool {
        didSet {
            backgroundColor = isHighlighted ? UIColor.label.withAlphaComponent(0.10) : .clear
        }
    }

    func setChecked(_ on: Bool) {
        check.alpha = on ? 1 : 0
        updateAccessibility(checked: on)
    }

    private func updateAccessibility(checked: Bool?) {
        accessibilityValue = checked == nil ? nil : (checked == true ? "On" : "Off")
    }
}

final class TogglePopover: UIViewController, UIPopoverPresentationControllerDelegate {
    struct Row {
        let title: String
        let symbol: String?
        /// nil for an action row (it closes the popover); otherwise whether it is ticked.
        var checked: Bool?
        /// A divider is drawn above this row.
        let startsGroup: Bool
    }

    private var rows: [Row]
    private var views: [PopoverRow] = []
    private let onPick: (Int) -> Void
    /// A small grey heading above the rows, as a system menu's title is.
    private let heading: String?
    /// As wide as a system menu.
    private static let width: CGFloat = 250

    init(rows: [Row], heading: String? = nil, onPick: @escaping (Int) -> Void) {
        self.rows = rows
        self.heading = heading
        self.onPick = onPick
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .popover
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
        let stack = UIStackView()
        stack.axis = .vertical
        stack.alignment = .fill
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        if let heading, !heading.isEmpty {
            let label = UILabel()
            label.text = heading
            label.font = UIFont.systemFont(ofSize: 13, weight: .semibold)
            label.textColor = .secondaryLabel
            let holder = UIView()
            holder.addSubview(label)
            label.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([
                label.leadingAnchor.constraint(equalTo: holder.leadingAnchor, constant: 16),
                label.trailingAnchor.constraint(equalTo: holder.trailingAnchor, constant: -16),
                label.topAnchor.constraint(equalTo: holder.topAnchor, constant: 8),
                label.bottomAnchor.constraint(equalTo: holder.bottomAnchor, constant: -2),
            ])
            stack.addArrangedSubview(holder)
        }
        for (index, row) in rows.enumerated() {
            if row.startsGroup && index > 0 {
                let line = UIView()
                line.backgroundColor = UIColor.separator
                line.heightAnchor.constraint(equalToConstant: 1 / max(1, UIScreen.main.scale)).isActive = true
                let holder = UIView()
                holder.addSubview(line)
                line.translatesAutoresizingMaskIntoConstraints = false
                NSLayoutConstraint.activate([
                    line.leadingAnchor.constraint(equalTo: holder.leadingAnchor, constant: 16),
                    line.trailingAnchor.constraint(equalTo: holder.trailingAnchor, constant: -16),
                    line.topAnchor.constraint(equalTo: holder.topAnchor, constant: 4),
                    line.bottomAnchor.constraint(equalTo: holder.bottomAnchor, constant: -4),
                ])
                stack.addArrangedSubview(holder)
            }
            let control = PopoverRow(title: row.title, symbol: row.symbol, checked: row.checked)
            control.addAction(UIAction { [weak self] _ in self?.tapped(index) }, for: .touchUpInside)
            views.append(control)
            stack.addArrangedSubview(control)
        }
        NSLayoutConstraint.activate([
            stack.widthAnchor.constraint(equalToConstant: Self.width),
            stack.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            stack.topAnchor.constraint(equalTo: view.topAnchor, constant: 6),
        ])
        let fitted = stack.systemLayoutSizeFitting(
            CGSize(width: Self.width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        )
        preferredContentSize = CGSize(width: Self.width, height: fitted.height + 12)
    }

    private func tapped(_ index: Int) {
        guard rows.indices.contains(index) else { return }
        Haptics.light()
        if let on = rows[index].checked {
            // Ticked at once: the app's answer arrives a moment later and says the same.
            rows[index].checked = !on
            views[index].setChecked(!on)
            onPick(index)
        } else {
            let pick = onPick
            dismiss(animated: true) { pick(index) }
        }
    }

    // A popover, not a full-screen sheet, on an iPhone too.
    func adaptivePresentationStyle(
        for controller: UIPresentationController,
        traitCollection: UITraitCollection
    ) -> UIModalPresentationStyle {
        .none
    }

    // MARK: presenting

    /// The rows for a menu text: one entry per line, `A<TAB>title` (an action), `0<TAB>title` /
    /// `1<TAB>title` (a mark that is off / on) and `-` (a divider before the next row). The same
    /// text the pills' menus are made from, so a row's index is its pick.
    static func rows(from text: String) -> [Row] {
        var rows: [Row] = []
        var divider = false
        for line in text.split(separator: "\n", omittingEmptySubsequences: true) {
            if line == "-" {
                divider = true
                continue
            }
            let parts = line.split(separator: "\t", maxSplits: 1, omittingEmptySubsequences: false)
            guard parts.count == 2 else { continue }
            let checked: Bool? = parts[0] == "1" ? true : (parts[0] == "0" ? false : nil)
            rows.append(Row(title: String(parts[1]), symbol: nil, checked: checked, startsGroup: divider))
            divider = false
        }
        return rows
    }

    /// Whether a menu text asks to stay open ("K" on its first line): only the Deadlines filter
    /// does. Every other menu is a system menu.
    static func keepsOpen(_ text: String) -> Bool {
        text.hasPrefix("K\n")
    }

    /// The controller to present from: the top one of the window.
    static func presenter(for view: UIView?) -> UIViewController? {
        var top = view?.window?.rootViewController
            ?? UIApplication.shared.connectedScenes
            .compactMap { ($0 as? UIWindowScene)?.windows.first(where: { $0.isKeyWindow }) }
            .first?.rootViewController
        while let next = top?.presentedViewController {
            top = next
        }
        return top
    }

    /// Show the popover under `source` (a button of the window).
    static func present(rows: [Row], heading: String? = nil, from source: UIView, onPick: @escaping (Int) -> Void) {
        guard !rows.isEmpty, let presenter = presenter(for: source), presenter.presentedViewController == nil else { return }
        let popover = TogglePopover(rows: rows, heading: heading, onPick: onPick)
        if let controller = popover.popoverPresentationController {
            // `sourceItem`, not `sourceView`: only then does iOS 26 grow the popover out of the
            // glass button and shrink it back, as the map's ... button does.
            if #available(iOS 16.0, *) {
                controller.sourceItem = source
            } else {
                controller.sourceView = source
                controller.sourceRect = source.bounds
            }
            controller.permittedArrowDirections = .up
            controller.delegate = popover
        }
        presenter.present(popover, animated: true)
    }

    /// Show the popover under a bar button item.
    static func present(
        rows: [Row], heading: String? = nil, from item: UIBarButtonItem, in presenter: UIViewController,
        onPick: @escaping (Int) -> Void
    ) {
        guard !rows.isEmpty, presenter.presentedViewController == nil else { return }
        let popover = TogglePopover(rows: rows, heading: heading, onPick: onPick)
        if let controller = popover.popoverPresentationController {
            controller.barButtonItem = item
            controller.permittedArrowDirections = .up
            controller.delegate = popover
        }
        presenter.present(popover, animated: true)
    }
}
