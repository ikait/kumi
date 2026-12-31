import UIKit

/// 注の画面を開き、注への移動と参照元への復帰を受け持つ。
final class KumiNoteNavigator {
    /// 注へ移動する前の場所。同じ書式と寸法で戻るときは、スクロール量までそのまま復元する。
    private struct Origin {
        let chapter: String?
        let source: String
        let reading: UInt32
        let reference: UInt32
        let scroll: CGPoint
        let size: CGSize
        let style: KumiTextStyle
        weak var images: KumiNativeImageProvider?
    }

    private unowned let view: KumiTextView
    private var origins = [Origin]()
    private weak var screen: KumiNoteScreen?
    private var returnBar: UIStackView?
    private(set) var document: KumiDocument?

    init(_ view: KumiTextView) { self.view = view }

    var canReturn: Bool { !origins.isEmpty }

    /// 本文を差し替える間だけ戻り先を残す。別の文書を表示したときは残さない。
    func keepingOrigins(_ body: () throws -> Void) rethrows {
        let kept = origins
        try body()
        origins = kept
        updateReturnBar()
    }

    func reset() {
        origins = []
        updateReturnBar()
        // 表示中の本文が替わると、画面の参照元も戻り先も意味を失う。
        let open = screen
        screen = nil
        open?.dismiss(animated: false)
    }

    /// 章の識別子はファイルの場所なので、別の本でも一覧が一致し得る。文書そのものが同じときだけ戻り先を残す。
    func use(_ document: KumiDocument?) {
        if document?.identity !== self.document?.identity {
            origins = []
            updateReturnBar()
        }
        self.document = document
    }

    /// 画像の番号は章ごとに付くため、別の章の注に表示中の章の画像を渡すと、違う画像が表示される。
    func images(for chapter: String?) -> KumiNativeImageProvider? {
        guard let chapter, chapter != view.chapterID else { return view.renderer.imageProvider }
        if let images = document?.images {
            // 差し替えた本文の画像番号は、元の章の画像と対応しない。
            guard view.shownBook?.book.source(of: chapter) == nil else { return nil }
            return try? images(chapter)
        }
        return view.noteImageProvider?(chapter)
    }

    func finder(from chapter: String?, source: String) -> NoteFinder {
        guard let chapter, let document, document.format == .xhtml, document.chapters.contains(chapter) else {
            var finder = NoteFinder(source: source)
            finder.current = chapter
            return finder
        }
        let book = view.shownBook?.book
        // 表示中の章は、差し替えや先読みで文書の読み込み結果と違うことがある。
        return NoteFinder(chapters: document.chapters, current: chapter) {
            $0 == chapter ? source : book?.source(of: $0) ?? (try? document.source(for: $0))
        }
    }

    func open(_ action: KumiNativeAction) -> Bool {
        guard view.opensNotes, screen == nil else { return false }
        switch finder(from: view.chapterID, source: view.text).resolve(action.kind, at: action.sourceStart) {
        case .note(let note)?:
            return present(note, reference: action.sourceStart)
        case .back?:
            return returnToReference()
        case nil:
            return false
        }
    }

    private func present(_ note: KumiNote, reference: UInt32) -> Bool {
        var responder: UIResponder? = view
        while let current = responder, !(current is UIViewController) { responder = current.next }
        guard let host = responder as? UIViewController, host.presentedViewController == nil else { return false }
        view.clearSelection()
        let next = KumiNoteScreen(note, for: view)
        let source = view.renderer.nativeAccessibilityItems.first { $0.action != nil && $0.sourceStart == reference }
        let viewport = view.renderer.visibleViewportRect
        let anchor = source.map {
            CGRect(x: CGFloat($0.x) - viewport.minX, y: CGFloat($0.y) - viewport.minY,
                   width: CGFloat($0.width), height: CGFloat($0.height))
        }
        next.popoverPresentationController?.sourceView = view
        next.popoverPresentationController?.sourceRect = anchor?.intersection(view.bounds) ?? view.bounds
        let origin = Origin(chapter: view.chapterID, source: view.text,
                            reading: view.renderer.readingAnchor()?.start ?? 0, reference: reference,
                            scroll: view.scrollView.contentOffset, size: view.bounds.size, style: view.appliedStyle,
                            images: view.renderer.imageProvider)
        next.onClose = { [weak self] destination in
            guard let self, self.screen != nil else { return }
            self.screen = nil
            if let destination { self.move(to: destination, from: origin) } else { self.focus(at: reference) }
        }
        screen = next
        host.present(next, animated: true)
        return true
    }

    private func move(to note: KumiNote, from origin: Origin) {
        // 注の間を行き来しても、同じ参照元を重ねて覚えない。
        if let known = origins.firstIndex(where: { $0.chapter == origin.chapter && $0.reference == origin.reference }) {
            origins.removeSubrange(known...)
        }
        origins.append(origin)
        guard show(note.chapter, source: note.source, at: note.offset, images: images(for: note.chapter)) else {
            _ = origins.popLast()
            updateReturnBar()
            focus(at: origin.reference)
            return
        }
        updateReturnBar()
        focus(at: note.offset)
    }

    @discardableResult
    func returnToReference() -> Bool {
        guard let origin = origins.popLast() else { return false }
        let inBook = view.shownBook != nil
        guard show(origin.chapter, source: origin.source, at: inBook ? origin.reference : origin.reading,
                   images: origin.images) else {
            origins.append(origin)
            return false
        }
        if !inBook, view.chapterID == origin.chapter, view.text == origin.source,
           view.bounds.size == origin.size, view.appliedStyle == origin.style {
            view.scrollView.contentOffset = origin.scroll
        }
        updateReturnBar()
        focus(at: origin.reference)
        return true
    }

    private func show(_ chapter: String?, source: String, at offset: UInt32, images: KumiNativeImageProvider?) -> Bool {
        let position = chapter.map { KumiPosition(chapter: $0, offset: offset) }
        if let position, view.onNoteMove?(position) == true { return true }
        let shown = view.chapterID
        guard display(chapter, source: source, at: position, offset: offset) else { return false }
        // 移動をアプリが行うときは、画像もアプリが替える。文書が画像を持つときは、本文と一緒に替わっている。
        if chapter != shown, document?.images == nil { view.renderer.imageProvider = images }
        return true
    }

    private func display(_ chapter: String?, source: String, at position: KumiPosition?, offset: UInt32) -> Bool {
        if let position, let book = view.shownBook?.book, let page = book.pageNumber(at: position) {
            return (try? view.show(book, page: page)) != nil
        }
        if chapter == view.chapterID, source == view.text {
            view.scroll(to: offset)
            return true
        }
        guard let position else { return false }
        return (try? view.show(source, format: .xhtml, at: position, in: document)) != nil
    }

    private func focus(at offset: UInt32) {
        // 閉じる動作と表示範囲の更新が済んでから探さないと、作り直す前の要素に焦点が移る。
        DispatchQueue.main.async { [weak view] in
            guard let view else { return }
            view.layoutIfNeeded()
            view.renderer.focusAccessibility(at: offset)
        }
    }

    private func updateReturnBar() {
        guard canReturn, view.presentsNotes else {
            returnBar?.removeFromSuperview()
            returnBar = nil
            return
        }
        guard returnBar == nil else { return }
        func button(_ title: String?, _ image: String, label: String, _ action: @escaping () -> Void) -> UIButton {
            var look = UIButton.Configuration.plain()
            look.title = title
            look.image = UIImage(systemName: image)
            look.imagePadding = 6
            let button = UIButton(configuration: look, primaryAction: UIAction { _ in action() })
            button.accessibilityLabel = label
            button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
            button.widthAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
            return button
        }
        let bar = UIStackView(arrangedSubviews: [
            button("元の位置へ戻る", "arrow.uturn.backward", label: "元の位置へ戻る") { [weak self] in self?.returnToReference() },
            button(nil, "xmark", label: "戻るボタンを消す") { [weak self] in
                self?.origins = []
                self?.updateReturnBar()
            },
        ])
        bar.backgroundColor = .secondarySystemBackground
        bar.layer.cornerRadius = 22
        bar.layer.borderWidth = 1
        bar.layer.borderColor = UIColor.separator.cgColor
        bar.clipsToBounds = true
        bar.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(bar)
        NSLayoutConstraint.activate([
            bar.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            bar.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -8),
            bar.widthAnchor.constraint(lessThanOrEqualTo: view.widthAnchor),
        ])
        returnBar = bar
    }
}

/// 注を読む小さな画面。注の中の参照は同じ画面で開き、前の注へ戻れる。
final class KumiNoteScreen: UINavigationController, UIPopoverPresentationControllerDelegate {
    /// 閉じた後に一度だけ呼ぶ。注へ移動するときはその注を渡す。
    var onClose: ((KumiNote?) -> Void)?
    private weak var reader: KumiTextView?

    init(_ note: KumiNote, for reader: KumiTextView) {
        self.reader = reader
        super.init(nibName: nil, bundle: nil)
        let paper = Self.paper(behind: reader)
        view.backgroundColor = paper
        var white: CGFloat = 1
        paper.getWhite(&white, alpha: nil)
        // 本文の文字色は文書が決めるので、背景は本文と同じ色にし、操作部品の明暗をそれに合わせる。
        overrideUserInterfaceStyle = white < 0.5 ? .dark : .light
        viewControllers = [page(note)]
        isToolbarHidden = false
        modalPresentationStyle = .popover
        preferredContentSize = CGSize(width: 380, height: 360)
        popoverPresentationController?.delegate = self
        if let sheet = popoverPresentationController?.adaptiveSheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
            // 長い注を送る操作で画面が広がり、参照元が隠れるのを防ぐ。
            sheet.prefersScrollingExpandsWhenScrolledToEdge = false
        }
    }

    required init?(coder: NSCoder) { fatalError() }

    private static func paper(behind reader: KumiTextView) -> UIColor {
        var view: UIView? = reader.renderer
        while let current = view {
            if let color = current.backgroundColor?.resolvedColor(with: current.traitCollection),
               color.cgColor.alpha == 1 { return color }
            view = current.superview
        }
        return .white
    }

    private func page(_ note: KumiNote) -> KumiNotePage {
        let page = KumiNotePage(note)
        page.navigationItem.rightBarButtonItem = UIBarButtonItem(
            title: "閉じる", primaryAction: UIAction { [weak self] _ in self?.close() })
        page.toolbarItems = [
            .flexibleSpace(),
            UIBarButtonItem(title: "注へ移動", primaryAction: UIAction { [weak self] _ in self?.close(movingTo: note) }),
            .flexibleSpace(),
        ]
        if let reader {
            page.body.style = reader.style
            page.images = reader.notes.images(for: note.chapter)
            page.body.renderer.onAction = reader.renderer.onAction
        }
        page.body.renderer.onUnhandledAction = { [weak self] in self?.follow($0, in: note) ?? false }
        return page
    }

    private func follow(_ action: KumiNativeAction, in note: KumiNote) -> Bool {
        guard let finder = reader?.notes.finder(from: note.chapter, source: note.source) else { return false }
        switch finder.resolve(action.kind, at: action.sourceStart) {
        case .note(let next)?:
            // 互いに参照する注をたどっても、開いた画面が積み重なり続けないようにする。
            if let opened = viewControllers.first(where: {
                ($0 as? KumiNotePage).map { $0.note.chapter == next.chapter && $0.note.offset == next.offset } ?? false
            }) {
                popToViewController(opened, animated: true)
            } else {
                pushViewController(page(next), animated: true)
            }
            return true
        case .back?:
            if viewControllers.count > 1 { popViewController(animated: true) } else { close() }
            return true
        case nil:
            return false
        }
    }

    func close(movingTo note: KumiNote? = nil) {
        dismiss(animated: true) { self.finish(note) }
    }

    private func finish(_ note: KumiNote?) {
        let done = onClose
        onClose = nil
        done?(note)
    }

    override func accessibilityPerformEscape() -> Bool {
        close()
        return true
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) { finish(nil) }
}

final class KumiNotePage: UIViewController {
    let note: KumiNote
    let body = KumiTextView()
    /// renderer は弱い参照しか持たないため、画面を開いている間はここで保持する。
    var images: KumiNativeImageProvider? {
        didSet { body.renderer.imageProvider = images }
    }
    private var shownSize = CGSize.zero

    init(_ note: KumiNote) {
        self.note = note
        super.init(nibName: nil, bundle: nil)
        title = "注"
    }

    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        body.renderer.backgroundColor = .clear
        body.renderer.isOpaque = false
        body.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(body)
        let area = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            body.topAnchor.constraint(equalTo: area.topAnchor, constant: 12),
            body.bottomAnchor.constraint(equalTo: area.bottomAnchor, constant: -12),
            body.leadingAnchor.constraint(equalTo: area.leadingAnchor, constant: 24),
            body.trailingAnchor.constraint(equalTo: area.trailingAnchor, constant: -24),
        ])
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        view.layoutIfNeeded()
        // 縦書きは右端から読むため、寸法が決まるたびに先頭へ合わせる。
        guard body.bounds.size != shownSize, body.bounds.width > 0, body.bounds.height > 0 else { return }
        shownSize = body.bounds.size
        try? body.show(note)
    }
}
