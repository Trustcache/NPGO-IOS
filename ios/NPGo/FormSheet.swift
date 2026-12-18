import UIKit

// MARK: - The app's pop-up sheets, as system sheets
//
// Add class, Export, Import, Class details, Saved timetables and the late remark used to be drawn
// by the app's own renderer, frame by frame, which never moved like Apple's sheets. This is the
// real thing: a UINavigationController presented as a page sheet (UISheetPresentationController),
// so the rise, the spring, the rounded top corners, the dimmed page behind and the swipe down to
// close are the system's own at the screen's full refresh rate.
//
// One generic, JSON-driven sheet serves all of them. Rust owns every piece of state and sends a
// snapshot: a stack of pages, each with a title, optional left and right buttons and sections of
// rows (heading, value, field, segment, textbox, button, note, error, spinner, teacher). This
// file reports what the student does back (sheet_field, sheet_pick, sheet_tap, sheet_left,
// sheet_right, sheet_back, sheet_closed) and keeps nothing of its own.

@_cdecl("npgo_ios_open_native_sheet")
public func npgo_ios_open_native_sheet(_ json: UnsafePointer<CChar>?) {
    guard let json else { return }
    let text = String(cString: json)
    nativeSettingsOnMain { FormSheet.shared.open(json: text) }
}

@_cdecl("npgo_ios_update_native_sheet")
public func npgo_ios_update_native_sheet(_ json: UnsafePointer<CChar>?) {
    guard let json else { return }
    let text = String(cString: json)
    nativeSettingsOnMain { FormSheet.shared.update(json: text) }
}

@_cdecl("npgo_ios_close_native_sheet")
public func npgo_ios_close_native_sheet() {
    nativeSettingsOnMain { FormSheet.shared.close() }
}

// MARK: Model

private func formString(_ dict: [String: Any], _ key: String) -> String {
    if let text = dict[key] as? String { return text }
    return ""
}

private func formInt(_ dict: [String: Any], _ key: String) -> Int {
    return (dict[key] as? NSNumber)?.intValue ?? 0
}

private func formBool(_ dict: [String: Any], _ key: String) -> Bool {
    return (dict[key] as? NSNumber)?.boolValue ?? false
}

struct FormRow {
    let kind: String
    let id: String
    let text: String
    let title: String
    let subtitle: String
    let value: String
    let chevron: Bool
    let placeholder: String
    let maxLength: Int
    let keyboard: String
    let options: [String]
    let index: Int
    let editable: Bool
    let lines: Int
    let destructive: Bool
    let pill: String
    let name: String
    let email: String

    init(_ dict: [String: Any]) {
        kind = formString(dict, "t")
        id = formString(dict, "id")
        text = formString(dict, "text")
        title = formString(dict, "title")
        subtitle = formString(dict, "subtitle")
        value = formString(dict, "value")
        chevron = formBool(dict, "chevron")
        placeholder = formString(dict, "placeholder")
        maxLength = formInt(dict, "max")
        keyboard = formString(dict, "keyboard")
        options = dict["options"] as? [String] ?? []
        index = formInt(dict, "index")
        editable = formBool(dict, "editable")
        lines = max(formInt(dict, "lines"), 3)
        destructive = formBool(dict, "destructive")
        pill = formString(dict, "pill")
        name = formString(dict, "name")
        email = formString(dict, "email")
    }

    /// What decides the shape of the table: when this is unchanged the cells are updated where
    /// they are, so a keyboard that is up is never taken away by a refresh.
    var signature: String {
        let shape = [kind, id, options.joined(separator: ","), String(maxLength), String(chevron), String(editable)]
        let more = [String(lines), String(destructive), String(subtitle.isEmpty), String(pill.isEmpty), String(value.isEmpty)]
        return (shape + more).joined(separator: "|")
    }
}

struct FormSection {
    let header: String
    let rows: [FormRow]
}

struct FormPage {
    let title: String
    let left: String
    let right: String
    let sections: [FormSection]

    init(_ dict: [String: Any]) {
        title = formString(dict, "title")
        left = formString(dict, "left")
        right = formString(dict, "right")
        var built: [FormSection] = []
        for entry in dict["sections"] as? [[String: Any]] ?? [] {
            var rows: [FormRow] = []
            for row in entry["rows"] as? [[String: Any]] ?? [] {
                rows.append(FormRow(row))
            }
            built.append(FormSection(header: formString(entry, "header"), rows: rows))
        }
        sections = built
    }

    var signature: String {
        return sections.map { section in
            section.header + ":" + section.rows.map { $0.signature }.joined(separator: ";")
        }.joined(separator: "#")
    }
}

struct FormModel {
    var raw: NSDictionary = [:]
    var tall = false
    var pages: [FormPage] = []

    init() {}

    init(json: String) {
        guard let data = json.data(using: .utf8),
              let top = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else { return }
        raw = top as NSDictionary
        tall = formBool(top, "tall")
        for page in top["pages"] as? [[String: Any]] ?? [] {
            pages.append(FormPage(page))
        }
    }
}

// MARK: Presenter

final class FormSheet: NSObject, UIAdaptivePresentationControllerDelegate, UINavigationControllerDelegate {
    static let shared = FormSheet()

    private(set) var isActive = false
    private var model = FormModel()
    private var nav: UINavigationController?
    private var pages: [FormPageViewController] = []
    private var openAttempts = 0
    private var closeWhenShown = false
    /// The stack is being changed by Rust, not by the student: no "back" to report.
    private var programmaticPop = false
    private var shownDepth = 0

    // MARK: From Rust

    func open(json: String) {
        model = FormModel(json: json)
        present()
    }

    /// Present the sheet for the newest snapshot (`model`).
    private func present() {
        if isActive {
            syncStack()
            return
        }
        guard !model.pages.isEmpty, let root = activeKeyWindow()?.rootViewController else { return }
        // Something else is up (another sheet closing, a sign-in window): try again shortly.
        if root.presentedViewController != nil {
            openAttempts += 1
            guard openAttempts < 40 else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
                guard let self, !self.isActive, !self.model.pages.isEmpty else { return }
                self.present()
            }
            return
        }
        openAttempts = 0

        let first = FormPageViewController(sheet: self, index: 0)
        let nav = UINavigationController(rootViewController: first)
        nav.delegate = self
        nav.modalPresentationStyle = .pageSheet
        if let sheet = nav.sheetPresentationController {
            sheet.detents = model.tall ? [.large()] : [.medium(), .large()]
            sheet.prefersGrabberVisible = true
            sheet.prefersScrollingExpandsWhenScrolledToEdge = true
        }
        nav.presentationController?.delegate = self
        self.nav = nav
        pages = [first]
        shownDepth = 1
        isActive = true
        closeWhenShown = false
        applyStyle()
        // Opened with more than one page (the saved timetable under its list): start on the top.
        if model.pages.count > 1 {
            var all: [FormPageViewController] = [first]
            for index in 1..<model.pages.count {
                all.append(FormPageViewController(sheet: self, index: index))
            }
            pages = all
            shownDepth = all.count
            nav.setViewControllers(all, animated: false)
        }
        root.present(nav, animated: true) { [weak self] in
            guard let self else { return }
            if self.closeWhenShown {
                self.close()
            }
        }
    }

    func update(json: String) {
        let fresh = FormModel(json: json)
        if !isActive {
            // Not presented yet (waiting for another sheet to leave): remember the newest.
            model = fresh
            return
        }
        guard !fresh.raw.isEqual(model.raw) else { return }
        model = fresh
        syncStack()
    }

    /// Rust took the sheet away (it was finished, or the app went to another page).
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
        nav.view.endEditing(true)
        nav.presentingViewController?.dismiss(animated: true)
        reset()
    }

    func applyStyle() {
        let theme = NativeSettings.shared.theme
        nav?.overrideUserInterfaceStyle = theme.dark ? .dark : .light
        nav?.view.tintColor = theme.primary
        // An opaque background in the app's colours: the sheet no longer turns to glass (and its
        // text no longer changes colour) as it is dragged between its two heights.
        nav?.view.backgroundColor = theme.background
        for page in pages {
            page.applyStyle()
        }
    }

    private func reset() {
        isActive = false
        nav = nil
        pages = []
        closeWhenShown = false
        programmaticPop = false
        shownDepth = 0
    }

    // MARK: Keeping the stack and the pages in step with the snapshot

    private func syncStack() {
        guard let nav else { return }
        if nav.transitionCoordinator != nil {
            // A push or pop is moving: come back when it has finished.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
                self?.syncStack()
            }
            return
        }
        let wanted = model.pages.count
        if wanted > pages.count {
            let page = FormPageViewController(sheet: self, index: pages.count)
            pages.append(page)
            shownDepth = pages.count
            nav.pushViewController(page, animated: true)
        } else if wanted < pages.count, wanted >= 1 {
            programmaticPop = true
            pages = Array(pages.prefix(wanted))
            shownDepth = wanted
            nav.popToViewController(pages[wanted - 1], animated: true)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
                self?.programmaticPop = false
            }
        }
        for page in pages {
            page.refresh()
        }
    }

    func page(at index: Int) -> FormPage? {
        guard index >= 0, index < model.pages.count else { return nil }
        return model.pages[index]
    }

    /// A text field asked for the keyboard: give the sheet all its height.
    func expand() {
        guard let sheet = nav?.sheetPresentationController else { return }
        sheet.animateChanges {
            sheet.selectedDetentIdentifier = .large
        }
    }

    // MARK: From the pages

    func emit(_ key: String, _ value: String) {
        NativeSettings.shared.change(key, value)
    }

    // MARK: Delegates

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        // Swiped down: the app follows.
        guard isActive else { return }
        reset()
        emit("sheet_closed", "")
    }

    func navigationController(
        _ navigationController: UINavigationController,
        didShow viewController: UIViewController,
        animated: Bool
    ) {
        let depth = navigationController.viewControllers.count
        guard isActive else { return }
        if depth < pages.count, !programmaticPop {
            // Back to the page before, by the button or the swipe.
            pages = Array(pages.prefix(depth))
            shownDepth = depth
            emit("sheet_back", "")
        }
    }
}

// MARK: - One page of the sheet

private protocol FormCell: AnyObject {
    func configure(_ row: FormRow, page: FormPageViewController)
}

final class FormPageViewController: UITableViewController {
    private unowned let sheet: FormSheet
    private let index: Int
    private var shape = ""

    init(sheet: FormSheet, index: Int) {
        self.sheet = sheet
        self.index = index
        super.init(style: .insetGrouped)
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    var page: FormPage? {
        return sheet.page(at: index)
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.keyboardDismissMode = .interactive
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 52
        tableView.cellLayoutMarginsFollowReadableWidth = false
        navigationItem.largeTitleDisplayMode = .never
        shape = page?.signature ?? ""
        applyBarItems()
        applyStyle()
    }

    func applyStyle() {
        let theme = NativeSettings.shared.theme
        view.tintColor = theme.primary
        view.backgroundColor = theme.background
        tableView.backgroundColor = theme.background
        tableView.separatorColor = theme.divider
        for cell in tableView.visibleCells where !(cell is FormNoteCell) {
            cell.backgroundColor = theme.surface
        }
    }

    private func applyBarItems() {
        guard let page else { return }
        navigationItem.title = page.title
        if page.left.isEmpty {
            // Pages pushed on a stack keep the system's back button.
            if index == 0 { navigationItem.leftBarButtonItem = nil }
        } else {
            let left = UIBarButtonItem(title: page.left, style: .plain, target: self, action: #selector(leftTapped))
            navigationItem.leftBarButtonItem = left
        }
        if page.right.isEmpty {
            navigationItem.rightBarButtonItem = nil
        } else if navigationItem.rightBarButtonItem?.title != page.right {
            let right = UIBarButtonItem(title: page.right, style: .done, target: self, action: #selector(rightTapped))
            navigationItem.rightBarButtonItem = right
        }
    }

    @objc private func leftTapped() {
        Haptics.light()
        view.endEditing(true)
        sheet.emit("sheet_left", "")
    }

    @objc private func rightTapped() {
        Haptics.light()
        view.endEditing(true)
        sheet.emit("sheet_right", "")
    }

    /// The snapshot changed: show it, keeping the keyboard where it is.
    func refresh() {
        guard isViewLoaded, let page else { return }
        applyBarItems()
        let fresh = page.signature
        if fresh == shape {
            for cell in tableView.visibleCells {
                guard let path = tableView.indexPath(for: cell), let formCell = cell as? FormCell,
                      let row = row(at: path)
                else { continue }
                formCell.configure(row, page: self)
            }
            // Row heights may have changed with the text.
            tableView.beginUpdates()
            tableView.endUpdates()
            return
        }
        shape = fresh
        let focus = focusedField()
        tableView.reloadData()
        if let focus {
            tableView.layoutIfNeeded()
            restore(focus)
        }
    }

    // MARK: Keeping the keyboard through a reload

    private struct Focus {
        let id: String
        let caret: Int
    }

    private func focusedField() -> Focus? {
        for cell in tableView.visibleCells {
            if let field = cell as? FormFieldCell, field.field.isFirstResponder {
                return Focus(id: field.rowId, caret: caretOffset(field.field))
            }
            if let box = cell as? FormTextBoxCell, box.textView.isFirstResponder {
                return Focus(id: box.rowId, caret: 0)
            }
        }
        return nil
    }

    private func caretOffset(_ field: UITextField) -> Int {
        guard let range = field.selectedTextRange else { return 0 }
        return field.offset(from: field.beginningOfDocument, to: range.start)
    }

    private func restore(_ focus: Focus) {
        for cell in tableView.visibleCells {
            if let field = cell as? FormFieldCell, field.rowId == focus.id {
                field.field.becomeFirstResponder()
                if let spot = field.field.position(from: field.field.beginningOfDocument, offset: focus.caret) {
                    field.field.selectedTextRange = field.field.textRange(from: spot, to: spot)
                }
            } else if let box = cell as? FormTextBoxCell, box.rowId == focus.id {
                box.textView.becomeFirstResponder()
            }
        }
    }

    // MARK: Table

    private func row(at path: IndexPath) -> FormRow? {
        guard let page, path.section < page.sections.count else { return nil }
        let rows = page.sections[path.section].rows
        guard path.row < rows.count else { return nil }
        return rows[path.row]
    }

    override func numberOfSections(in tableView: UITableView) -> Int {
        return page?.sections.count ?? 0
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        guard let page, section < page.sections.count else { return 0 }
        return page.sections[section].rows.count
    }

    override func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        guard let page, section < page.sections.count else { return nil }
        let header = page.sections[section].header
        return header.isEmpty ? nil : header
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        guard let row = row(at: indexPath) else { return UITableViewCell() }
        let reuse = "form." + row.kind
        let cell: UITableViewCell
        if let existing = tableView.dequeueReusableCell(withIdentifier: reuse) {
            cell = existing
        } else {
            cell = makeCell(kind: row.kind, reuse: reuse)
        }
        (cell as? FormCell)?.configure(row, page: self)
        cell.backgroundColor = (cell is FormNoteCell) ? .clear : NativeSettings.shared.theme.surface
        return cell
    }

    private func makeCell(kind: String, reuse: String) -> UITableViewCell {
        switch kind {
        case "heading": return FormHeadingCell(style: .default, reuseIdentifier: reuse)
        case "value": return FormValueCell(style: .default, reuseIdentifier: reuse)
        case "field": return FormFieldCell(style: .default, reuseIdentifier: reuse)
        case "segment": return FormSegmentCell(style: .default, reuseIdentifier: reuse)
        case "textbox": return FormTextBoxCell(style: .default, reuseIdentifier: reuse)
        case "button": return FormButtonCell(style: .default, reuseIdentifier: reuse)
        case "teacher": return FormTeacherCell(style: .default, reuseIdentifier: reuse)
        case "spinner": return FormSpinnerCell(style: .default, reuseIdentifier: reuse)
        default: return FormNoteCell(style: .default, reuseIdentifier: reuse, isError: kind == "error")
        }
    }

    override func tableView(_ tableView: UITableView, shouldHighlightRowAt indexPath: IndexPath) -> Bool {
        guard let row = row(at: indexPath) else { return false }
        switch row.kind {
        case "button", "field": return true
        case "value": return !row.id.isEmpty
        default: return false
        }
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard let row = row(at: indexPath) else { return }
        switch row.kind {
        case "field":
            (tableView.cellForRow(at: indexPath) as? FormFieldCell)?.field.becomeFirstResponder()
        case "button", "value":
            guard !row.id.isEmpty else { return }
            Haptics.light()
            sheet.emit("sheet_tap", row.id)
        default:
            break
        }
    }

    // MARK: From the cells

    func send(_ key: String, _ value: String) {
        sheet.emit(key, value)
    }

    func focusBegan() {
        sheet.expand()
    }
}

// MARK: - Cells

private func formPill(_ text: String, color: UIColor) -> UILabel {
    let label = PaddedPill()
    label.text = text.uppercased()
    label.font = UIFont.systemFont(ofSize: 11, weight: .bold)
    label.textColor = color
    label.backgroundColor = color.withAlphaComponent(0.16)
    label.layer.masksToBounds = true
    return label
}

private final class PaddedPill: UILabel {
    override var intrinsicContentSize: CGSize {
        let base = super.intrinsicContentSize
        return CGSize(width: base.width + 18, height: base.height + 6)
    }

    override func drawText(in rect: CGRect) {
        super.drawText(in: rect.inset(by: UIEdgeInsets(top: 3, left: 9, bottom: 3, right: 9)))
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        layer.cornerRadius = bounds.height / 2
    }
}

private final class FormHeadingCell: UITableViewCell, FormCell {
    private let titleLabel = UILabel()
    private let pillHolder = UIStackView()
    private let stack = UIStackView()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        titleLabel.font = UIFont.systemFont(ofSize: 26, weight: .bold)
        titleLabel.numberOfLines = 0
        pillHolder.axis = .horizontal
        stack.axis = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false
        stack.addArrangedSubview(titleLabel)
        stack.addArrangedSubview(pillHolder)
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

    func configure(_ row: FormRow, page: FormPageViewController) {
        titleLabel.text = row.text
        for view in pillHolder.arrangedSubviews {
            pillHolder.removeArrangedSubview(view)
            view.removeFromSuperview()
        }
        if !row.pill.isEmpty {
            pillHolder.addArrangedSubview(formPill(row.pill, color: NativeSettings.shared.theme.primary))
        }
        pillHolder.isHidden = row.pill.isEmpty
    }
}

private final class FormValueCell: UITableViewCell, FormCell {
    func configure(_ row: FormRow, page: FormPageViewController) {
        var content: UIListContentConfiguration
        if row.value.isEmpty {
            content = UIListContentConfiguration.subtitleCell()
            content.text = row.title
            content.secondaryText = row.subtitle.isEmpty ? nil : row.subtitle
        } else {
            content = UIListContentConfiguration.valueCell()
            content.text = row.title
            content.secondaryText = row.value
        }
        content.textProperties.font = UIFont.systemFont(ofSize: 17)
        content.secondaryTextProperties.color = .secondaryLabel
        contentConfiguration = content
        accessoryType = row.chevron ? .disclosureIndicator : .none
        selectionStyle = row.id.isEmpty ? .none : .default
    }
}

private final class FormFieldCell: UITableViewCell, FormCell, UITextFieldDelegate {
    let field = UITextField()
    private let label = UILabel()
    private weak var page: FormPageViewController?
    var rowId = ""
    private var maxLength = 0

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        label.font = UIFont.systemFont(ofSize: 17)
        label.translatesAutoresizingMaskIntoConstraints = false
        label.setContentHuggingPriority(.required, for: .horizontal)
        label.setContentCompressionResistancePriority(.required, for: .horizontal)
        field.font = UIFont.systemFont(ofSize: 17)
        field.textAlignment = .right
        field.returnKeyType = .done
        field.autocorrectionType = .no
        field.delegate = self
        field.translatesAutoresizingMaskIntoConstraints = false
        field.addTarget(self, action: #selector(changed), for: .editingChanged)
        contentView.addSubview(label)
        contentView.addSubview(field)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            label.centerYAnchor.constraint(equalTo: contentView.centerYAnchor),
            label.widthAnchor.constraint(greaterThanOrEqualToConstant: 70),
            field.leadingAnchor.constraint(equalTo: label.trailingAnchor, constant: 12),
            field.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
            field.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 13),
            field.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -13),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(_ row: FormRow, page: FormPageViewController) {
        self.page = page
        rowId = row.id
        maxLength = row.maxLength
        label.text = row.title
        field.placeholder = row.placeholder
        field.keyboardType = row.keyboard == "numbers" ? .numbersAndPunctuation : .default
        field.autocapitalizationType = row.keyboard == "numbers" ? .none : .words
        // Never rewrite what is being typed.
        if !field.isFirstResponder, field.text != row.value {
            field.text = row.value
        }
    }

    @objc private func changed() {
        page?.send("sheet_field", rowId + ":" + (field.text ?? ""))
    }

    func textFieldDidBeginEditing(_ textField: UITextField) {
        page?.focusBegan()
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        textField.resignFirstResponder()
        return true
    }

    func textField(
        _ textField: UITextField,
        shouldChangeCharactersIn range: NSRange,
        replacementString string: String
    ) -> Bool {
        guard maxLength > 0 else { return true }
        let current = textField.text ?? ""
        guard let span = Range(range, in: current) else { return true }
        let next = current.replacingCharacters(in: span, with: string)
        return next.count <= maxLength
    }
}

private final class FormSegmentCell: UITableViewCell, FormCell {
    private let control = UISegmentedControl()
    private weak var page: FormPageViewController?
    private var rowId = ""
    private var built = ""

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        control.translatesAutoresizingMaskIntoConstraints = false
        control.addTarget(self, action: #selector(picked), for: .valueChanged)
        contentView.addSubview(control)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            control.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 8),
            control.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -8),
            control.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            control.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(_ row: FormRow, page: FormPageViewController) {
        self.page = page
        rowId = row.id
        let key = row.options.joined(separator: ",")
        if key != built {
            built = key
            control.removeAllSegments()
            for (position, option) in row.options.enumerated() {
                control.insertSegment(withTitle: option, at: position, animated: false)
            }
        }
        if control.selectedSegmentIndex != row.index {
            control.selectedSegmentIndex = row.index
        }
    }

    @objc private func picked() {
        Haptics.selection()
        page?.send("sheet_pick", rowId + ":" + String(control.selectedSegmentIndex))
    }
}

private final class FormTextBoxCell: UITableViewCell, FormCell, UITextViewDelegate {
    let textView = UITextView()
    private let hint = UILabel()
    private weak var page: FormPageViewController?
    var rowId = ""
    private var heightConstraint: NSLayoutConstraint?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        textView.font = UIFont.monospacedSystemFont(ofSize: 13, weight: .regular)
        textView.backgroundColor = .clear
        textView.delegate = self
        textView.autocorrectionType = .no
        textView.autocapitalizationType = .none
        textView.textContainerInset = UIEdgeInsets(top: 10, left: 0, bottom: 10, right: 0)
        textView.translatesAutoresizingMaskIntoConstraints = false
        hint.font = UIFont.monospacedSystemFont(ofSize: 13, weight: .regular)
        hint.textColor = .placeholderText
        hint.numberOfLines = 0
        hint.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(textView)
        contentView.addSubview(hint)
        let margins = contentView.layoutMarginsGuide
        let height = textView.heightAnchor.constraint(equalToConstant: 160)
        height.priority = UILayoutPriority(999)
        heightConstraint = height
        NSLayoutConstraint.activate([
            textView.topAnchor.constraint(equalTo: contentView.topAnchor),
            textView.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            textView.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            textView.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
            height,
            hint.topAnchor.constraint(equalTo: textView.topAnchor, constant: 10),
            hint.leadingAnchor.constraint(equalTo: textView.leadingAnchor, constant: 5),
            hint.trailingAnchor.constraint(equalTo: textView.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(_ row: FormRow, page: FormPageViewController) {
        self.page = page
        rowId = row.id
        textView.isEditable = row.editable
        textView.isSelectable = true
        heightConstraint?.constant = CGFloat(row.lines) * 17 + 24
        hint.text = row.placeholder
        if !textView.isFirstResponder, textView.text != row.value {
            textView.text = row.value
        }
        hint.isHidden = !(textView.text ?? "").isEmpty || row.placeholder.isEmpty
    }

    func textViewDidChange(_ textView: UITextView) {
        hint.isHidden = !(textView.text ?? "").isEmpty
        page?.send("sheet_field", rowId + ":" + (textView.text ?? ""))
    }

    func textViewDidBeginEditing(_ textView: UITextView) {
        page?.focusBegan()
    }
}

private final class FormButtonCell: UITableViewCell, FormCell {
    func configure(_ row: FormRow, page: FormPageViewController) {
        var content = UIListContentConfiguration.cell()
        content.text = row.title
        content.textProperties.alignment = .center
        content.textProperties.font = UIFont.systemFont(ofSize: 17, weight: .regular)
        content.textProperties.color = row.destructive ? .systemRed : NativeSettings.shared.theme.primary
        contentConfiguration = content
    }
}

private final class FormNoteCell: UITableViewCell, FormCell {
    private let label = UILabel()

    init(style: UITableViewCell.CellStyle, reuseIdentifier: String?, isError: Bool) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear
        label.font = UIFont.systemFont(ofSize: 14)
        label.textColor = isError ? .systemRed : .secondaryLabel
        label.numberOfLines = 0
        label.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(label)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            label.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 6),
            label.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -6),
            label.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            label.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(_ row: FormRow, page: FormPageViewController) {
        label.text = row.text
        backgroundColor = .clear
    }
}

private final class FormSpinnerCell: UITableViewCell, FormCell {
    private let spinner = UIActivityIndicatorView(style: .medium)
    private let label = UILabel()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        label.font = UIFont.systemFont(ofSize: 15)
        label.textColor = .secondaryLabel
        let stack = UIStackView(arrangedSubviews: [spinner, label])
        stack.axis = .horizontal
        stack.spacing = 10
        stack.alignment = .center
        stack.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(stack)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 14),
            stack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -14),
            stack.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
        ])
        spinner.startAnimating()
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(_ row: FormRow, page: FormPageViewController) {
        label.text = row.text
        spinner.startAnimating()
    }
}

private final class FormTeacherCell: UITableViewCell, FormCell {
    private let nameLabel = UILabel()
    private let emailLabel = UILabel()
    private let copyButton = UIButton(type: .system)
    private weak var page: FormPageViewController?
    private var rowId = ""

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        nameLabel.font = UIFont.systemFont(ofSize: 15, weight: .semibold)
        nameLabel.numberOfLines = 0
        emailLabel.font = UIFont.systemFont(ofSize: 13)
        emailLabel.textColor = .secondaryLabel
        emailLabel.numberOfLines = 0
        copyButton.setTitle("Copy", for: .normal)
        copyButton.titleLabel?.font = UIFont.systemFont(ofSize: 15, weight: .semibold)
        copyButton.setContentHuggingPriority(.required, for: .horizontal)
        copyButton.addTarget(self, action: #selector(copyTapped), for: .touchUpInside)
        let texts = UIStackView(arrangedSubviews: [nameLabel, emailLabel])
        texts.axis = .vertical
        texts.spacing = 2
        let row = UIStackView(arrangedSubviews: [texts, copyButton])
        row.axis = .horizontal
        row.spacing = 12
        row.alignment = .center
        row.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(row)
        let margins = contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 10),
            row.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -10),
            row.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    func configure(_ row: FormRow, page: FormPageViewController) {
        self.page = page
        rowId = row.id
        nameLabel.text = row.name
        nameLabel.isHidden = row.name.isEmpty
        emailLabel.text = row.email
        emailLabel.isHidden = row.email.isEmpty
        copyButton.isHidden = row.email.isEmpty
    }

    @objc private func copyTapped() {
        Haptics.light()
        page?.send("sheet_tap", rowId)
    }
}
