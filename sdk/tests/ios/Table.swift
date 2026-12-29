import UIKit
import Pine

final class Row: UITableViewCell {
    static var created = 0
    let label = PineLabel()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        Row.created += 1
        selectionStyle = .none
        contentView.addSubview(label)
        label.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 20),
            label.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -20),
            label.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 14),
            label.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -14)
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    override func systemLayoutSizeFitting(_ size: CGSize, withHorizontalFittingPriority h: UILayoutPriority,
                                          verticalFittingPriority v: UILayoutPriority) -> CGSize {
        let width = size.width - 40
        if label.preferredMaxLayoutWidth != width { label.preferredMaxLayoutWidth = width }
        return super.systemLayoutSizeFitting(size, withHorizontalFittingPriority: h, verticalFittingPriority: v)
    }
}

@main
final class TableApp: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession,
                     options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = Table.self
        return configuration
    }
}

final class Table: UIResponder, UIWindowSceneDelegate, UITableViewDataSource {
    var window: UIWindow?
    let table = UITableView(frame: .zero, style: .plain)
    let texts = [
        "「始発には、まだ間に合うよ」",
        "海辺の小さな駅で、澪は一本の傘を見つけた。青い布地に白い鳥が一羽、羽を広げている。",
        "ホームに出ると海が見えた。遠い波の音と、改札を抜ける人たちの足音が、朝の光に混じり合っていた。もうすぐ最初の電車がやって来る。",
        "「おかえり。今度はいつまでいられるの」"
    ]
    let full = ProcessInfo.processInfo.arguments.contains("--full")
    var seen = IndexSet()
    var configured = 0
    var frames = [Double]()
    var work = [Double]()
    var last = 0.0
    var nominal = 0.0
    var tickIndex = 0
    let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        self.window = window
        window.overrideUserInterfaceStyle = .light
        let root = UIViewController()
        root.view = table
        root.title = "始発の傘"
        window.rootViewController = UINavigationController(rootViewController: root)
        table.register(Row.self, forCellReuseIdentifier: "row")
        table.rowHeight = UITableView.automaticDimension
        table.estimatedRowHeight = 80
        table.dataSource = self
        window.makeKeyAndVisible()
        let link = CADisplayLink(target: self, selector: #selector(tick(_:)))
        link.add(to: .main, forMode: .common)
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { 10_000 }

    func tableView(_ tableView: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: path) as! Row
        let index = path.row
        let text = "\(index + 1)　" + texts[index % texts.count]
        if index % texts.count == 1 {
            try! cell.label.setXhtml("<body><p>" + text.replacingOccurrences(of: "澪", with: "<ruby>澪<rt>みお</rt></ruby>") + "</p></body>")
        } else {
            cell.label.text = text
        }
        seen.insert(index)
        configured += 1
        return cell
    }

    @objc func tick(_ link: CADisplayLink) {
        if tickIndex == 0 && !FileManager.default.fileExists(atPath: documents.appendingPathComponent("go").path) { return }
        tickIndex += 1
        if tickIndex == 1 { nominal = link.targetTimestamp - link.timestamp }
        if tickIndex > 30 { frames.append((link.timestamp - last) * 1000) }
        last = link.timestamp
        let start = CACurrentMediaTime()
        table.contentOffset.y += full ? 96 : 40
        table.layoutIfNeeded()
        if tickIndex > 30 { work.append((CACurrentMediaTime() - start) * 1000) }
        if full {
            guard table.indexPathsForVisibleRows?.last?.row == 9999 else { return }
            precondition(seen.count == 10000)
        } else if tickIndex < 390 { return }
        link.invalidate()

        for cell in table.visibleCells.compactMap({ $0 as? Row }) {
            cell.layoutIfNeeded()
            let index = table.indexPath(for: cell)!.row
            let label = cell.label
            precondition(label.text.contains("\(index + 1)　") && label.renderingError == nil)
            // セルの区切り線と Auto Layout の丸めで本文より最大 1pt 高くなる。
            let extra = label.bounds.height - label.renderer.contentHeight
            precondition(label.renderer.contentHeight > 0 && (0...1).contains(extra))
        }
        func percentile(_ a: [Double], _ q: Double) -> Double { a.sorted()[Int(Double(a.count-1) * q)] }
        let result: [String: Any] = [
            "rows": 10000, "seen": seen.count, "created": Row.created, "configured": configured,
            "lastRow": table.indexPathsForVisibleRows!.last!.row,
            "frameCount": frames.count, "targetMs": nominal * 1000,
            "frameP95": percentile(frames, 0.95), "frameP99": percentile(frames, 0.99),
            "layoutP95": percentile(work, 0.95), "layoutP99": percentile(work, 0.99),
            "overBudget": frames.filter { $0 > nominal * 1500 }.count
        ]
        precondition(configured > 100 && Row.created < configured / 2)
        try! JSONSerialization.data(withJSONObject: result, options: .sortedKeys)
            .write(to: documents.appendingPathComponent("stats.json"), options: .atomic)
    }
}
