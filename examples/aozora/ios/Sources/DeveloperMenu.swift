@_spi(PineDeveloper) import Pine
import UIKit

final class DeveloperMenu: UITableViewController {
    private let engines = UISegmentedControl(items: ["Core Graphics", "Metal"])
    private let speed = UISegmentedControl(items: ComparisonSpeed.names)
    private let results: [BookComparison.Result]
    private let context: String
    private let canCompare: Bool
    private weak var compareButton: UIButton?
    var select: ((Bool) -> Bool)?
    var compare: ((ComparisonSpeed) -> Void)?

    init(metal: Bool, context: String, speedIndex: Int, canCompare: Bool, results: [BookComparison.Result]) {
        self.results = results
        self.context = context
        self.canCompare = canCompare
        super.init(style: .insetGrouped)
        title = "開発者メニュー"
        speed.selectedSegmentIndex = speedIndex
        speed.accessibilityIdentifier = "comparisonSpeed"
        engines.selectedSegmentIndex = metal ? 1 : 0
        engines.addTarget(self, action: #selector(changeEngine), for: .valueChanged)
        // 選択中の項目を一時的に無効にすると UIKit が選択を解除する。
        // Metal で表示中なら準備も済んでいるため、そのまま操作できる。
        if !metal {
            engines.setEnabled(false, forSegmentAt: 1)
            Task { [weak self] in
                let ready = await PineNativeTextView.prepareDemoMetal()
                guard let self else { return }
                engines.setEnabled(ready, forSegmentAt: 1)
                compareButton?.isEnabled = canCompare && ready
            }
        }
        navigationItem.rightBarButtonItem = UIBarButtonItem(barButtonSystemItem: .done, target: self,
                                                            action: #selector(done))
        navigationItem.rightBarButtonItem?.accessibilityLabel = "完了"
    }

    required init?(coder: NSCoder) { fatalError() }

    @objc private func done() { dismiss(animated: true) }
    @objc private func changeEngine() {
        if select?(engines.selectedSegmentIndex == 1) != true { engines.selectedSegmentIndex = 0 }
    }

    override func numberOfSections(in tableView: UITableView) -> Int { results.isEmpty ? 2 : 3 }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        section == 2 ? results.count : (section == 1 ? 2 : 1)
    }

    override func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        ["本文の描画方式", context, "比較結果"][section]
    }

    override func tableView(_ tableView: UITableView, titleForFooterInSection section: Int) -> String? {
        switch section {
        case 0: return "この作品を閉じるまで、選んだ方式で表示します。"
        case 1: return canCompare
            ? "秒速1・5・15画面で各2秒間比較します。端では折り返し、比較後は元の位置に戻ります。"
            : "本文を移動できる作品で比較できます。"
        default: return "更新間隔の95%が p95 以下です。処理時間は移動・ページ準備と本文描画の合計です。バックグラウンドでの先読みと GPU の完了待ちは含みません。"
        }
    }

    override func tableView(_ tableView: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        cell.selectionStyle = .none
        switch (path.section, path.row) {
        case (0, _), (1, 0):
            let control = path.section == 0 ? engines : speed
            control.translatesAutoresizingMaskIntoConstraints = false
            cell.isAccessibilityElement = false
            cell.contentView.addSubview(control)
            let margins = cell.contentView.layoutMarginsGuide
            NSLayoutConstraint.activate([
                control.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
                control.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
                control.topAnchor.constraint(equalTo: margins.topAnchor),
                control.bottomAnchor.constraint(equalTo: margins.bottomAnchor)
            ])
        case (1, 1):
            let button = UIButton(type: .system)
            var config = UIButton.Configuration.plain()
            config.title = results.isEmpty ? "自動比較を開始" : "もう一度比較"
            config.image = UIImage(systemName: "play.fill")
            config.imagePadding = 12
            config.contentInsets = .init(top: 12, leading: 20, bottom: 12, trailing: 20)
            button.configuration = config
            button.contentHorizontalAlignment = .leading
            button.accessibilityIdentifier = "compareRenderers"
            compareButton = button
            button.isEnabled = canCompare && engines.isEnabledForSegment(at: 1)
            button.addTarget(self, action: #selector(run), for: .touchUpInside)
            button.translatesAutoresizingMaskIntoConstraints = false
            cell.isAccessibilityElement = false
            cell.contentView.addSubview(button)
            NSLayoutConstraint.activate([
                button.topAnchor.constraint(equalTo: cell.contentView.topAnchor),
                button.bottomAnchor.constraint(equalTo: cell.contentView.bottomAnchor),
                button.leadingAnchor.constraint(equalTo: cell.contentView.leadingAnchor),
                button.trailingAnchor.constraint(equalTo: cell.contentView.trailingAnchor)
            ])
        default:
            let result = results[path.row]
            var content = cell.defaultContentConfiguration()
            content.text = result.name
            content.secondaryText = result.description
            content.secondaryTextProperties.numberOfLines = 0
            content.secondaryTextProperties.font = .monospacedDigitSystemFont(ofSize: 14, weight: .regular)
            content.textToSecondaryTextVerticalPadding = 6
            cell.contentConfiguration = content
            cell.accessibilityIdentifier = "result-\(path.row)"
        }
        return cell
    }

    @objc private func run() {
        let rate = ComparisonSpeed(speed.selectedSegmentIndex)
        dismiss(animated: true) { [compare] in compare?(rate) }
    }
}
