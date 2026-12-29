#if canImport(UIKit)
import UIKit

private final class PineNativeDemoImageProvider: PineNativeImageProvider {
    private let demoImage = UIGraphicsImageRenderer(size: CGSize(width: 48, height: 48)).image { context in
        UIColor(red: 0.07, green: 0.47, blue: 0.42, alpha: 1).setFill()
        context.fill(CGRect(x: 0, y: 0, width: 48, height: 48))
        UIColor.white.setFill()
        context.cgContext.fillEllipse(in: CGRect(x: 14, y: 14, width: 20, height: 20))
    }

    func image(forAssetId assetId: UInt32) -> UIImage? {
        demoImage
    }
}

public final class PineNativeDemoViewController: UIViewController {
    public let scrollView = PineNativeScrollView()
    private let imageProvider = PineNativeDemoImageProvider()
    private var didLoadFixture = false
#if PINE_NATIVE_PROFILE
    private var profileLaunch: PineNativeProfileLaunchConfiguration?
    private var profileController: PineNativeProfileController?

    public func configureProfileLaunch(_ launch: PineNativeProfileLaunchConfiguration) {
        precondition(!didLoadFixture)
        profileLaunch = launch
    }
#endif

    public override func loadView() {
        scrollView.textView.imageProvider = imageProvider
#if PINE_NATIVE_PROFILE
        if profileLaunch != nil {
            view = scrollView
            return
        }
#endif
        let page = UIView()
        page.backgroundColor = .white
        let args = ProcessInfo.processInfo.arguments
        let content: UIScrollView = args.contains("--pine-sample-fixture") || args.contains("--pine-reader-only")
            ? scrollView : reader
        content.translatesAutoresizingMaskIntoConstraints = false
        content.contentInsetAdjustmentBehavior = .never
        page.addSubview(content)
        let safe = page.safeAreaLayoutGuide
        let bottom = installTools(on: page)
        let sideInset: CGFloat = content === reader ? 0 : 24
        NSLayoutConstraint.activate([
            content.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: sideInset),
            content.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -sideInset),
            content.topAnchor.constraint(equalTo: safe.topAnchor, constant: 24),
            content.bottomAnchor.constraint(equalTo: bottom, constant: -24),
        ])
        view = page
    }

    public override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard !didLoadFixture, !(reader.superview == nil ? scrollView.bounds : reader.bounds).isEmpty else {
            return
        }
        didLoadFixture = true
#if PINE_NATIVE_PROFILE
        if let profileLaunch {
            do {
                let controller = try PineNativeProfileController(
                    launch: profileLaunch,
                    scrollView: scrollView
                )
                profileController = controller
                do {
                    try scrollView.setXhtml(
                        PineNativeRendererSample.longXhtmlFixture(repetitions: 64)
                    )
                    controller.start()
                } catch {
                    controller.failLayout(error)
                }
            } catch {
                PineNativeProfileBootstrap.reportLaunchFailure(
                    arguments: ProcessInfo.processInfo.arguments,
                    error: error
                )
            }
            return
        }
#endif
        if ProcessInfo.processInfo.arguments.contains("--pine-sample-fixture") {
            do {
                try scrollView.setXhtml(options.vertical
                    ? PineNativeRendererSample.verticalXhtmlFixture
                    : PineNativeRendererSample.longXhtmlFixture(repetitions: 64))
            } catch {
                assertionFailure("Pine native demo layout failed: \(error)")
            }
            return
        }
        loadStory(reset: true)
    }

    private let reader = PineReader(frame: .zero)
    private lazy var botchan = Bundle.main.url(forResource: "botchan", withExtension: "xhtml")
        .flatMap { try? String(contentsOf: $0, encoding: .utf8) }
    private lazy var chapter = Bundle.main.url(forResource: "chapter", withExtension: "xhtml")
        .flatMap { try? String(contentsOf: $0, encoding: .utf8) }
    private var options: ReaderOptions = {
        let args = ProcessInfo.processInfo.arguments
        let fixture = args.contains("--pine-sample-fixture") || args.contains("--pine-reader-only")
        let saved = fixture ? ReaderOptions(["sample": "fixture"]) : ReaderOptions.restore()
        return args.contains("--pine-vertical-demo") ? saved.changing("writing-mode", to: "vertical-rl") : saved
    }()
    private var fraction: CGFloat = 0
    private var running = false
    private var measuring = false
    private var link: CADisplayLink?
    private var previous: CFTimeInterval = 0
    private var elapsed: Double = 0
    private var frames = 0
    private var missed = 0
    private var drawTime: Double = 0
    private var draws = 0
    private let stats = UILabel()
    private let engines = UISegmentedControl(items: ["Core Graphics", "Metal"])
    private let speed = UISegmentedControl(items: ComparisonSpeed.names)
    private let compare = UIButton(type: .system)
    private let controls = UIStackView()
    private var comparison: ReaderComparison?
    private var showingResult = false
    private var startedPreparingMetal = false
    private var requestedComparison = false
    private let play = UIButton(type: .system)
    private let meter = UIButton(type: .system)
    private let left = UIButton(type: .system)
    private let right = UIButton(type: .system)
    private var back: UIButton { options.vertical ? right : left }
    private var nextSection: UIButton { options.vertical ? left : right }
    private let position = UIButton(type: .system)
    private let tools = UIStackView()
    private let scrubber = UIStackView()
    private let preview = UILabel()
    private let slider = UISlider()
    private lazy var story = Bundle.main.url(forResource: "novel", withExtension: "xhtml")
        .flatMap { try? String(contentsOf: $0, encoding: .utf8) }

    private func installTools(on page: UIView) -> NSLayoutYAxisAnchor {
        let args = ProcessInfo.processInfo.arguments
        let safe = page.safeAreaLayoutGuide
        if args.contains("--pine-sample-fixture") || args.contains("--pine-reader-only") {
            return safe.bottomAnchor
        }
        reader.didChange = { [weak self] in self?.refreshPosition() }
        reader.didRequestSlider = { [weak self] in self?.toggleSlider() }
        reader.didSelect = { [weak self] in
            self?.running = false
            self?.setSliderVisible(false)
            self?.refresh()
        }
        let settings = UIButton(type: .system)
        settings.setTitle("設定", for: .normal)
        settings.addTarget(self, action: #selector(openSettings), for: .touchUpInside)
        play.addTarget(self, action: #selector(togglePlay), for: .touchUpInside)
        meter.addTarget(self, action: #selector(toggleMeter), for: .touchUpInside)
        left.setImage(UIImage(systemName: "chevron.left"), for: .normal)
        right.setImage(UIImage(systemName: "chevron.right"), for: .normal)
        back.addTarget(self, action: #selector(changeSection(_:)), for: .touchUpInside)
        nextSection.addTarget(self, action: #selector(changeSection(_:)), for: .touchUpInside)
        position.titleLabel?.font = .monospacedDigitSystemFont(ofSize: 12, weight: .medium)
        position.accessibilityIdentifier = "readingProgress"
        position.accessibilityHint = "移動スライダーを表示します"
        position.addTarget(self, action: #selector(toggleSlider), for: .touchUpInside)
        stats.font = .monospacedDigitSystemFont(ofSize: 12, weight: .medium)
        stats.textAlignment = .center
        stats.numberOfLines = 3
        stats.adjustsFontSizeToFitWidth = true
        stats.minimumScaleFactor = 0.75
        stats.accessibilityIdentifier = "rendererStats"
        engines.selectedSegmentIndex = 0
        engines.accessibilityIdentifier = "renderer"
        engines.addTarget(self, action: #selector(changeRenderer), for: .valueChanged)
        compare.setTitle("自動比較", for: .normal)
        compare.titleLabel?.font = .systemFont(ofSize: 15, weight: .semibold)
        compare.setContentHuggingPriority(.required, for: .horizontal)
        compare.addTarget(self, action: #selector(compareRenderers), for: .touchUpInside)
        let initial = UserDefaults.standard.string(forKey: "comparisonSpeed").flatMap(Int.init) ?? 1
        speed.selectedSegmentIndex = ComparisonSpeed(initial).index
        speed.accessibilityIdentifier = "comparisonSpeed"
        speed.isHidden = true
        controls.addArrangedSubview(engines)
        controls.addArrangedSubview(compare)
        controls.spacing = 14
        controls.alignment = .center
        controls.isHidden = true
        controls.tintColor = UIColor(red: 0, green: 0.38, blue: 0.34, alpha: 1)
        reader.didFailMetal = { [weak self] in
            guard let self else { return }
            self.finishComparison(restoreRenderer: false)
            self.engines.selectedSegmentIndex = 0
            self.engines.setEnabled(false, forSegmentAt: 1)
            self.compare.isEnabled = false
            self.showingResult = true
            self.stats.text = "Metal を利用できないため Core Graphics で描画します"
            self.stats.isHidden = false
            self.refresh()
        }
        stats.textColor = .darkGray
        stats.isHidden = true
        for item in [settings, left, position, right, play, meter] { tools.addArrangedSubview(item) }
        tools.distribution = .equalSpacing
        preview.font = .monospacedDigitSystemFont(ofSize: 13, weight: .medium)
        preview.textColor = .darkGray
        preview.setContentHuggingPriority(.required, for: .horizontal)
        slider.accessibilityLabel = "読書位置"
        slider.addTarget(self, action: #selector(previewPosition), for: .valueChanged)
        slider.addTarget(self, action: #selector(seekPosition), for: [.touchUpInside, .touchUpOutside])
        slider.addTarget(self, action: #selector(cancelSeek), for: .touchCancel)
        let close = UIButton(type: .system)
        close.setTitle("閉じる", for: .normal)
        close.setContentHuggingPriority(.required, for: .horizontal)
        close.addTarget(self, action: #selector(toggleSlider), for: .touchUpInside)
        for item in [preview, slider, close] as [UIView] { scrubber.addArrangedSubview(item) }
        scrubber.spacing = 12
        scrubber.isHidden = true
        let row = UIStackView(arrangedSubviews: [tools, scrubber])
        row.axis = .vertical
        row.tintColor = UIColor(red: 0.0, green: 0.38, blue: 0.34, alpha: 1)
        for button in [settings, back, nextSection, play, meter] {
            button.widthAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
            button.titleLabel?.font = .systemFont(ofSize: 15, weight: .semibold)
        }
        let bar = UIStackView(arrangedSubviews: [controls, speed, stats, row])
        bar.axis = .vertical
        bar.translatesAutoresizingMaskIntoConstraints = false
        page.addSubview(bar)
        let height = stats.heightAnchor.constraint(equalToConstant: 54)
        height.priority = .defaultHigh
        NSLayoutConstraint.activate([
            bar.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 12),
            bar.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -12),
            bar.bottomAnchor.constraint(equalTo: safe.bottomAnchor),
            row.heightAnchor.constraint(equalToConstant: 46),
            height,
        ])
        NotificationCenter.default.addObserver(self, selector: #selector(suspend),
            name: UIApplication.willResignActiveNotification, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(refresh),
            name: UIApplication.didBecomeActiveNotification, object: nil)
        refresh()
        return bar.topAnchor
    }

    private func loadStory(reset: Bool) {
        guard let text = options.isBotchan ? botchan : (options.count == 1 ? story : chapter) else {
            stats.text = "本文を読み込めません"
            stats.isHidden = false
            return
        }
        do {
            if reader.superview == nil {
                try scrollView.setXhtml(options.source(text))
            } else {
                try reader.configure(options.source(text), options, reset: reset)
            }
            fraction = 0
            refresh()
        } catch {
            running = false
            refresh()
            stats.isHidden = false
            stats.text = "組版に失敗しました"
        }
    }

    @objc private func openSettings() {
        running = false
        refresh()
        let form = ReaderSettings()
        form.options = options
        form.apply = { [weak self] new, taps in
            guard let self else { return }
            let reload = self.options.layout != new.layout
            let reset = self.options.count != new.count || self.options.isBotchan != new.isBotchan
            new.save()
            taps.save()
            self.reader.pageTaps = taps
            self.options = new
            if reload {
                self.resetMeter()
                self.loadStory(reset: reset)
            }
        }
        present(UINavigationController(rootViewController: form), animated: true)
    }

    @objc private func changeSection(_ sender: UIButton) {
        reader.step(sender === nextSection ? 1 : -1)
    }

    private func setSliderVisible(_ visible: Bool) {
        tools.isHidden = visible
        scrubber.isHidden = !visible
    }

    @objc private func toggleSlider() {
        guard reader.limit > 0 else { return }
        running = false
        setSliderVisible(scrubber.isHidden)
        refresh()
    }

    @objc private func previewPosition() {
        let label = reader.preview(Int(slider.value.rounded()))
        preview.text = label
        slider.accessibilityValue = label
        if !slider.isTracking { seekPosition() }
    }

    @objc private func seekPosition() {
        reader.jump(Int(slider.value.rounded()))
        refreshPosition()
    }

    @objc private func cancelSeek() { refreshPosition() }

    @objc private func togglePlay() {
        if let text = reader.selectedText {
            UIPasteboard.general.string = text
            reader.clearSelection()
            refresh()
            return
        }
        if !running && reader.limit == 0 {
            let alert = UIAlertController(title: "全文が表示されています",
                message: "設定で長い本文を選ぶか、文字を大きくすると自動スクロールを試せます。", preferredStyle: .alert)
            alert.addAction(UIAlertAction(title: "閉じる", style: .cancel))
            alert.addAction(UIAlertAction(title: "設定", style: .default) { [weak self] _ in self?.openSettings() })
            present(alert, animated: true)
            return
        }
        if !running && atEnd { reader.seek(0) }
        resetMeter()
        running.toggle()
        refresh()
    }

    @objc private func toggleMeter() {
        if reader.selection != nil { reader.clearSelection(); refresh(); return }
        measuring.toggle()
        if measuring && !startedPreparingMetal {
            startedPreparingMetal = true
            engines.setEnabled(false, forSegmentAt: 1)
            Task { [weak self] in
                let ready = await PineMetalRenderer.prepare()
                guard let self else { return }
                engines.setEnabled(ready, forSegmentAt: 1)
                compare.isEnabled = ready && reader.selection == nil
            }
        }
        speed.isHidden = !measuring
        controls.isHidden = !measuring
        stats.isHidden = !measuring
        resetMeter()
        reader.didDraw = measuring ? { [weak self] seconds in
            self?.comparison?.record(seconds)
            self?.drawTime += seconds
            self?.draws += 1
        } : nil
        refresh()
    }

    private func resetMeter() {
        missed = 0
        showingResult = false
        stats.text = "計測中…"
    }

    @objc private func changeRenderer() {
        resetMeter()
        reader.setMetal(engines.selectedSegmentIndex == 1)
        refresh()
    }

    @objc private func compareRenderers() {
        if comparison != nil {
            finishComparison()
            resetMeter()
            refresh()
            return
        }
        guard reader.book != nil, !reader.isDecelerating, !reader.isDragging, reader.selection == nil else { return }
        running = false
        resetMeter()
        setSliderVisible(false)
        tools.isUserInteractionEnabled = false
        reader.isUserInteractionEnabled = false
        engines.isEnabled = false
        compare.setTitle("中止", for: .normal)
        reader.resetImageCache()
        speed.isEnabled = false
        comparison = ReaderComparison(reader, speed: ComparisonSpeed(speed.selectedSegmentIndex))
        beginPass()
        refresh()
    }

    private func beginPass() {
        guard let comparison else { return }
        engines.selectedSegmentIndex = comparison.metal ? 1 : 0
        stats.text = "\(comparison.backend)  ·  \(comparison.operation)を計測中…"
        comparison.beginPass(reader)
    }

    private func finishComparison(restoreRenderer: Bool = true, keepPosition: Bool = false) {
        guard let test = comparison else { return }
        comparison = nil
        speed.isEnabled = true
        tools.isUserInteractionEnabled = true
        reader.isUserInteractionEnabled = true
        engines.isEnabled = true
        compare.setTitle("自動比較", for: .normal)
        if restoreRenderer { reader.setMetal(test.originalMetal) }
        engines.selectedSegmentIndex = reader.usesMetal ? 1 : 0
        if !keepPosition { reader.seek(test.originalDistance) }
    }

    @objc private func suspend() {
        if comparison != nil { finishComparison(); resetMeter() }
        running = false
        refresh()
        link?.invalidate()
        link = nil
    }

    public override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
#if PINE_NATIVE_PROFILE
        if profileLaunch != nil { return }
#endif
        if !requestedComparison {
            requestedComparison = true
            let args = ProcessInfo.processInfo.arguments
            if args.contains("--pine-metal") { engines.selectedSegmentIndex = 1; changeRenderer() }
            if args.contains("--pine-compare-renderers") {
                toggleMeter()
                view.layoutIfNeeded()
                compareRenderers()
            }
            if args.contains("--pine-gallery") || args.contains("--pine-check-gallery") {
                let gallery = UINavigationController(rootViewController: TypographyGallery())
                gallery.modalPresentationStyle = .fullScreen
                present(gallery, animated: false) {
                    if args.contains("--pine-check-gallery") { GalleryCheck.run(in: gallery) }
                }
            }
        }
        refresh()
    }

    public override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        suspend()
    }

    private func refreshPosition() {
        let label = reader.indicator
        if position.currentTitle != label { position.setTitle(label, for: .normal) }
        position.isEnabled = reader.limit > 0
        if !scrubber.isHidden {
            if reader.limit <= 0 { setSliderVisible(false) }
            if !slider.isTracking {
                slider.semanticContentAttribute = reader.vertical ? .forceRightToLeft : .forceLeftToRight
                slider.maximumValue = Float(max(1, reader.lastStop))
                slider.value = Float(reader.currentStop)
                slider.accessibilityValue = label
                preview.text = label
            }
        }
        for element in [back, nextSection, position] as [UIView] {
            element.isHidden = reader.limit <= 0 && !reader.paged
        }
        back.isEnabled = reader.distance > 0
        nextSection.isEnabled = !atEnd
    }

    @objc private func refresh() {
        let selected = reader.selection != nil
        compare.isEnabled = !selected && engines.isEnabledForSegment(at: 1)
        play.setTitle(selected ? "コピー" : (running ? "停止" : "再生"), for: .normal)
        meter.setTitle(selected ? "解除" : (measuring ? "隠す" : "計測"), for: .normal)
        back.accessibilityLabel = "前へ"
        nextSection.accessibilityLabel = "次へ"
        refreshPosition()
        fraction = 0
        link?.invalidate()
        link = nil
        previous = 0
        elapsed = 0
        frames = 0
        draws = 0
        drawTime = 0
        guard running || (measuring && !showingResult) else { return }
        let clock = CADisplayLink(target: self, selector: #selector(tick(_:)))
        clock.preferredFramesPerSecond = view.window?.screen.maximumFramesPerSecond ?? 0
        clock.add(to: .main, forMode: .common)
        link = clock
    }

    private var atEnd: Bool { reader.distance >= reader.limit }

    @objc private func tick(_ clock: CADisplayLink) {
        let dt = clock.timestamp - previous
        let ready = previous > 0
        previous = clock.timestamp
        guard ready, dt > 0 else { return }
        if let test = comparison {
            guard reader.bounds.size == test.size else {
                finishComparison()
                resetMeter()
                return
            }
            if test.advance(reader, interval: dt, nextBudget: clock.targetTimestamp - clock.timestamp) {
                if test.results.count == 1 {
                    beginPass()
                } else {
                    showingResult = true
                    stats.text = (["\(test.operation)  ·  秒\(ComparisonSpeed.rates[speed.selectedSegmentIndex])画面  ·  描画と間隔は p95"] + test.results.map(\.label)).joined(separator: "\n")
                    if ProcessInfo.processInfo.arguments.contains("--pine-compare-renderers"),
                       let url = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first {
                        try? JSONEncoder().encode(test.results).write(to: url.appendingPathComponent("comparison.json"), options: .atomic)
                    }
                    // 画面テストでは先読みした行そのものを比較できるようにする。
                    finishComparison(keepPosition: ProcessInfo.processInfo.arguments.contains("--pine-compare-end"))
                    refresh()
                }
            }
            return
        }
        if running && !reader.isTracking && !reader.isDecelerating {
            if atEnd { running = false; refresh(); return }
            let scale = view.window?.screen.scale ?? 1
            fraction += CGFloat(min(dt, 0.1)) * options.speed * scale
            if reader.paged {
                if fraction >= reader.bounds.width * scale {
                    fraction = 0
                    reader.step(1)
                }
            } else {
                let step = floor(fraction)
                fraction -= step
                reader.seek(reader.distance + step / scale)
            }
        }
        guard measuring, !showingResult else { return }
        frames += 1
        elapsed += dt
        let period = clock.targetTimestamp - clock.timestamp
        if period > 0 { missed += max(0, Int((dt / period).rounded()) - 1) }
        guard elapsed >= 0.5 else { return }
        let draw = draws == 0 ? "—" : String(format: "%.2f ms", drawTime * 1000 / Double(draws))
        stats.text = String(format: "%.1f FPS  ·  %.1f ms  ·  遅延推定 %d\n描画処理 %@  ·  メモリ %@",
            Double(frames) / elapsed, 1000 * elapsed / Double(frames), missed, draw, memory())
        elapsed = 0
        frames = 0
        drawTime = 0
        draws = 0
    }

    private func memory() -> String {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout.size(ofValue: info) / MemoryLayout<integer_t>.size)
        let status = withUnsafeMutablePointer(to: &info) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return status == KERN_SUCCESS ? "\(info.phys_footprint / 1048576) MiB" : "—"
    }
}

struct ReaderOptions: Equatable {
    struct Field: Decodable {
        let id: String
        let title: String
        let group: String?
        let choices: [String]
        let labels: [String]?
        let initial: String?
    }
    struct Preset: Decodable {
        let name: String
        let values: [String: String]
    }
    struct Catalog: Decodable {
        let fields: [Field]
        let presets: [Preset]
    }
    static let catalog: Catalog = {
        guard let url = Bundle.main.url(forResource: "reader-settings", withExtension: "json"),
              let data = try? Data(contentsOf: url),
              let catalog = try? JSONDecoder().decode(Catalog.self, from: data)
        else { preconditionFailure("reader-settings.json がありません") }
        var fields = catalog.fields
        if let index = fields.firstIndex(where: { $0.id == "copies" }) {
            fields.insert(Field(id: "sample", title: "本文", group: nil,
                                choices: ["botchan", "fixture"], labels: ["坊っちゃん（一）", "始発の傘"], initial: "botchan"),
                          at: index)
        }
        return Catalog(fields: fields, presets: catalog.presets)
    }()
    private static let currentKey = "reader.options.v1"
    private static let customKey = "reader.custom.v1"
    private(set) var values: [String: String] = [:]

    init(_ saved: [String: String] = [:]) {
        // 本文の選択肢を追加する前の設定では、文章量が指定されたら「始発の傘」を使う。
        var saved = saved
        if saved["copies"] != nil && saved["sample"] == nil { saved["sample"] = "fixture" }
        // 保存済みの古い値や未知の属性を本文のスタイルに流さない。
        for field in Self.catalog.fields {
            let value = saved[field.id] ?? ""
            values[field.id] = field.choices.contains(value) ? value : field.initial ?? field.choices[0]
        }
    }

    static func restore(custom: Bool = false, from store: UserDefaults = .standard) -> Self {
        Self(store.dictionary(forKey: custom ? customKey : currentKey) as? [String: String] ?? [:])
    }

    func save(to store: UserDefaults = .standard) {
        store.set(values, forKey: Self.currentKey)
        if presetIndex == Self.catalog.presets.count { store.set(values, forKey: Self.customKey) }
    }

    var typography: [String: String] {
        values.filter { !["panes", "copies", "speed", "sample"].contains($0.key) }
    }
    var presetIndex: Int {
        Self.catalog.presets.firstIndex { Self($0.values).typography == typography } ?? Self.catalog.presets.count
    }
    func replacingTypography(_ source: Self) -> Self {
        Self(values.merging(source.typography) { _, new in new })
    }
    func changing(_ id: String, to value: String) -> Self {
        var next = values
        next[id] = value
        return Self(next)
    }

    var layout: [String: String] { values.filter { $0.key != "speed" } }
    var vertical: Bool { values["writing-mode"] == "vertical-rl" }
    var isBotchan: Bool { values["sample"] == "botchan" }
    var count: Int { isBotchan ? 1 : Int(values["copies"]!)! }
    var panes: Int { Int(values["panes"]!)! }
    var speed: CGFloat { number("speed") }
    private func number(_ id: String) -> CGFloat { CGFloat(Double(values[id]!)!) }

    // 行画像の切り出し位置をコアのルビ領域と一致させる。
    private var spacing: CGFloat {
        max(number("line-height"), 1 + number("--pine-ruby-scale") + number("--pine-ruby-gap") + 1 / 16)
    }
    var pitch: CGFloat { number("font-size") * spacing }

    func source(_ story: String) -> String {
        var css = typography
        css.removeValue(forKey: "paragraphRows")
        css["--pine-paragraph-spacing"] = String(Double(number("paragraphRows") * spacing))
        css["line-height"] = String(Double(spacing))
        let bold = number("font-weight") >= 700
        switch css["font-family"] {
        case "serif":
            css["font-family"] = bold ? "HiraMinProN-W6" : "HiraMinProN-W3"
        case "sans-serif":
            let weight = bold ? 6 : (number("font-weight") < 400 ? 2 : 3)
            css["font-family"] = "HiraginoSans-W\(weight)"
        default: break
        }
        let style = css.keys.sorted().map { "\($0):\(css[$0]!)" }.joined(separator: ";")
        return story.replacingOccurrences(of: "<body>", with: "<body style='\(style)'>")
    }
}

private final class ReaderSettings: UIViewController {
    var options = ReaderOptions()
    var apply: ((ReaderOptions, PageTapSettings) -> Void)?
    private let pageTaps = PageTapEditor()
    private var custom = ReaderOptions.restore(custom: true)
    private let preset = UISegmentedControl(items: ReaderOptions.catalog.presets.map(\.name) + ["カスタム"])
    private let stack = UIStackView()
    private var pickers: [String: UISegmentedControl] = [:]
    private let slider = UISlider()
    private let sizeLabel = UILabel()
    private let sampleNote = UILabel()
    private let copiesLabel = UILabel()

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "開発者メニュー"
        view.backgroundColor = .systemBackground
        view.tintColor = UIColor(red: 0, green: 0.42, blue: 0.36, alpha: 1)
        navigationItem.leftBarButtonItem = UIBarButtonItem(barButtonSystemItem: .cancel, target: self, action: #selector(cancel))
        navigationItem.rightBarButtonItem = UIBarButtonItem(title: "適用", style: .done, target: self, action: #selector(save))
        let scroll = UIScrollView()
        stack.axis = .vertical
        stack.spacing = 8
        view.addSubview(scroll)
        scroll.addSubview(stack)
        scroll.translatesAutoresizingMaskIntoConstraints = false
        stack.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor, constant: 20),
            stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor, constant: 16),
            stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor, constant: -20),
            stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor, constant: -24),
            stack.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor, constant: -40),
        ])
        preset.accessibilityLabel = "プリセット"
        preset.addTarget(self, action: #selector(selectPreset), for: .valueChanged)
        stack.addArrangedSubview(preset)
        let actions = UIStackView()
        actions.distribution = .equalSpacing
        for (title, action) in [("前回の設定に戻す", #selector(restore)), ("初期値に戻す", #selector(reset))] {
            let button = UIButton(type: .system)
            button.setTitle(title, for: .normal)
            button.addTarget(self, action: action, for: .touchUpInside)
            actions.addArrangedSubview(button)
        }
        stack.addArrangedSubview(actions)
        let gallery = UIButton(type: .system)
        gallery.setTitle("組版見本を見る", for: .normal)
        gallery.accessibilityIdentifier = "openGallery"
        gallery.addTarget(self, action: #selector(openGallery), for: .touchUpInside)
        stack.addArrangedSubview(gallery)
        for (index, field) in ReaderOptions.catalog.fields.enumerated() {
            if let group = field.group {
                let heading = UILabel()
                heading.text = group
                heading.font = .preferredFont(forTextStyle: .headline)
                heading.textColor = view.tintColor
                heading.accessibilityTraits = .header
                stack.addArrangedSubview(heading)
            }
            let title = field.title + (field.id == "speed" ? "（pt/秒）" : "")
            let label = field.id == "font-size" ? sizeLabel : (field.id == "copies" ? copiesLabel : UILabel())
            label.text = title
            label.font = .preferredFont(forTextStyle: .subheadline)
            stack.addArrangedSubview(label)
            let control: UIControl
            if field.id == "font-size" {
                slider.minimumValue = Float(field.choices.first!)!
                slider.maximumValue = Float(field.choices.last!)!
                slider.addTarget(self, action: #selector(changeSize), for: .valueChanged)
                control = slider
            } else {
                let picker = UISegmentedControl(items: field.labels ?? field.choices)
                picker.tag = index
                picker.addTarget(self, action: #selector(selectOption(_:)), for: .valueChanged)
                pickers[field.id] = picker
                control = picker
            }
            control.accessibilityLabel = title
            stack.addArrangedSubview(control)
            stack.setCustomSpacing(18, after: control)
            if field.id == "sample" {
                sampleNote.font = .preferredFont(forTextStyle: .footnote)
                sampleNote.textColor = .secondaryLabel
                sampleNote.numberOfLines = 0
                stack.addArrangedSubview(sampleNote)
            }
            if field.id == "panes" {
                stack.addArrangedSubview(pageTaps)
                stack.setCustomSpacing(18, after: pageTaps)
            }
        }
        let hint = UILabel()
        hint.font = .preferredFont(forTextStyle: .footnote)
        hint.textColor = .secondaryLabel
        hint.numberOfLines = 0
        hint.text = "適用すると次回も同じ設定で開きます。書体によっては最も近い太さを使います。ルビが大きいときは行送りを自動で広げます。"
        stack.addArrangedSubview(hint)
        update()
    }

    private func update() {
        copiesLabel.isHidden = options.isBotchan
        pickers["copies"]?.isHidden = options.isBotchan
        sampleNote.text = options.isBotchan
            ? "夏目漱石『坊っちゃん』第一章（約7,500字）。青空文庫の本文をルビ付きで収録。"
            : "1万字以上は、同じ1,000字の章を繰り返して表示します。"
        preset.selectedSegmentIndex = options.presetIndex
        for field in ReaderOptions.catalog.fields {
            let value = options.values[field.id]!
            if field.id == "font-size" {
                slider.value = Float(value)!
                sizeLabel.text = "文字サイズ　\(value) pt"
            } else {
                pickers[field.id]?.selectedSegmentIndex = field.choices.firstIndex(of: value)!
            }
        }
    }
    @objc private func selectPreset() {
        let presets = ReaderOptions.catalog.presets
        if options.presetIndex == presets.count { custom = options }
        let i = preset.selectedSegmentIndex
        options = options.replacingTypography(i == presets.count ? custom : ReaderOptions(presets[i].values))
        update()
    }
    @objc private func changeSize() {
        let value = String(Int(slider.value.rounded()))
        options = options.changing("font-size", to: value)
        slider.value = Float(value)!
        sizeLabel.text = "文字サイズ　\(value) pt"
        preset.selectedSegmentIndex = options.presetIndex
    }
    @objc private func selectOption(_ sender: UISegmentedControl) {
        let field = ReaderOptions.catalog.fields[sender.tag]
        options = options.changing(field.id, to: field.choices[sender.selectedSegmentIndex])
        update()
    }
    @objc private func restore() { options = ReaderOptions.restore(); pageTaps.restore(); update() }
    @objc private func reset() { options = ReaderOptions(); pageTaps.reset(); update() }
    @objc private func openGallery() {
        navigationController?.pushViewController(TypographyGallery(), animated: true)
    }
    @objc private func cancel() { dismiss(animated: true) }
    @objc private func save() { apply?(options, pageTaps.settings); dismiss(animated: true) }
}
#endif
