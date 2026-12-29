import UIKit

/// 開いている作品の本文検索。入力のたびに前の検索を取り消し、背景で探した結果だけを表示する。
final class SearchController: UITableViewController, UISearchBarDelegate {
    struct Results {
        var query = ""
        var matches = [SearchMatch]()
        var index: SearchIndex?
    }

    private let index: Task<SearchIndex, Error>
    private let headings: [Heading]
    private let current: Int?
    private let choose: (Results, Int) -> Void
    private var results: Results
    private var text: SearchIndex?
    private var search: Task<Void, Never>?
    private let field = UISearchBar()
    private let message = label("", 15)

    init(index: Task<SearchIndex, Error>, headings: [Heading], results: Results, current: Int?,
         choose: @escaping (Results, Int) -> Void) {
        self.index = index
        self.headings = headings
        self.results = results
        self.current = current
        self.choose = choose
        super.init(style: .plain)
    }
    required init?(coder: NSCoder) { fatalError() }
    deinit { search?.cancel() }

    override func viewDidLoad() {
        super.viewDidLoad()
        field.placeholder = "本文を検索"
        field.searchTextField.accessibilityIdentifier = "bookSearch"
        field.autocorrectionType = .no
        field.autocapitalizationType = .none
        field.delegate = self
        field.text = results.query
        navigationItem.titleView = field
        navigationItem.rightBarButtonItem = UIBarButtonItem(title: "閉じる", style: .plain, target: self, action: #selector(close))
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "match")
        tableView.keyboardDismissMode = .onDrag
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 76
        message.textColor = secondary
        message.textAlignment = .center
        message.numberOfLines = 0
        tableView.backgroundView = message
        update()
    }

    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        if results.query.isEmpty { field.becomeFirstResponder() }
    }

    @objc private func close() { dismiss(animated: true) }

    func searchBar(_ searchBar: UISearchBar, textDidChange searchText: String) { update() }
    func searchBarSearchButtonClicked(_ searchBar: UISearchBar) { searchBar.resignFirstResponder() }

    private func update() {
        search?.cancel()
        let query = field.text ?? ""
        let reopened = text == nil && query == results.query && !results.matches.isEmpty
        if text == nil { message.text = "本文を調べています…" }
        search = Task { [weak self, index] in
            do {
                let text = try await index.value
                let work = Task.detached(priority: .userInitiated) { try text.find(query) }
                let matches = try await withTaskCancellationHandler(operation: { try await work.value },
                                                                    onCancel: { work.cancel() })
                guard let self, !Task.isCancelled else { return }
                self.text = text
                self.show(Results(query: query, matches: matches, index: text), scrollToCurrent: reopened)
            } catch {
                guard let self, !Task.isCancelled else { return }
                self.message.text = "本文を検索できませんでした。"
            }
        }
    }

    private func show(_ next: Results, scrollToCurrent: Bool) {
        results = next
        let blank = next.query.allSatisfy(\.isWhitespace)
        message.text = !next.matches.isEmpty ? "" : blank ? "作品の中の言葉を探せます" : "見つかりませんでした"
        tableView.reloadData()
        if scrollToCurrent, let current, next.matches.indices.contains(current) {
            tableView.scrollToRow(at: IndexPath(row: current, section: 0), at: .middle, animated: false)
        } else if !next.matches.isEmpty {
            tableView.scrollToRow(at: IndexPath(row: 0, section: 0), at: .top, animated: false)
        }
        if !blank {
            UIAccessibility.post(notification: .announcement,
                                 argument: next.matches.isEmpty ? message.text : "\(next.matches.count)件")
        }
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        results.matches.count
    }

    override func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        results.matches.isEmpty ? nil : results.matches.count.formatted() + " 件"
    }

    override func tableView(_ tableView: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "match", for: path)
        guard let text else { return cell }
        let match = results.matches[path.row]
        let excerpt = text.excerpt(match)
        let value = NSMutableAttributedString(string: excerpt.text, attributes: [
            .font: UIFont.preferredFont(forTextStyle: .body), .foregroundColor: ink,
        ])
        value.addAttribute(.backgroundColor, value: MarkView.found, range: excerpt.matched)
        var content = UIListContentConfiguration.subtitleCell()
        content.attributedText = value
        content.textProperties.numberOfLines = 3
        let progress = "\(Int((text.progress(match) * 100).rounded()))%"
        content.secondaryText = [headings.caption(at: match.range), progress].compactMap { $0 }.joined(separator: "　")
        content.secondaryTextProperties.color = secondary
        content.textToSecondaryTextVerticalPadding = 5
        content.directionalLayoutMargins.top = 12
        content.directionalLayoutMargins.bottom = 12
        cell.contentConfiguration = content
        cell.accessibilityIdentifier = "match-\(path.row)"
        cell.accessibilityTraits = .button
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt path: IndexPath) {
        let results = results
        dismiss(animated: true) { [choose] in choose(results, path.row) }
    }
}

/// 検索結果から移動したあと、操作バーを閉じた画面の下端に表示する。
final class SearchBar: UIStackView {
    var onStep: ((Int) -> Void)?
    var onReturn: (() -> Void)?
    var onClose: (() -> Void)?
    private let status = label("", 14)
    private let previous = UIButton(type: .system)
    private let following = UIButton(type: .system)

    init() {
        super.init(frame: .zero)
        alignment = .center
        status.font = .monospacedDigitSystemFont(ofSize: 14, weight: .regular)
        status.textAlignment = .center
        status.adjustsFontSizeToFitWidth = true
        status.minimumScaleFactor = 0.7
        status.accessibilityIdentifier = "searchStatus"
        let back = UIButton(type: .system)
        back.setTitle("元の位置に戻る", for: .normal)
        back.titleLabel?.font = .systemFont(ofSize: 15, weight: .medium)
        back.accessibilityLabel = "検索前の位置に戻る"
        back.setContentHuggingPriority(.required, for: .horizontal)
        let close = UIButton(type: .system)
        for (button, symbol, name) in [(previous, "chevron.up", "前の結果"), (following, "chevron.down", "次の結果"),
                                       (close, "xmark", "検索を終える")] {
            button.setImage(UIImage(systemName: symbol), for: .normal)
            button.accessibilityLabel = name
            button.widthAnchor.constraint(equalToConstant: 44).isActive = true
        }
        previous.addAction(UIAction { [weak self] _ in self?.onStep?(-1) }, for: .touchUpInside)
        following.addAction(UIAction { [weak self] _ in self?.onStep?(1) }, for: .touchUpInside)
        back.addAction(UIAction { [weak self] _ in self?.onReturn?() }, for: .touchUpInside)
        close.addAction(UIAction { [weak self] _ in self?.onClose?() }, for: .touchUpInside)
        for view in [previous, status, following, back, close] {
            addArrangedSubview(view)
            if view !== status { view.heightAnchor.constraint(equalToConstant: 44).isActive = true }
        }
        setCustomSpacing(8, after: following)
        status.setContentHuggingPriority(.defaultLow, for: .horizontal)
        status.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    }
    required init(coder: NSCoder) { fatalError() }

    func show(_ index: Int, of count: Int) {
        status.text = "\((index + 1).formatted()) / \(count.formatted())"
        status.accessibilityLabel = "\(count)件中\(index + 1)件目"
        previous.isEnabled = index > 0
        following.isEnabled = index < count - 1
    }
}
