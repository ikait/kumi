import Kumi
import UIKit

typealias StyleValues = [String: String]

struct ReadingStyle: Decodable {
    struct Field: Decodable {
        let group, id, title: String
        let choices: [String]
        let labels: [String]?
        let initial: String?
    }
    struct Preset: Decodable {
        let name: String
        let values: StyleValues
    }
    let fields: [Field]
    let presets: [Preset]
    let headings: String
    static let shared: Self = {
        let url = Bundle.main.bundleURL.appendingPathComponent("assets/styles.json")
        return try! JSONDecoder().decode(Self.self, from: Data(contentsOf: url))
    }()

    func normalized(_ values: StyleValues) -> StyleValues {
        // 選択肢を並べ替えても復元できるよう、位置ではなく値を保存する。
        Dictionary(uniqueKeysWithValues: fields.map { field in
            let value = values[field.id] ?? ""
            return (field.id, field.choices.contains(value) ? value : field.initial ?? field.choices[0])
        })
    }

    // 端末の文字サイズに合わせるかは読む人に必要な大きさの設定なので、プリセットを替えても引き継ぐ。
    func applying(_ next: StyleValues, to current: StyleValues) -> StyleValues {
        var values = normalized(next)
        values["system-text-size"] = normalized(current)["system-text-size"]
        return values
    }

    func presetIndex(_ values: StyleValues) -> Int {
        presets.firstIndex { applying($0.values, to: values) == values } ?? presets.count
    }

    func restore(custom: Bool = false, in store: UserDefaults = .standard) -> StyleValues {
        if let saved = store.dictionary(forKey: custom ? "style.custom" : "style.current") as? StyleValues {
            return normalized(saved)
        }
        var values = normalized(presets[0].values)
        if !custom && store.bool(forKey: "horizontal") { values["writing-mode"] = "horizontal-tb" }
        return values
    }

    func save(_ values: StyleValues, in store: UserDefaults = .standard) {
        let valid = normalized(values)
        store.set(valid, forKey: "style.current")
        if presetIndex(valid) == presets.count { store.set(valid, forKey: "style.custom") }
    }

    /// 端末の設定に合わせて拡大した後の、本文の文字サイズ。
    func fontSize(_ values: StyleValues, traits: UITraitCollection = .current) -> CGFloat {
        let values = normalized(values)
        let size = Double(values["font-size"]!)!
        let scale = values["system-text-size"] == "on" ? KumiTextStyle.systemTextScale(fontSize: size, for: traits) : 1
        return CGFloat(size * scale)
    }

    func style(_ values: StyleValues, extent: Double, traits: UITraitCollection = .current) -> KumiTextStyle {
        var css = normalized(values)
        func number(_ key: String) -> Double { Double(css[key]!)! }
        let weight = number("font-weight")
        switch css["font-family"] {
        case "serif": css["font-family"] = weight >= 700 ? "HiraMinProN-W6" : "HiraMinProN-W3"
        case "sans-serif": css["font-family"] = "HiraginoSans-W" + (weight >= 700 ? "6" : weight < 400 ? "2" : "3")
        default: css.removeValue(forKey: "font-family")
        }
        var style = KumiTextStyle()
        style.followsSystemTextSize = css.removeValue(forKey: "system-text-size") == "on"
        // 行送りは画面に整数行入る値に寄せ、ルビが本文と重ならない幅を残す。
        let size = Double(fontSize(values, traits: traits))
        // 別スレッドで測るページの寸法と表示を一致させるため、ここで倍率を決める。
        style = style.resolvingSystemTextSize(for: traits)
        let minimum = max(1.5, 1 + number("--kumi-ruby-scale") + number("--kumi-ruby-gap") + 1 / 16)
        let lines = max(1, (extent / size / max(minimum, number("line-height"))).rounded())
        let pitch = min(2.5, max(minimum, extent / lines / size))
        style.lineHeight = pitch
        style.paragraphSpacing = number("paragraphRows") * pitch
        style.colorRGBA = 0x192935ff
        css.removeValue(forKey: "paragraphRows")
        css.removeValue(forKey: "line-height")
        let rules = css.keys.sorted().map { "\($0):\(css[$0]!)" }
        style.styleSheet = "body{" + rules.joined(separator: ";") + "}" + headings
        // iOS の明朝とゴシックは太さごとにフォント名が異なる。
        if let face = css["font-family"] {
            let bold = face.hasPrefix("HiraMin") ? "HiraMinProN-W6" : "HiraginoSans-W6"
            style.styleSheet? += "h3,h4,h5{font-family:\(bold)}"
        }
        return style
    }
}

final class StyleEditor: UIViewController {
    private let catalog = ReadingStyle.shared
    private let previous: StyleValues
    private var draft: StyleValues
    private var custom: StyleValues
    private let apply: (StyleValues, Bool, Bool, PageTapSettings) -> Void
    private let pageTaps = PageTapEditor()
    private let effect = UISegmentedControl(items: PageEffect.titles)
    private let previousEffect = PageEffect.load()
    private let navigation = UISegmentedControl(items: ["ページ送り", "連続スクロール"])
    private let previousPaged: Bool
    private let columns = UISegmentedControl(items: ["見開き", "単ページ"])
    private let previousSpread: Bool
    private let groups = UISegmentedControl(items: ["文字", "段落", "組版", "操作"])
    private lazy var presets = UISegmentedControl(items: catalog.presets.map(\.name) + ["カスタム"])
    private let form = UIStackView()
    private let scroll = UIScrollView()

    init(current: StyleValues, paged: Bool, spread: Bool,
         apply: @escaping (StyleValues, Bool, Bool, PageTapSettings) -> Void) {
        previousPaged = paged
        previousSpread = spread
        previous = current
        draft = current
        custom = ReadingStyle.shared.restore(custom: true)
        self.apply = apply
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        let cancel = button("キャンセル") { [weak self] in self?.dismiss(animated: true) }
        let done = button("適用") { [weak self] in
            guard let self else { return }
            UserDefaults.standard.set(PageEffect.allCases[effect.selectedSegmentIndex].rawValue, forKey: "pageEffect")
            apply(draft, navigation.selectedSegmentIndex == 0, columns.selectedSegmentIndex == 0, pageTaps.settings)
            dismiss(animated: true)
        }
        let title = label("表示設定", 18, .semibold)
        title.textAlignment = .center
        cancel.contentHorizontalAlignment = .left
        done.contentHorizontalAlignment = .right
        let header = row([cancel, title, done])
        header.distribution = .fillEqually
        if #available(iOS 16.0, *) {
            sheetPresentationController?.detents = [.custom { min(804, $0.maximumDetentValue) }]
        }
        effect.selectedSegmentIndex = PageEffect.allCases.firstIndex(of: previousEffect) ?? 0
        navigation.selectedSegmentIndex = previousPaged ? 0 : 1
        columns.selectedSegmentIndex = previousSpread ? 0 : 1
        columns.accessibilityIdentifier = "pageColumns"
        groups.selectedSegmentIndex = 0
        groups.addAction(UIAction { [weak self] _ in self?.rebuild() }, for: .valueChanged)
        presets.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            let index = presets.selectedSegmentIndex
            draft = catalog.applying(index == catalog.presets.count ? custom : catalog.presets[index].values, to: draft)
            rebuild()
        }, for: .valueChanged)
        form.axis = .vertical
        form.spacing = 10
        scroll.addSubview(form)
        fill(form, in: scroll.contentLayoutGuide, inset: 20)
        form.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor, constant: -40).isActive = true
        let reset = row([button("前回の設定に戻す") { [weak self] in
                             guard let self else { return }
                             self.navigation.selectedSegmentIndex = self.previousPaged ? 0 : 1
                             self.columns.selectedSegmentIndex = self.previousSpread ? 0 : 1
                             self.effect.selectedSegmentIndex = PageEffect.allCases.firstIndex(of: self.previousEffect) ?? 0
                             self.pageTaps.restore()
                             self.draft = self.previous
                             self.rebuild()
                         }, UIView(),
                         button("初期値に戻す") { [weak self] in
                             guard let self else { return }
                             self.navigation.selectedSegmentIndex = 0
                             self.columns.selectedSegmentIndex = 0
                             self.effect.selectedSegmentIndex = 0
                             self.pageTaps.reset()
                             self.draft = self.catalog.normalized(self.catalog.presets[0].values)
                             self.rebuild()
                         }])
        let stack = UIStackView(arrangedSubviews: [header, navigation, presets, groups, scroll, reset])
        stack.axis = .vertical
        stack.spacing = 14
        view.addSubview(stack)
        fill(stack, in: view.safeAreaLayoutGuide)
        stack.alignment = .center
        for item in stack.arrangedSubviews {
            item.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: item === scroll ? 0 : -40).isActive = true
        }
        rebuild()
    }

    private func button(_ title: String, action: @escaping () -> Void) -> UIButton {
        let item = UIButton(type: .system)
        item.setTitle(title, for: .normal)
        item.heightAnchor.constraint(equalToConstant: 46).isActive = true
        item.addAction(UIAction { _ in action() }, for: .touchUpInside)
        return item
    }

    private func note(_ text: String) -> UILabel {
        let note = label(text, 13)
        note.textColor = .secondaryLabel
        note.numberOfLines = 0
        return note
    }

    private func select(_ field: ReadingStyle.Field, _ index: Int) {
        draft[field.id] = field.choices[index]
        let preset = catalog.presetIndex(draft)
        presets.selectedSegmentIndex = preset
        if preset == catalog.presets.count { custom = draft }
    }

    private func rebuild() {
        presets.selectedSegmentIndex = catalog.presetIndex(draft)
        form.arrangedSubviews.forEach { $0.removeFromSuperview() }
        scroll.contentOffset = .zero
        let group = groups.titleForSegment(at: groups.selectedSegmentIndex)
        if group == "操作" {
            form.addArrangedSubview(label("ページめくり", 15, .medium))
            form.addArrangedSubview(effect)
            form.addArrangedSubview(note("スライダー移動時は「なし」以外で紙がめくれます。"))
            form.addArrangedSubview(label("大きな横長の画面", 15, .medium))
            form.addArrangedSubview(columns)
            form.addArrangedSubview(note("ページ送りで使います。画面が狭いときは自動で単ページになります。"))
            form.addArrangedSubview(pageTaps)
            return
        }
        for field in catalog.fields where field.group == group {
            let index = field.choices.firstIndex(of: draft[field.id]!)!
            let title = label(field.title, 15, .medium)
            form.addArrangedSubview(title)
            if field.id == "font-size" {
                let slider = UISlider()
                slider.accessibilityLabel = field.title
                slider.maximumValue = Float(field.choices.count - 1)
                slider.value = Float(index)
                let value = label(field.choices[index] + " pt", 16, .semibold)
                value.widthAnchor.constraint(equalToConstant: 48).isActive = true
                slider.addAction(UIAction { [weak self, weak slider] _ in
                    guard let slider else { return }
                    slider.value.round()
                    let index = Int(slider.value)
                    value.text = field.choices[index] + " pt"
                    self?.select(field, index)
                }, for: .valueChanged)
                form.addArrangedSubview(row([slider, value]))
            } else {
                let choices = UISegmentedControl(items: field.labels ?? field.choices)
                choices.selectedSegmentIndex = index
                choices.addAction(UIAction { [weak self, weak choices] _ in
                    if let choices { self?.select(field, choices.selectedSegmentIndex) }
                }, for: .valueChanged)
                form.addArrangedSubview(choices)
            }
            form.setCustomSpacing(18, after: form.arrangedSubviews.last!)
        }
    }
}
