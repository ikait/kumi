import UIKit

/// 組版のプリセットを切り替えても、片手で読みやすい側は変えない。
struct PageTapSettings: Equatable {
    var verticalNextOnRight = true
    var horizontalNextOnRight = false

    static func restore(from store: UserDefaults = .standard) -> Self {
        let values = store.dictionary(forKey: "reader.pageTaps") as? [String: Bool]
        return Self(verticalNextOnRight: values?["vertical"] ?? true,
                    horizontalNextOnRight: values?["horizontal"] ?? false)
    }

    func save(to store: UserDefaults = .standard) {
        store.set(["vertical": verticalNextOnRight, "horizontal": horizontalNextOnRight],
                  forKey: "reader.pageTaps")
    }

    // 中央の 1/3 はどちらの設定でも移動スライダーに使う。
    func step(at fraction: CGFloat, vertical: Bool) -> Int? {
        guard fraction < 1.0 / 3 || fraction > 2.0 / 3 else { return nil }
        let nextOnRight = vertical ? verticalNextOnRight : horizontalNextOnRight
        return (fraction > 0.5) == nextOnRight ? 1 : -1
    }
}

final class PageTapEditor: UIStackView {
    private let vertical = UISegmentedControl(items: ["左側", "右側"])
    private let horizontal = UISegmentedControl(items: ["左側", "右側"])
    private let previous = PageTapSettings.restore()

    var settings: PageTapSettings {
        get {
            PageTapSettings(verticalNextOnRight: vertical.selectedSegmentIndex == 1,
                            horizontalNextOnRight: horizontal.selectedSegmentIndex == 1)
        }
        set {
            vertical.selectedSegmentIndex = newValue.verticalNextOnRight ? 1 : 0
            horizontal.selectedSegmentIndex = newValue.horizontalNextOnRight ? 1 : 0
        }
    }

    init() {
        super.init(frame: .zero)
        axis = .vertical
        spacing = 12
        let heading = UILabel()
        heading.text = "次のページに進むタップ位置"
        heading.font = .preferredFont(forTextStyle: .headline)
        heading.numberOfLines = 0
        heading.accessibilityTraits = .header
        addArrangedSubview(heading)
        for (name, control) in [("縦書き", vertical), ("横書き", horizontal)] {
            let title = UILabel()
            title.text = name
            title.font = .preferredFont(forTextStyle: .subheadline)
            control.semanticContentAttribute = .forceLeftToRight
            control.accessibilityLabel = name + "の次ページ"
            control.accessibilityIdentifier = control === vertical ? "verticalPageTap" : "horizontalPageTap"
            let row = UIStackView(arrangedSubviews: [title, control])
            row.alignment = .center
            control.widthAnchor.constraint(equalTo: row.widthAnchor, multiplier: 0.65).isActive = true
            addArrangedSubview(row)
        }
        let hint = UILabel()
        hint.text = "中央をタップすると移動スライダーを表示します。スワイプで進む方向は、縦書きでは左から右、横書きでは右から左です。"
        hint.numberOfLines = 0
        hint.font = .preferredFont(forTextStyle: .footnote)
        hint.textColor = .secondaryLabel
        addArrangedSubview(hint)
        restore()
    }
    required init(coder: NSCoder) { fatalError() }

    func restore() { settings = previous }
    func reset() { settings = PageTapSettings() }
}

extension UIScrollView {
    func configureReadingBounce(vertical: Bool, paged: Bool) {
        bounces = !paged
        alwaysBounceHorizontal = !paged && vertical
        alwaysBounceVertical = !paged && !vertical
    }

    // 表示中の本文だけを描くビューが、バウンス中の bounds に追従して動きを打ち消すのを防ぐ。
    var readingBounds: CGRect {
        var rect = bounds
        rect.origin.x = max(0, min(rect.minX, contentSize.width - rect.width))
        rect.origin.y = max(0, min(rect.minY, contentSize.height - rect.height))
        return rect
    }
}

/// 同じ時間に同じ距離を進む。短い作品では端で折り返して静止時間を測定に混ぜない。
struct ComparisonSpeed {
    static let rates = [1, 5, 15]
    static let names = ["通常", "高速", "超高速"]
    static let duration = 2.0
    let index: Int
    init(_ index: Int = 1) { self.index = Self.rates.indices.contains(index) ? index : 1 }
    var rate: Int { Self.rates[index] }
    var label: String { "\(Self.names[index])・秒\(rate)画面" }

    func offset(at elapsed: Double, extent: CGFloat, span: CGFloat) -> CGFloat {
        guard span > 0 else { return 0 }
        let distance = CGFloat(min(Self.duration, max(0, elapsed))) * CGFloat(rate) * extent
        let phase = distance.truncatingRemainder(dividingBy: 2 * span)
        return min(phase, 2 * span - phase)
    }
}

struct ComparisonTiming {
    var intervals = [Double]()
    private(set) var elapsed = 0.0
    private(set) var missed = 0
    mutating func append(_ interval: Double, budget: Double) {
        guard interval > 0 else { return }
        intervals.append(interval)
        elapsed += interval
        // 可変リフレッシュレートに合わせ、直前の更新が予告した間隔を基準にする。
        if budget > 0 { missed += max(0, Int((interval / budget).rounded()) - 1) }
    }
    var fps: Double { elapsed > 0 ? Double(intervals.count) / elapsed : 0 }
    var p95: Double {
        guard !intervals.isEmpty else { return 0 }
        return intervals.sorted()[Int(ceil(Double(intervals.count) * 0.95)) - 1] * 1000
    }
}
