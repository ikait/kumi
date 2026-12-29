import UIKit

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession,
                     options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = LibraryScene.self
        return configuration
    }
}

// 読書画面の時計とステータスバーの時刻を重ねず、一覧に戻れば標準の表示に戻す。
private final class LibraryNavigationController: UINavigationController {
    override var childForStatusBarHidden: UIViewController? { topViewController }
}

final class LibraryScene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        let navigation = LibraryNavigationController(rootViewController: Library())
        navigation.navigationBar.prefersLargeTitles = true
        window.rootViewController = navigation
        window.tintColor = accent
        window.makeKeyAndVisible()
        self.window = window
    }
}

let ink = UIColor.label
let accent = UIColor { UIColor(rgb: $0.userInterfaceStyle == .dark ? 0x74d1e7 : 0x126984) }
let secondary = UIColor.secondaryLabel

extension UIColor {
    convenience init(rgb: Int) {
        self.init(red: CGFloat(rgb >> 16) / 255, green: CGFloat(rgb >> 8 & 255) / 255,
                  blue: CGFloat(rgb & 255) / 255, alpha: 1)
    }
}

func label(_ text: String, _ size: CGFloat, _ weight: UIFont.Weight = .regular) -> UILabel {
    let item = UILabel()
    item.text = text
    item.font = .systemFont(ofSize: size, weight: weight)
    item.textColor = ink
    return item
}

func row(_ views: [UIView], gap: CGFloat = 8) -> UIStackView {
    let stack = UIStackView(arrangedSubviews: views)
    stack.spacing = gap
    stack.alignment = .center
    return stack
}

func fill(_ child: UIView, in parent: UILayoutGuide, inset: CGFloat = 0) {
    child.translatesAutoresizingMaskIntoConstraints = false
    NSLayoutConstraint.activate([
        child.topAnchor.constraint(equalTo: parent.topAnchor),
        child.bottomAnchor.constraint(equalTo: parent.bottomAnchor),
        child.leadingAnchor.constraint(equalTo: parent.leadingAnchor, constant: inset),
        child.trailingAnchor.constraint(equalTo: parent.trailingAnchor, constant: -inset),
    ])
}

final class Library: UITableViewController, UISearchResultsUpdating {
    private let search = UISearchController(searchResultsController: nil)
    private let tabs = UISegmentedControl(items: ["おすすめ", "すべて", "読書履歴"])
    private let filters = UIView()
    private let message = label("目録を読み込んでいます…", 16)
    private var catalog: [Book] = []
    private var results: [Book] = []
    private var filter: Task<Void, Never>?

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "青空文庫"
        navigationItem.backButtonDisplayMode = .minimal
        navigationItem.rightBarButtonItem = UIBarButtonItem(image: UIImage(systemName: "info.circle"),
            style: .plain, target: self, action: #selector(showCredits))
        navigationItem.rightBarButtonItem?.accessibilityLabel = "出典とライセンス"
        definesPresentationContext = true
        search.obscuresBackgroundDuringPresentation = false
        search.searchBar.placeholder = "作品名・著者名・読みで検索"
        search.searchBar.autocorrectionType = .no
        search.searchResultsUpdater = self
        navigationItem.searchController = search
        navigationItem.hidesSearchBarWhenScrolling = false

        filters.frame.size.height = 54
        filters.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 0, leading: 20, bottom: 0, trailing: 20)
        tabs.selectedSegmentIndex = 0
        tabs.addTarget(self, action: #selector(refresh), for: .valueChanged)
        filters.addSubview(tabs)
        tabs.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            tabs.centerYAnchor.constraint(equalTo: filters.centerYAnchor),
            tabs.leadingAnchor.constraint(equalTo: filters.layoutMarginsGuide.leadingAnchor),
            tabs.trailingAnchor.constraint(equalTo: filters.layoutMarginsGuide.trailingAnchor)
        ])
        tableView.tableHeaderView = filters
        tableView.rowHeight = 90
        tableView.separatorInset.left = 82
        tableView.keyboardDismissMode = .onDrag
        tableView.register(BookCell.self, forCellReuseIdentifier: "book")
        message.textAlignment = .center
        message.textColor = secondary
        tableView.backgroundView = message
        Task {
            do {
                catalog = try await Task.detached { try Book.catalog() }.value
                refresh()
            } catch {
                message.text = "目録を読み込めませんでした"
            }
        }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        if tabs.selectedSegmentIndex == 2 { refresh() }
    }

    func updateSearchResults(for searchController: UISearchController) { refresh() }

    @objc private func showCredits() {
        let path = Bundle.main.bundleURL.appendingPathComponent("assets/credits.txt")
        let alert = UIAlertController(title: "出典とライセンス", message: try? String(contentsOf: path, encoding: .utf8),
                                      preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "閉じる", style: .default))
        (search.isActive ? search : self).present(alert, animated: true)
    }

    @objc private func refresh() {
        filter?.cancel()
        let query = Book.query(search.searchBar.text ?? "")
        let searching = !query.isEmpty
        if searching != (tableView.tableHeaderView == nil) { tableView.tableHeaderView = searching ? nil : filters }
        let tab = tabs.selectedSegmentIndex
        let history = UserDefaults.standard.stringArray(forKey: "history") ?? []
        let books = catalog
        filter = Task {
            let matches = await Task.detached { () -> [Book] in
                if searching {
                    return books.filter { book in query.allSatisfy { book.terms.contains($0) } }
                }
                if tab == 0 { return books.filter { $0.rank >= 0 }.sorted { $0.rank < $1.rank } }
                if tab == 2 {
                    let byID = Dictionary(uniqueKeysWithValues: books.map { ($0.id, $0) })
                    return history.compactMap { byID[$0] }
                }
                return books
            }.value
            guard !Task.isCancelled else { return }
            results = matches
            if #available(iOS 26, *) {
                navigationItem.subtitle = (searching ? matches.count : books.count).formatted() + " 作品"
            }
            message.text = searching ? "該当する作品がありません" : "読んだ作品がここに並びます"
            message.isHidden = !matches.isEmpty
            tableView.reloadData()
            tableView.setContentOffset(CGPoint(x: 0, y: -tableView.adjustedContentInset.top), animated: false)
        }
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { results.count }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "book", for: indexPath) as! BookCell
        cell.configure(results[indexPath.row])
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        search.searchBar.resignFirstResponder()
        tableView.deselectRow(at: indexPath, animated: true)
        navigationController?.pushViewController(Reader(results[indexPath.row]), animated: true)
    }
}

private final class BookCell: UITableViewCell {
    private let cover = UIImageView()
    private let title = label("", 18, .semibold)
    private let info = label("", 13)
    static let covers = (0..<6).map(makeCover)

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        isAccessibilityElement = true
        accessibilityTraits = .button
        info.textColor = secondary
        title.numberOfLines = 2
        let details = UIStackView(arrangedSubviews: [title, info])
        details.axis = .vertical
        details.spacing = 5
        let arrow = UIImageView(image: UIImage(systemName: "chevron.right",
                                              withConfiguration: UIImage.SymbolConfiguration(pointSize: 13, weight: .medium)))
        arrow.tintColor = .tertiaryLabel
        arrow.contentMode = .center
        arrow.widthAnchor.constraint(equalToConstant: 16).isActive = true
        arrow.setContentCompressionResistancePriority(.required, for: .horizontal)
        cover.widthAnchor.constraint(equalToConstant: 46).isActive = true
        let stack = row([cover, details, arrow], gap: 16)
        contentView.addSubview(stack)
        fill(stack, in: contentView.layoutMarginsGuide)
    }
    required init?(coder: NSCoder) { fatalError() }

    func configure(_ book: Book) {
        cover.image = Self.covers[(book.rank >= 0 ? book.rank : Int(book.id) ?? 0) % 6]
        title.text = book.title
        info.text = book.author + "　" + book.edition
        accessibilityLabel = book.title + "、" + book.author + "、" + book.edition
    }

    private static func makeCover(_ index: Int) -> UIImage {
        let sky = [0x244671, 0xc4593d, 0xf1af69, 0x5b9ea5, 0xe4c65b, 0x7776a5][index]
        let hill = [0x142644, 0x682e30, 0x953d31, 0x145464, 0x466646, 0x3d355f][index]
        return UIGraphicsImageRenderer(size: CGSize(width: 46, height: 62)).image { image in
            let ctx = image.cgContext
            UIBezierPath(roundedRect: CGRect(x: 0, y: 0, width: 46, height: 62), cornerRadius: 4).addClip()
            ctx.setFillColor(UIColor(rgb: sky).cgColor)
            ctx.fill(CGRect(x: 0, y: 0, width: 46, height: 62))
            ctx.setFillColor(UIColor(rgb: 0xfff2cd).cgColor)
            ctx.fillEllipse(in: CGRect(x: index % 2 == 0 ? 25 : 11, y: 12, width: 14, height: 14))
            if index == 0 || index == 5 {
                for (x, y) in [(12, 9), (19, 19), (39, 7), (13, 29), (32, 32)] {
                    ctx.fillEllipse(in: CGRect(x: x, y: y, width: 1, height: 1))
                }
            }
            for level in 0...1 {
                let y: CGFloat = level == 0 ? 40 : 50
                ctx.setFillColor(UIColor(rgb: hill).withAlphaComponent(level == 0 ? 0.5 : 1).cgColor)
                ctx.move(to: CGPoint(x: 0, y: y))
                ctx.addQuadCurve(to: CGPoint(x: 46, y: y - 10),
                                 control: CGPoint(x: 24, y: y + (level == 0 ? -27 : 13)))
                ctx.addLine(to: CGPoint(x: 46, y: 62))
                ctx.addLine(to: CGPoint(x: 0, y: 62))
                ctx.fillPath()
            }
            ctx.setFillColor(UIColor.black.withAlphaComponent(0.17).cgColor)
            ctx.fill(CGRect(x: 0, y: 0, width: 4, height: 62))
            ctx.setFillColor(UIColor.white.withAlphaComponent(0.4).cgColor)
            ctx.fill(CGRect(x: 4, y: 0, width: 0.7, height: 62))
        }
    }
}
