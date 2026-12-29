import Pine
import UIKit

final class Reader: UIViewController, UIGestureRecognizerDelegate {
    private let sideInset: CGFloat = 18
    private let book: Book
    private let body = BookViewport()
    private weak var suspendedContentPop: UIGestureRecognizer?
    private var pageTaps = PageTapSettings.restore()
    private let clock = label("", 12)
    private var clockTimer: Timer?
    private var textTop: NSLayoutConstraint!
    private let mode = UISegmentedControl(items: ["縦書き", "横書き"])
    private let progress = UIButton(type: .custom)
    private lazy var toolbar = row([slider, mode], gap: 14)
    private lazy var settings = UIBarButtonItem(image: UIImage(systemName: "textformat.size"),
        style: .plain, target: self, action: #selector(editStyle))
    private let slider = UISlider()
    private let notice = label("", 15)
    private let retry = UIButton(type: .system)
    private var content = BookContent()
    private var sections: [String] { content.sections }
    private var displayedHeading: Int?
    private lazy var contentsButton = UIBarButtonItem(image: UIImage(systemName: "list.bullet"),
        style: .plain, target: self, action: #selector(showContents))
    private var request: Task<Void, Never>?
    private var layoutTask: Task<Void, Never>?
    private var format: BookViewport.Format?
    private var settled: (anchor: PinePosition, shown: PinePosition)?
    private var illustrations: IllustrationStore?
    private let retryIllustrations = UIButton(type: .system)
    /// 表示中の本文。挿絵の大きさが分かったときに、変わった区間だけを測り直すために残す。
    private var installed: (text: IllustratedText, layout: BookLayout, shapes: IllustrationShapes)?
    private var values = ReadingStyle.shared.restore()
    private var paged = !UserDefaults.standard.bool(forKey: "continuous")
    private var spread = !UserDefaults.standard.bool(forKey: "singlePage")
    private var vertical: Bool { values["writing-mode"] != "horizontal-tb" }
    private var total = 0
    private var speed = ComparisonSpeed()
    private var comparison: BookComparison?
    private var results = [BookComparison.Result]()
    private var normalItems: [UIBarButtonItem] {
        [settings, contentsButton, searchButton, developer]
    }
    private lazy var searchButton = UIBarButtonItem(image: UIImage(systemName: "magnifyingglass"), style: .plain,
                                                    target: self, action: #selector(openSearch))
    // 検索用のデータは最初に検索するときに作り、作品を閉じるまで使う。
    private var searchIndex: Task<SearchIndex, Error>?
    private var searchResults = SearchController.Results()
    private var finding: Finding?
    private let searchBar = SearchBar()
    private lazy var store = AnnotationStore(book: book.id)
    // 今の本文での位置。見つからないものは入れない。
    private var places = [String: Place]()
    private struct Place {
        let start: Int
        let parts: [BookRange]
    }
    private var locating: Task<Void, Never>?
    private let bookmark = UIButton(type: .custom)

    // ページの区切りが同じかを比べる値。文字の色は区切りに影響しない。
    private var pages: BookViewport.Format? {
        var pages = format
        pages?.style.colorRGBA = nil
        return pages
    }

    /// 検索結果から移動している間の状態。
    private struct Finding {
        var index: Int
        let origin: BookRange
        let stop: Int
        let pages: BookViewport.Format?
        // 挿絵の大きさが分かると、書式が同じでもページの区切りが動く。
        let shapes: IllustrationShapes?
    }
    private lazy var developer = UIBarButtonItem(image: UIImage(systemName: "speedometer"), style: .plain,
                                                 target: self, action: #selector(openDeveloper))
    private var footer: UIStackView!

    init(_ book: Book) {
        self.book = book
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        title = book.title
        navigationItem.largeTitleDisplayMode = .never
        settings.accessibilityLabel = "表示設定"
        developer.accessibilityLabel = "開発者メニュー"
        developer.isEnabled = false
        navigationItem.rightBarButtonItems = normalItems
        body.onMetalFailure = { [weak self] in self?.metalFailed() }
        NotificationCenter.default.addObserver(self, selector: #selector(cancelComparison),
                                               name: UIApplication.willResignActiveNotification, object: nil)
        updateChapter()
        contentsButton.accessibilityLabel = "目次、しおり、メモ"
        body.selectionActions = [
            PineSelectionAction(title: "マーカー") { [weak self] in self?.mark(withNote: false) },
            PineSelectionAction(title: "メモ") { [weak self] in self?.mark(withNote: true) },
        ]
        bookmark.accessibilityLabel = "しおり"
        bookmark.accessibilityIdentifier = "bookmark"
        bookmark.addTarget(self, action: #selector(toggleBookmark), for: .touchUpInside)
        searchButton.accessibilityLabel = "本文を検索"
        searchBar.onStep = { [weak self] delta in self?.step(delta) }
        searchBar.onReturn = { [weak self] in self?.returnFromSearch() }
        searchBar.onClose = { [weak self] in self?.endSearch() }
        let font = UIFont.monospacedDigitSystemFont(ofSize: 12, weight: .regular)
        clock.font = font
        clock.textColor = .secondaryLabel
        clock.alpha = 0.78
        clock.textAlignment = .center
        view.addSubview(clock)
        clock.accessibilityIdentifier = "readingClock"
        view.addSubview(bookmark)
        mode.selectedSegmentIndex = vertical ? 0 : 1
        mode.addTarget(self, action: #selector(updateStyle), for: .valueChanged)
        progress.accessibilityIdentifier = "readingProgress"
        progress.titleLabel?.font = font
        progress.setTitleColor(.secondaryLabel, for: .normal)
        progress.alpha = 0.78
        progress.accessibilityHint = "読書の操作ボタンを表示または非表示にします"
        progress.addTarget(self, action: #selector(toggleControls), for: .touchUpInside)
        if body.effect == .curl { PageCurl.prepare() }
        slider.addAction(UIAction { _ in PageCurl.prepare() }, for: .touchDown)
        slider.accessibilityLabel = "読書位置"
        slider.addTarget(self, action: #selector(preview), for: .valueChanged)
        slider.addTarget(self, action: #selector(seek), for: [.touchUpInside, .touchUpOutside])
        slider.addTarget(self, action: #selector(cancelSeek), for: .touchCancel)
        // バーを開閉しても本文の高さを変えず、再組版によるページのずれを防ぐ。
        footer = UIStackView(arrangedSubviews: [progress, toolbar, searchBar])
        footer.axis = .vertical
        footer.heightAnchor.constraint(equalToConstant: 68).isActive = true
        let height = toolbar.heightAnchor.constraint(equalToConstant: 48)
        height.priority = .defaultHigh
        height.isActive = true
        let searchHeight = searchBar.heightAnchor.constraint(equalToConstant: 48)
        searchHeight.priority = .defaultHigh
        searchHeight.isActive = true
        let width = mode.widthAnchor.constraint(equalToConstant: 144)
        width.priority = .defaultHigh
        width.isActive = true
        slider.setContentHuggingPriority(.defaultLow, for: .horizontal)
        progress.setContentCompressionResistancePriority(.defaultLow, for: .vertical)
        showControls(false)
        // 本文の上、時計と操作部の下に画面全体を覆う紙を挿入できるようにする。
        view.insertSubview(body, belowSubview: clock)
        view.addSubview(footer)
        addIllustrationRetry()
        body.translatesAutoresizingMaskIntoConstraints = false
        footer.translatesAutoresizingMaskIntoConstraints = false
        textTop = body.topAnchor.constraint(equalTo: view.topAnchor)
        NSLayoutConstraint.activate([
            body.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            body.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            textTop,
            body.bottomAnchor.constraint(equalTo: footer.topAnchor),
            footer.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            footer.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            footer.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor)
        ])
        footer.isLayoutMarginsRelativeArrangement = true
        footer.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 0, leading: sideInset, bottom: 0, trailing: sideInset)
        body.accessibilityIdentifier = "bookViewport"
        body.onProgress = { [weak self] page, count in
            self?.refresh(page, count)
        }
        body.onError = { [weak self] in self?.fail($0) }
        let tap = UITapGestureRecognizer(target: self, action: #selector(tap))
        tap.delegate = self
        body.addGestureRecognizer(tap)
        let edgePop = navigationController?.interactivePopGestureRecognizer
        if let edgePop { body.panGestureRecognizer.require(toFail: edgePop) }
        retry.setTitle("もう一度試す", for: .normal)
        retry.addTarget(self, action: #selector(load), for: .touchUpInside)
        notice.numberOfLines = 0
        notice.textAlignment = .center
        let status = UIStackView(arrangedSubviews: [notice, retry])
        status.axis = .vertical
        status.spacing = 10
        status.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(status)
        NSLayoutConstraint.activate([
            status.centerYAnchor.constraint(equalTo: body.centerYAnchor),
            status.leadingAnchor.constraint(equalTo: body.leadingAnchor, constant: 12),
            status.trailingAnchor.constraint(equalTo: body.trailingAnchor, constant: -12),
        ])
        NotificationCenter.default.addObserver(self, selector: #selector(savePosition),
                                               name: UIApplication.didEnterBackgroundNotification, object: nil)
        for name in [UIApplication.didBecomeActiveNotification, UIApplication.significantTimeChangeNotification] {
            NotificationCenter.default.addObserver(self, selector: #selector(updateClock), name: name, object: nil)
        }
        load()
    }

    override var prefersStatusBarHidden: Bool { true }

    @objc private func updateClock() {
        clockTimer?.invalidate()
        guard viewIfLoaded?.window != nil, toolbar.isHidden else { return }
        let now = Date()
        let time = Calendar.current.dateComponents([.hour, .minute], from: now)
        clock.text = String(format: "%02d:%02d", time.hour ?? 0, time.minute ?? 0)
        // 画面を開いた秒数に左右されず、分が切り替わるタイミングで更新する。
        let delay = 60 - now.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 60)
        clockTimer = Timer.scheduledTimer(withTimeInterval: delay, repeats: false) { [weak self] _ in
            self?.updateClock()
        }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        updateNavigationBar()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        updateClock()
        // 本文からの右向きの操作は読書に使い、画面端から戻る標準の操作は残す。
        if #available(iOS 26, *), let pop = navigationController?.interactiveContentPopGestureRecognizer,
           pop.isEnabled {
            suspendedContentPop = pop
            pop.isEnabled = false
        }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        clockTimer?.invalidate()
        suspendedContentPop?.isEnabled = true
        suspendedContentPop = nil
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        // UIKit は透明なナビゲーションバーを安全領域から除く。常に端末の余白と
        // バーの高さを確保し、時計がカメラに隠れたり本文が上下に動いたりするのを防ぐ。
        guard let window = view.window, let bar = navigationController?.navigationBar else { return }
        clock.frame = CGRect(x: 0, y: window.safeAreaInsets.top, width: view.bounds.width, height: bar.bounds.height)
        // iPad のバーは安全領域の上端より下から始まる。高さだけを足すと、操作中に行頭が隠れる。
        textTop.constant = max(clock.frame.maxY, view.convert(bar.bounds, from: bar).maxY)
        bookmark.frame = CGRect(x: view.bounds.width - max(8, view.safeAreaInsets.right) - 44, y: clock.frame.midY - 22,
                                width: 44, height: 44)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        // 外観の切り替えで UIKit がバーの透明度を戻すことがある。
        if navigationController?.topViewController === self { updateNavigationBar() }
        reflow()
    }

    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if isViewLoaded { reflow() }
    }

    @objc private func load() {
        notice.text = "本文を読み込んでいます…"
        notice.isHidden = false
        retry.isHidden = true
        body.alpha = 0
        format = nil
        settled = nil
        illustrations = nil
        installed = nil
        refresh(0, 0)
        request = Task { [weak self, book] in
            do {
                let parts = try await book.load()
                guard !Task.isCancelled else { return }
                let store = parts.illustrations.isEmpty ? nil
                    : IllustrationStore(parts, files: IllustrationFiles(key: book.key))
                await store?.restore()
                guard let self, !Task.isCancelled else { return }
                content = parts
                use(store)
                reflow()
                locateAnnotations()
                let recent = UserDefaults.standard.stringArray(forKey: "history") ?? []
                UserDefaults.standard.set([book.id] + recent.filter { $0 != book.id }.prefix(99), forKey: "history")
            } catch {
                guard !Task.isCancelled else { return }
                self?.fail(error)
            }
        }
    }

    private func fail(_ error: Error) {
        cancelComparison()
        developer.isEnabled = false
        notice.isHidden = false
        showControls(true)
        retry.isHidden = false
        body.alpha = 0
        notice.text = (error as? URLError)?.code == .cannotParseResponse || !sections.isEmpty
            ? "この作品の本文形式を読み取れませんでした。"
            : "本文を開けませんでした。\n通信環境を確認して、もう一度お試しください。"
    }

    @objc private func openDeveloper() {
        guard comparison == nil, body.alpha == 1 else { return }
        let context = (vertical ? "縦書き" : "横書き") + (paged ? "・ページ送り" : "・連続スクロール")
        let menu = DeveloperMenu(metal: body.usesMetal, context: context, speedIndex: speed.index,
                                 canCompare: body.comparisonPath != nil, results: results)
        menu.select = { [weak self] in self?.body.setMetal($0) ?? false }
        menu.compare = { [weak self] in self?.compareRenderers($0) }
        let sheet = UINavigationController(rootViewController: menu)
        sheet.sheetPresentationController?.detents = [.large()]
        present(sheet, animated: true)
    }

    private func compareRenderers(_ rate: ComparisonSpeed) {
        guard comparison == nil, body.alpha == 1, view.window != nil,
              let path = body.comparisonPath else { return }
        results = []
        speed = rate
        let test = BookComparison(body: body, path: path, speed: speed)
        comparison = test
        footer.isUserInteractionEnabled = false
        navigationItem.rightBarButtonItems = [UIBarButtonItem(title: "中止", style: .plain,
            target: self, action: #selector(cancelComparison))]
        let status = label("", 14)
        navigationItem.titleView = status
        test.status = { name in status.text = name + " を計測中"; status.sizeToFit() }
        test.completion = { [weak self] values in
            guard let self else { return }
            self.comparison = nil
            self.footer.isUserInteractionEnabled = true
            self.navigationItem.titleView = nil
            self.navigationItem.rightBarButtonItems = self.normalItems
            self.results = values
            if !values.isEmpty { self.openDeveloper() }
        }
        test.start()
    }

    @objc private func cancelComparison() { comparison?.stop() }

    private func metalFailed() {
        comparison?.stop(restoreMetal: false)
        guard view.window != nil else { return }
        let alert = UIAlertController(title: "Metal を使用できません", message: "Core Graphics に戻しました。",
                                      preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "閉じる", style: .default))
        if let presented = presentedViewController {
            presented.dismiss(animated: true) { [weak self] in self?.present(alert, animated: true) }
        } else { present(alert, animated: true) }
    }

    @objc private func updateStyle() {
        values["writing-mode"] = mode.selectedSegmentIndex == 1 ? "horizontal-tb" : "vertical-rl"
        ReadingStyle.shared.save(values)
        reflow()
    }

    @objc private func showContents() {
        let controller = Contents(content.headings, current: body.currentHeading,
                                  page: content.headings.isEmpty ? .bookmarks : .headings) { [weak self] in self?.rows ?? [] }
        controller.choose = { [weak self] in self?.body.jump(toHeading: $0) }
        controller.open = { [weak self] item in
            guard let self, let range = places[item.id]?.parts.first else { return }
            body.jump(to: range, context: item.kind == .marker)
        }
        controller.edit = { [weak self] item, contents in
            self?.edit(item, isNew: false, from: contents) { [weak contents] in contents?.reload() }
        }
        controller.delete = { [weak self] item, contents in
            self?.delete(item, from: contents) { [weak contents] in contents?.reload() }
        }
        present(UINavigationController(rootViewController: controller), animated: true)
    }

    private func indexTask() -> Task<SearchIndex, Error> {
        let index = searchIndex ?? Task.detached(priority: .userInitiated) { [sections] in try SearchIndex(sections) }
        searchIndex = index
        return index
    }

    private func text() async throws -> SearchIndex { try await indexTask().value }

    // 保存した位置を今の本文に対応付ける。作品が更新されていると全文を探すので、背景で行う。
    private func locateAnnotations() {
        if store.damaged {
            let alert = UIAlertController(title: "一部のしおりとメモを読み込めませんでした",
                message: "元のデータは消さずに端末内へ残しています。", preferredStyle: .alert)
            alert.addAction(UIAlertAction(title: "閉じる", style: .default))
            present(alert, animated: true)
        }
        let items = store.items
        guard !items.isEmpty else { return }
        locating = Task { [weak self, revision = book.revision] in
            guard let index = try? await self?.text() else { return }
            let found = await Task.detached(priority: .userInitiated) {
                items.compactMap { item -> (String, Place)? in
                    guard let range = index.locate(item.anchor, revision: revision) else { return nil }
                    return (item.id, Place(start: range.lowerBound,
                                           parts: index.parts(of: range, images: item.anchor.images ?? 0)))
                }
            }.value
            guard let self, !Task.isCancelled else { return }
            // 探している間に付けたものは、付けたときの位置を使う。
            places.merge(found) { current, _ in current }
            showAnnotations()
        }
    }

    private func showAnnotations() {
        body.markers = store.items.filter { $0.kind == .marker }
            .sorted { (places[$0.id]?.start ?? 0) < (places[$1.id]?.start ?? 0) }
            .flatMap { item in
                (places[item.id]?.parts ?? []).map { .init(id: item.id, range: $0, hasNote: !item.note.isEmpty) }
            }
        updateBookmark()
    }

    private var rows: [AnnotationRow] {
        store.items.sorted {
            (places[$0.id] == nil ? 1 : 0, places[$0.id]?.start ?? $0.anchor.start)
                < (places[$1.id] == nil ? 1 : 0, places[$1.id]?.start ?? $1.anchor.start)
        }.map { item in
            let place = places[item.id]
            let progress = Double(item.anchor.start) * 100 / Double(max(1, item.anchor.total))
            let percent = "\(Int(min(100, max(0, progress)).rounded()))%"
            let heading = place?.parts.first.flatMap { content.headings.caption(at: $0) }
            let caption = place == nil ? "作品が更新され、元の箇所が見つかりません（\(percent) 付近）"
                : [heading, percent].compactMap { $0 }.joined(separator: "　")
            return AnnotationRow(item: item, caption: caption, isMissing: place == nil)
        }
    }

    private var visibleBookmarks: Set<String> {
        Set(store.items.filter { item in
            item.kind == .bookmark && places[item.id]?.parts.first.map(body.showsStart) == true
        }.map(\.id))
    }

    private func updateBookmark() {
        let active = !visibleBookmarks.isEmpty
        guard bookmark.isSelected != active || bookmark.currentImage == nil else { return }
        bookmark.isSelected = active
        bookmark.setImage(UIImage(systemName: active ? "bookmark.fill" : "bookmark"), for: .normal)
        bookmark.tintColor = active ? accent : .secondaryLabel
        bookmark.accessibilityLabel = active ? "しおりを外す" : "しおりを付ける"
    }

    @objc private func toggleBookmark() {
        let visible = visibleBookmarks
        guard visible.isEmpty else {
            do { try store.delete(visible) } catch { showSaveFailure() }
            showAnnotations()
            return
        }
        guard let position = body.position else { return }
        Task { [weak self] in
            // 待つ間にページが動いたら、別のページには付けない。
            guard let index = try? await self?.text(), let self, body.position == position,
                  let lead = self.lead(of: position, in: index) else { return }
            add(.bookmark, lead.range, images: lead.images, in: index)
        }
    }

    private func add(_ kind: Annotation.Kind, _ range: Range<Int>, images: Int = 0, in index: SearchIndex) {
        let item = Annotation(kind: kind, anchor: index.anchor(for: range, revision: book.revision, images: images))
        do { try store.save(item) } catch { showSaveFailure(); return }
        places[item.id] = Place(start: range.lowerBound, parts: index.parts(of: range, images: images))
        showAnnotations()
    }

    private func mark(withNote: Bool) {
        let parts = body.selectedRanges
        body.clearSelection()
        Task { [weak self] in
            guard let index = try? await self?.text(), let self, let range = index.characters(in: parts) else { return }
            let place = Place(start: range.lowerBound, parts: index.ranges(of: range))
            // 同じ範囲に重ねて付けず、付いているマーカーのメモを開く。
            let existing = store.items.first { $0.kind == .marker && places[$0.id]?.parts == place.parts }
            if withNote {
                let item = existing ?? Annotation(kind: .marker, anchor: index.anchor(for: range, revision: book.revision))
                edit(item, isNew: existing == nil, at: place, from: self)
            } else if existing == nil { add(.marker, range, in: index) }
        }
    }

    private func edit(_ item: Annotation, isNew: Bool, at place: Place? = nil, from presenter: UIViewController,
                      done: @escaping () -> Void = {}) {
        let editor = NoteEditor(item, isNew: isNew, save: { [weak self] next in
            guard let self else { return }
            try store.save(next)
            if let place { places[next.id] = place }
            showAnnotations()
            done()
        }, delete: { [weak self] editor in
            self?.delete(item, from: editor) { [weak editor] in editor?.dismiss(animated: true, completion: done) }
        })
        let sheet = UINavigationController(rootViewController: editor)
        sheet.sheetPresentationController?.detents = [.medium(), .large()]
        presenter.present(sheet, animated: true)
    }

    private func delete(_ item: Annotation, from presenter: UIViewController, done: @escaping () -> Void) {
        let remove = { [weak self, weak presenter] in
            guard let self else { return }
            do { try store.delete([item.id]) } catch { presenter?.showSaveFailure(); return }
            places[item.id] = nil
            showAnnotations()
            done()
        }
        guard !item.note.isEmpty else { remove(); return }
        let alert = UIAlertController(title: "メモも削除しますか？", message: "削除したメモは元に戻せません。", preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "キャンセル", style: .cancel))
        alert.addAction(UIAlertAction(title: "削除", style: .destructive) { _ in remove() })
        presenter.present(alert, animated: true)
    }

    @objc private func openSearch() {
        let index = indexTask()
        let controller = SearchController(index: index, headings: content.headings, results: searchResults,
                                          current: finding?.index) { [weak self] results, index in
            self?.searchResults = results
            self?.showMatch(index)
        }
        present(UINavigationController(rootViewController: controller), animated: true)
    }

    private func showMatch(_ index: Int) {
        guard searchResults.matches.indices.contains(index) else { return }
        // 結果を続けて見ても、最初に検索を始めたときの位置に戻れるようにする。
        if finding == nil {
            guard let text = searchResults.index, let position = body.position,
                  let lead = self.lead(of: position, in: text),
                  let origin = text.parts(of: lead.range, images: lead.images).first else { return }
            finding = Finding(index: index, origin: origin, stop: body.currentStop, pages: pages,
                              shapes: installed?.shapes)
        }
        finding?.index = index
        let range = searchResults.matches[index].range
        body.found = range
        body.jump(to: range)
        searchBar.show(index, of: searchResults.matches.count)
        showControls(false)
        UIAccessibility.post(notification: .screenChanged, argument: searchBar)
    }

    private func lead(of position: PinePosition, in index: SearchIndex) -> (range: Range<Int>, images: Int)? {
        guard let section = Int(position.chapter), sections.indices.contains(section) else { return nil }
        return index.lead(section: section, offset: position.offset)
    }

    private func step(_ delta: Int) {
        guard let finding else { return }
        showMatch(finding.index + delta)
    }

    private func returnFromSearch() {
        guard let finding else { return }
        endSearch()
        // 書式が同じなら表示位置まで戻し、変わっていれば同じ本文を含むページを開く。ページ送りでは
        // 原文位置も渡し、見開きの後のページで読んでいたことを引き継ぐ。
        let unchanged = finding.pages == pages && finding.shapes == installed?.shapes
        if unchanged { body.jump(finding.stop) }
        if paged || !unchanged { body.jump(to: finding.origin, context: false) }
        if !unchanged {
            // 文字の大きさを元に戻したときに、検索前と同じページへ戻れるようにする。
            let origin = PinePosition(chapter: String(finding.origin.section), offset: finding.origin.start)
            settled = body.position.map { (origin, $0) }
        }
    }

    private func endSearch() {
        finding = nil
        body.found = nil
        showControls(!toolbar.isHidden)
    }

    @objc private func editStyle() {
        let editor = StyleEditor(current: values, paged: paged, spread: spread) { [weak self] draft, turnPages, twoPages, taps in
            guard let self else { return }
            values = draft
            paged = turnPages
            spread = twoPages
            pageTaps = taps
            body.effect = PageEffect.load()
            if body.effect == .curl { PageCurl.prepare() }
            taps.save()
            UserDefaults.standard.set(!paged, forKey: "continuous")
            UserDefaults.standard.set(!spread, forKey: "singlePage")
            ReadingStyle.shared.save(draft)
            mode.selectedSegmentIndex = vertical ? 0 : 1
            reflow()
        }
        present(editor, animated: true)
    }

    private func reflow() {
        let size = body.bounds.size
        guard !sections.isEmpty, size.width > 0, size.height > 0 else { return }
        // 本文の上下の余白を除く前の、アプリに割り当てられた広さで決める。
        let twoPages = paged && spread && BookViewport.Format.fitsSpread(view.bounds.size)
        let margin = (twoPages ? 32 : sideInset) + max(view.safeAreaInsets.left, view.safeAreaInsets.right)
        guard size.width > 2 * margin else { return }
        var next = BookViewport.Format(size: size, vertical: vertical, paged: paged, style: PineTextStyle(), sideInset: margin)
        if twoPages {
            next.columns = 2
            next.gutter = 64
        }
        let extent = Double(paged ? next.extent : vertical ? size.width - 2 * margin : size.height)
        var style = ReadingStyle.shared.style(values, extent: extent, traits: traitCollection)
        if traitCollection.userInterfaceStyle == .dark { style.colorRGBA = 0xe2e4e7ff }
        style.pageExtent = paged ? extent : nil
        next.style = style
        next.fontSize = ReadingStyle.shared.fontSize(values, traits: traitCollection)
        guard format != next else { return }
        cancelComparison()
        results = []
        developer.isEnabled = false
        format = next
        let anchor = readingAnchor ?? content.restore(PinePosition.load(forKey: book.key))
        // 見つけた箇所を表示中に書式を変えたときは、改ページの位置が動いても続けて見えるようにする。
        let found = body.showsFound ? body.found : nil
        body.alpha = 0
        notice.text = "本文を組んでいます…"
        notice.isHidden = false
        slider.semanticContentAttribute = vertical ? .forceRightToLeft : .forceLeftToRight
        refresh(0, 0)
        layoutTask?.cancel()
        let shapes = illustrations?.shapes ?? IllustrationShapes()
        let measure = Task.detached(priority: .userInitiated) { [content] in
            let text = IllustratedText(content, format: next, shapes: shapes)
            return (text, try next.measure(text.sections, widths: text.widths))
        }
        layoutTask = Task { [weak self] in
            do {
                let (text, layout) = try await withTaskCancellationHandler(operation: { try await measure.value },
                                                                   onCancel: { measure.cancel() })
                guard let self, !Task.isCancelled else { return }
                try install(text, layout, shapes, at: anchor)
                if let found { body.jump(to: found) }
                body.alpha = 1
                developer.isEnabled = true
                notice.isHidden = true
                // 区間番号は、位置をまだ持たない作品の冒頭でも決まる。
                illustrations?.load(near: Int(anchor?.chapter ?? "") ?? 0)
                fitIllustrations()
            } catch {
                guard !Task.isCancelled else { return }
                self?.fail(error)
            }
        }
    }

    private func refresh(_ page: Int, _ count: Int) {
        contentsButton.isEnabled = count > 0
        bookmark.isEnabled = count > 0
        updateBookmark()
        searchButton.isEnabled = count > 0
        let current = count > 0 ? body.currentHeading : nil
        if count > 0, displayedHeading != current {
            displayedHeading = current
            updateChapter()
        }
        total = count
        slider.isEnabled = count > 1
        guard !slider.isTracking else { return }
        slider.maximumValue = Float(max(1, count - 1))
        slider.value = Float(page)
        showPosition(page)
    }

    private func showPosition(_ page: Int) {
        let text: String
        if paged {
            let pages = body.pages(at: page)
            let numbers = pages.count > 1 ? "\(pages.lowerBound + 1)–\(pages.upperBound)" : "\(pages.lowerBound + 1)"
            text = "\(numbers) / \(body.pageCount)"
        } else {
            text = "\(Int((Double(page) * 100 / Double(max(1, total - 1))).rounded()))%"
        }
        let title = total > 0 ? text : ""
        if progress.currentTitle != title {
            UIView.performWithoutAnimation {
                progress.setTitle(title, for: .normal)
                progress.layoutIfNeeded()
            }
        }
        if slider.accessibilityValue != text { slider.accessibilityValue = text }
    }

    private func updateChapter() {
        let chapter = displayedHeading.map { content.headings.caption(at: $0) }
        if #available(iOS 26, *) {
            navigationItem.subtitle = chapter ?? book.author
        } else {
            title = chapter ?? book.title
        }
    }

    private func updateNavigationBar() {
        // 戻るボタンを外すと左端スワイプも無効になるため、バーの配置と操作の仕組みは残す。
        let opacity: CGFloat = toolbar.isHidden ? 0 : 1
        if let bar = navigationController?.navigationBar, bar.alpha != opacity { bar.alpha = opacity }
    }

    private func showControls(_ show: Bool) {
        toolbar.isHidden = !show
        searchBar.isHidden = show || finding == nil
        clock.isHidden = show
        bookmark.isHidden = show
        updateIllustrationRetry()
        if viewIfLoaded?.window != nil { updateNavigationBar() }
        updateClock()
    }

    @objc private func toggleControls() {
        showControls(toolbar.isHidden)
    }

    @objc private func preview() {
        showPosition(Int(slider.value.rounded()))
        if slider.isTracking { body.scrub(Int(slider.value.rounded()), finished: false) }
        else { seek() }
    }
    @objc private func seek() { body.scrub(Int(slider.value.rounded()), finished: true) }
    @objc private func cancelSeek() { body.cancelScrub(); refresh(body.currentStop, total) }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        // 選択を閉じるタップでページも進むのを防ぐ。
        !body.hasSelection
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer,
                           shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        // UIKit は未選択時にも本文の単タップを認識する。
        guard let tap = other as? UITapGestureRecognizer else { return false }
        return tap.numberOfTapsRequired == 1
    }

    @objc private func tap(_ gesture: UITapGestureRecognizer) {
        // マーカーの上はページ送りより優先し、付けたメモを本文から直接開けるようにする。
        if let id = body.marker(at: gesture.location(in: body)), let item = store.items.first(where: { $0.id == id }) {
            edit(item, isNew: false, from: self)
            return
        }
        if body.canRetryIllustration(at: gesture.location(in: body)) {
            retryLoadingIllustrations()
            return
        }
        let x = (gesture.location(in: body).x - body.bounds.minX) / body.bounds.width
        if paged, let delta = pageTaps.step(at: x, vertical: vertical) {
            body.turn(delta)
        } else {
            toggleControls()
        }
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        navigationController?.navigationBar.alpha = 1
        cancelComparison()
        body.cancelEffects()
        savePosition()
    }
    deinit { clockTimer?.invalidate(); request?.cancel(); layoutTask?.cancel(); searchIndex?.cancel(); locating?.cancel() }

    @objc private func savePosition() {
        if let position = body.position { try? content.bookmark(position).save(forKey: book.key) }
    }

    // ページの先頭に揃えるたびに少しずつ前へ戻らないよう、読み進めていなければ最初に開いた位置を使い続ける。
    private var readingAnchor: PinePosition? {
        let shown = body.position
        return settled.flatMap { $0.shown == shown ? $0.anchor : nil } ?? shown
    }

    private func install(_ text: IllustratedText, _ layout: BookLayout, _ shapes: IllustrationShapes,
                         at anchor: PinePosition?) throws {
        guard let format else { return }
        let plates = illustrations.map { store in
            IllustrationPlates(text.items, store: store,
                               colors: .init(text: format.style.colorRGBA ?? 0x000000ff, traits: traitCollection),
                               scale: traitCollection.displayScale)
        }
        try body.install(text.sections, format: format, layout: layout, at: anchor, headings: content.headings,
                         plates: plates)
        installed = (text, layout, shapes)
        settled = anchor.flatMap { anchor in body.position.map { (anchor, $0) } }
    }

    private func use(_ store: IllustrationStore?) {
        illustrations = store
        store?.onChange = { [weak self] in
            self?.body.redrawIllustrations()
            self?.updateIllustrationRetry()
        }
        store?.onSettled = { [weak self] in self?.fitIllustrations() }
        updateIllustrationRetry()
    }

    /// 大きさが分かった画像に合わせて組み直す。測り終えるまで今の本文を読み続けられるようにする。
    private func fitIllustrations() {
        guard body.alpha == 1, let format, let installed, let shapes = illustrations?.shapes,
              shapes != installed.shapes else { return }
        let measure = Task.detached(priority: .utility) { [content] in
            let text = IllustratedText(content, format: format, shapes: shapes)
            return (text, try format.measure(text.sections, widths: text.widths,
                                             previous: (installed.text.sections, installed.layout)))
        }
        layoutTask?.cancel()
        layoutTask = Task { [weak self] in
            do {
                let (text, layout) = try await withTaskCancellationHandler(operation: { try await measure.value },
                                                                           onCancel: { measure.cancel() })
                while let self, isAdjusting { try await Task.sleep(nanoseconds: 250_000_000) }
                guard let self, !Task.isCancelled else { return }
                let found = body.showsFound ? body.found : nil
                do { try install(text, layout, shapes, at: readingAnchor) } catch { return fail(error) }
                if let found, !body.showsFound { body.jump(to: found) }
                fitIllustrations()
            } catch {
                // 測り直せなくても、表示中の本文は仮の枠のまま読める。
            }
        }
    }

    private var isAdjusting: Bool { body.isBusy || slider.isTracking || comparison != nil }

    private func addIllustrationRetry() {
        var config = UIButton.Configuration.filled()
        config.baseBackgroundColor = .secondarySystemBackground
        config.baseForegroundColor = .label
        config.cornerStyle = .capsule
        config.image = UIImage(systemName: "arrow.clockwise",
                               withConfiguration: UIImage.SymbolConfiguration(pointSize: 13, weight: .medium))
        config.imagePadding = 6
        retryIllustrations.configuration = config
        retryIllustrations.accessibilityIdentifier = "retryIllustrations"
        retryIllustrations.addTarget(self, action: #selector(retryLoadingIllustrations), for: .touchUpInside)
        retryIllustrations.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(retryIllustrations)
        NSLayoutConstraint.activate([
            retryIllustrations.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            retryIllustrations.bottomAnchor.constraint(equalTo: footer.topAnchor, constant: -8),
            retryIllustrations.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
            retryIllustrations.widthAnchor.constraint(lessThanOrEqualTo: view.widthAnchor, constant: -2 * sideInset),
        ])
        updateIllustrationRetry()
    }

    // 文中に代替テキストを置いた画像はタップする枠がない。操作ボタンと一緒に、まとめて再試行するボタンを出す。
    private func updateIllustrationRetry() {
        let count = illustrations?.failures ?? 0
        retryIllustrations.isHidden = toolbar.isHidden || count == 0 || body.alpha == 0
        retryIllustrations.configuration?.title = "取得できない画像 \(count)点を再試行"
    }

    @objc private func retryLoadingIllustrations() {
        illustrations?.load(near: Int(body.position?.chapter ?? "") ?? 0)
    }
}
