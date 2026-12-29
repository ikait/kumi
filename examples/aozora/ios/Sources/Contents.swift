import UIKit

extension Array where Element == Heading {
    // 同じ章番号が別の部にもあるので、現在の見出しには上位の題名も添える。
    func caption(at index: Int) -> String {
        var level = self[index].level
        var path = [self[index].title]
        for item in self[..<index].reversed() {
            if level == 3 { break }
            if item.level < level {
                path.insert(item.title, at: 0)
                level = item.level
            }
        }
        return path.joined(separator: "  /  ")
    }

    /// 本文の範囲を含む見出し。最初の見出しより前にあるときは nil。
    func caption(at range: BookRange) -> String? {
        lastIndex { ($0.section, $0.offset) <= (range.section, range.start) }.map { caption(at: $0) }
    }
}

/// しおりとマーカーの一覧に表示する一件。
struct AnnotationRow {
    let item: Annotation
    let caption: String
    // 作品の更新で元の箇所が見つからなくなったもの。利用者のメモなので一覧には残す。
    let isMissing: Bool
}

/// 目次、しおり、マーカーとメモの一覧。
final class Contents: UITableViewController {
    enum Page: Int { case headings, bookmarks, markers }
    private static let titles = ["目次", "しおり", "メモ"]

    private let headings: [Heading]
    private let current: Int?
    private let rows: () -> [AnnotationRow]
    private var shown = [AnnotationRow]()
    private let tabs = UISegmentedControl(items: Contents.titles)
    private let message = label("", 15)
    var choose: ((Int) -> Void)?
    var open: ((Annotation) -> Void)?
    var edit: ((Annotation, Contents) -> Void)?
    var delete: ((Annotation, Contents) -> Void)?
    private var page: Page { Page(rawValue: tabs.selectedSegmentIndex) ?? .headings }

    init(_ headings: [Heading], current: Int?, page: Page, rows: @escaping () -> [AnnotationRow]) {
        self.headings = headings
        self.current = current
        self.rows = rows
        super.init(style: .insetGrouped)
        tabs.selectedSegmentIndex = page.rawValue
        navigationItem.titleView = tabs
        navigationItem.rightBarButtonItem = UIBarButtonItem(barButtonSystemItem: .close, target: self, action: #selector(close))
    }
    required init?(coder: NSCoder) { fatalError() }

    @objc private func close() { dismiss(animated: true) }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "row")
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 50
        message.textColor = secondary
        message.textAlignment = .center
        message.numberOfLines = 0
        tableView.backgroundView = message
        tabs.addAction(UIAction { [weak self] _ in self?.reload() }, for: .valueChanged)
        reload()
    }

    func reload() {
        let kind: Annotation.Kind = page == .bookmarks ? .bookmark : .marker
        shown = page == .headings ? [] : rows().filter { $0.item.kind == kind }
        switch page {
        case .headings: message.text = headings.isEmpty ? "この作品には見出しがありません" : ""
        case .bookmarks: message.text = shown.isEmpty ? "読書画面の右上から、今のページにしおりを付けられます" : ""
        case .markers: message.text = shown.isEmpty ? "本文を長押しして選ぶと、マーカーとメモを付けられます" : ""
        }
        tableView.reloadData()
    }

    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        if page == .headings, let current, current > 3 {
            tableView.scrollToRow(at: IndexPath(row: current, section: 0), at: .middle, animated: false)
        }
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        page == .headings ? headings.count : shown.count
    }

    override func tableView(_ tableView: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: path)
        cell.accessoryView = nil
        cell.accessibilityLabel = nil
        if page == .headings { showHeading(path.row, in: cell) } else { showAnnotation(shown[path.row], path.row, in: cell) }
        return cell
    }

    private func showHeading(_ row: Int, in cell: UITableViewCell) {
        let item = headings[row]
        var content = cell.defaultContentConfiguration()
        content.text = item.title
        content.directionalLayoutMargins.leading = 18 + CGFloat(item.level - 3) * 18
        content.directionalLayoutMargins.top = 15
        content.directionalLayoutMargins.bottom = 15
        content.textProperties.font = .preferredFont(forTextStyle: item.level == 3 ? .headline : item.level == 4 ? .body : .subheadline)
        content.textProperties.color = .label
        cell.contentConfiguration = content
        cell.accessoryType = current == row ? .checkmark : .none
        cell.accessibilityTraits = current == row ? [.button, .selected] : .button
        cell.accessibilityLabel = headings.caption(at: row)
        cell.accessibilityIdentifier = "heading-\(row)"
    }

    private func showAnnotation(_ row: AnnotationRow, _ index: Int, in cell: UITableViewCell) {
        let item = row.item
        var content = UIListContentConfiguration.subtitleCell()
        let quote = item.anchor.quote.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        // 長い範囲を選んだときも、一覧の組版に時間がかからないようにする。
        let text = NSMutableAttributedString(string: String(quote.prefix(120)), attributes: [
            .font: UIFont.preferredFont(forTextStyle: .body), .foregroundColor: ink,
        ])
        if item.kind == .marker {
            text.addAttribute(.backgroundColor, value: MarkView.marker, range: NSRange(location: 0, length: text.length))
        }
        if !item.note.isEmpty {
            text.append(NSAttributedString(string: "\n" + item.note.prefix(400), attributes: [
                .font: UIFont.preferredFont(forTextStyle: .subheadline), .foregroundColor: ink,
            ]))
        }
        content.attributedText = text
        content.textProperties.numberOfLines = item.note.isEmpty ? 2 : 5
        content.secondaryText = row.caption
        content.secondaryTextProperties.color = secondary
        content.secondaryTextProperties.numberOfLines = 0
        content.textToSecondaryTextVerticalPadding = 5
        content.directionalLayoutMargins.top = 12
        content.directionalLayoutMargins.bottom = 12
        cell.contentConfiguration = content
        cell.accessoryType = .none
        cell.accessibilityTraits = .button
        cell.accessibilityIdentifier = "annotation-\(index)"
        guard item.kind == .marker else { return }
        let button = UIButton(type: .system)
        button.setImage(UIImage(systemName: "square.and.pencil"), for: .normal)
        button.accessibilityLabel = "メモを編集"
        button.frame = CGRect(x: 0, y: 0, width: 44, height: 44)
        button.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            edit?(item, self)
        }, for: .touchUpInside)
        cell.accessoryView = button
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt path: IndexPath) {
        tableView.deselectRow(at: path, animated: true)
        guard page != .headings else {
            dismiss(animated: true) { [choose] in choose?(path.row) }
            return
        }
        let row = shown[path.row]
        if !row.isMissing {
            dismiss(animated: true) { [open] in open?(row.item) }
        } else if row.item.kind == .marker {
            edit?(row.item, self)
        }
    }

    override func tableView(_ tableView: UITableView, trailingSwipeActionsConfigurationForRowAt path: IndexPath)
        -> UISwipeActionsConfiguration? {
        guard page != .headings else { return nil }
        let item = shown[path.row].item
        return UISwipeActionsConfiguration(actions: [UIContextualAction(style: .destructive, title: "削除") { [weak self] _, _, done in
            // 確認や保存の失敗で残ることがあるので、行は保存した結果に合わせて描き直す。
            done(false)
            guard let self else { return }
            delete?(item, self)
        }])
    }
}
