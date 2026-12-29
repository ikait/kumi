import UIKit

/// 読み取り専用。入力やスクロールを画面内のほかのビューが担当する場合に使う。
public final class PineLabel: UIView {
    public let renderer = PineNativeTextView()
    public private(set) var sourceFormat: PineNativeSourceFormat = .plainText
    private var source = ""
    private var input: (String, PineNativeSourceFormat) = ("", .plainText)
    public var style = PineTextStyle() {
        didSet {
            if oldValue != style { try? setSource(source, format: sourceFormat) }
        }
    }
    /// 0 なら全文を表示。縦書きでは列数。
    public var numberOfLines = 0 {
        didSet { if oldValue != numberOfLines { try? setSource(source, format: sourceFormat) } }
    }
    public var truncatesTail = true {
        didSet { if oldValue != truncatesTail { try? setSource(source, format: sourceFormat) } }
    }
    private(set) var vertical = false
    private var appliedStyle = PineTextStyle()
    public var preferredMaxLayoutHeight: CGFloat = 0 {
        didSet { invalidateIntrinsicContentSize() }
    }
    private var measured: (width: CGFloat, height: CGFloat)?
    public private(set) var renderingError: Error?

    public var text: String {
        get { source }
        set { try? setSource(newValue, format: .plainText) }
    }

    /// 制約が確定する前に複数行の高さを決めたいときに指定する。
    public var preferredMaxLayoutWidth: CGFloat = 0 {
        didSet { invalidateIntrinsicContentSize() }
    }

    public override init(frame: CGRect) {
        super.init(frame: frame)
        configure()
    }

    public required init?(coder: NSCoder) {
        super.init(coder: coder)
        configure()
    }

    private func configure() {
        clipsToBounds = true
        renderer.sizesByWidth = true
        addSubview(renderer)
    }

    public override func traitCollectionDidChange(_ previous: UITraitCollection?) {
        super.traitCollectionDidChange(previous)
        if style.resolvingSystemTextSize(for: traitCollection) != appliedStyle {
            try? setSource(source, format: sourceFormat)
        }
    }

    public func setXhtml(_ source: String) throws {
        try setSource(source, format: .xhtml)
    }

    public func setSource(_ source: String, format: PineNativeSourceFormat) throws {
        let style = style.resolvingSystemTextSize(for: traitCollection)
        appliedStyle = style
        self.source = source
        sourceFormat = format
        measured = nil
        renderingError = nil
        defer {
            invalidateIntrinsicContentSize()
            setNeedsLayout()
        }
        do {
            input = style.input(source, format, lines: numberOfLines, ellipsis: truncatesTail)
            vertical = style.writingMode == .verticalRL
            if style.writingMode == nil, !source.isEmpty, format == .xhtml || style.styleSheet != nil {
                let query = style.input(source, format, probe: true)
                let probe = PineNativeRendererSample()
                defer { probe.freeLayout() }
                try probe.layoutSource(query.0, format: query.1, viewportWidth: 128, viewportHeight: 128)
                probe.visitSelectionRuns { _, _, _, _, mode in self.vertical = mode }
            }
            renderer.sizesByWidth = !vertical && format != .xhtml && style.styleSheet == nil
            try renderer.setSource(input.0, format: input.1)
        } catch {
            renderingError = error
            throw error
        }
    }

    /// 横書きの計測。表示用のレイアウトやリンクの操作状態を変更しない。
    public func height(forWidth width: CGFloat) throws -> CGFloat {
        guard !source.isEmpty, width.isFinite, width > 0, Float(width).isFinite else { return 0 }
        guard !vertical else { return 0 }
        if let measured, measured.width == width { return measured.height }
        if let height = renderer.laidOutHeight(input.0, format: input.1, width: width) {
            measured = (width, height)
            return height
        }
        let probe = PineNativeRendererSample()
        defer { probe.freeLayout() }
        try probe.layoutSource(input.0, format: input.1, viewportWidth: Float(width), viewportHeight: Float(width))
        let height = CGFloat(ceil(probe.contentHeight))
        measured = (width, height)
        return height
    }

    public func width(forHeight height: CGFloat) throws -> CGFloat {
        guard vertical, !source.isEmpty, height > 0, Float(height).isFinite else { return 0 }
        if let measured, measured.height == height, vertical { return measured.width }
        let probe = PineNativeRendererSample()
        defer { probe.freeLayout() }
        try probe.layoutSource(input.0, format: input.1, viewportWidth: Float(height), viewportHeight: Float(height))
        let width = ceil(CGFloat(probe.contentWidth))
        if vertical { measured = (width, height) }
        return width
    }

    public override func sizeThatFits(_ size: CGSize) -> CGSize {
        if vertical {
            let height = size.height > 0 && Float(size.height).isFinite ? size.height : preferredMaxLayoutHeight
            do { return CGSize(width: try width(forHeight: height), height: height) }
            catch { renderingError = error; return .zero }
        }
        let width = size.width > 0 && Float(size.width).isFinite ? size.width : preferredMaxLayoutWidth
        guard width.isFinite, width > 0 else { return .zero }
        do {
            return CGSize(width: width, height: try height(forWidth: width))
        } catch {
            renderingError = error
            return .zero
        }
    }

    public override var intrinsicContentSize: CGSize {
        if vertical {
            let height = bounds.height > 0 ? bounds.height : preferredMaxLayoutHeight
            let width = height > 0 ? sizeThatFits(CGSize(width: 0, height: height)).width :
                (source.isEmpty ? 0 : UIView.noIntrinsicMetric)
            return CGSize(width: width, height: UIView.noIntrinsicMetric)
        }
        let width = bounds.width > 0 ? bounds.width : preferredMaxLayoutWidth
        let height = width > 0 ? sizeThatFits(CGSize(width: width, height: 0)).height :
            (source.isEmpty ? 0 : UIView.noIntrinsicMetric)
        return CGSize(width: UIView.noIntrinsicMetric, height: height)
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        if vertical ? renderer.bounds.height != bounds.height : renderer.bounds.width != bounds.width { invalidateIntrinsicContentSize() }
        renderer.frame = bounds
    }
}

/// 縦書き・横書きの読み取り専用ビュー。描画面の大きさを表示領域に制限する。
public final class PineTextView: UIView {
    private lazy var selection = PineSelection(self)
    public var isSelectable = true {
        didSet {
            if !isSelectable { clearSelection() }
            selection.isUserInteractionEnabled = isSelectable
        }
    }
    public var selectedText: String? { selection.text }
    public func clearSelection() { selection.clear() }

    /// 両端をビュー内の座標（pt）で指定する。メニューは長押し時だけ表示する。
    @discardableResult public func selectText(from start: CGPoint, to end: CGPoint) -> Bool {
        selection.select(from: start, to: end)
    }

    public override func copy(_ sender: Any?) {
        guard let selectedText else { return }
        UIPasteboard.general.string = selectedText
        clearSelection()
    }

    public override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { clearSelection() }
    }
    /// 注の参照を操作したときに、標準の小さな画面で注を開く。初期値は無効。
    /// `renderer.onAction` が true を返した操作には何もしない。
    public var presentsNotes = false {
        didSet {
            guard presentsNotes != oldValue else { return }
            if !presentsNotes { notes.reset() }
            renderer.onUnhandledAction = presentsNotes ? { [weak self] in self?.notes.open($0) ?? false } : nil
        }
    }
    /// 別の章の注を探す文書。`show` に文書や本を渡した場合は自動で設定する。
    /// 別に作った文書を設定すると、注から戻る位置を捨てる。
    public var noteDocument: PineDocument? {
        get { notes.document }
        set { notes.use(newValue) }
    }
    /// 章の識別子から、その章の画像を返すものを選ぶ。画像の番号は章ごとに付くため、別の章の注の画像に使う。
    /// 設定しなければ、別の章の注では画像の枠だけを表示する。返したものはアプリが保持する。
    public var noteImageProvider: ((String) -> PineNativeImageProvider?)?
    /// 注への移動と復帰をアプリの画面遷移で行う場合に設定する。移動したら true を返す。
    public var onNoteMove: ((PinePosition) -> Bool)?
    /// 注へ移動した後、参照元へ戻れるか。
    public var canReturnFromNote: Bool { notes.canReturn }
    /// 注へ移動する前の位置に戻る。
    @discardableResult public func returnFromNote() -> Bool { notes.returnToReference() }
    lazy var notes = PineNoteNavigator(self)
    private var noteID: String?
    var opensNotes: Bool { sourceFormat == .xhtml && noteID == nil }

    /// 注だけを表示する。書式は `style` に従い、紙面の区切りと段組は使わない。
    public func show(_ note: PineNote) throws {
        try setSource(note.source, format: .xhtml, note: note.id)
    }

    // 印の数だけ範囲を調べても、組み直すまでは文字の位置を読み直さない。
    private var cells: [PineTextCell]?
    func selectionCells() -> [PineTextCell] {
        if let cells { return cells }
        let value = PineSelection.read(self).1
        // 表示サイズが決まる前の空の結果は残さない。
        if !value.isEmpty { cells = value }
        return value
    }
    var chapterID: String?
    /// 同じ章の中でページをめくるときに、本文を読み直さないための記録。
    var shownBook: (book: PineBook, chapter: String, revision: Int)?
    /// renderer は弱い参照しか持たないため、表示している間はここで保持する。
    private var documentImages: PineNativeImageProvider?
    /// 文書の画像に置き換える前に、アプリが設定していたもの。
    private weak var appImages: PineNativeImageProvider?
    private(set) var sourceFormat: PineNativeSourceFormat = .plainText
    public var style = PineTextStyle() {
        didSet {
            guard style != oldValue, !source.isEmpty else { return }
            // 書式を替えても本文は同じなので、画像の対応も引き継ぐ。
            let images = documentImages
            defer { setImages(images) }
            if let noteID {
                try? setSource(source, format: sourceFormat, note: noteID)
            } else if let anchor = position {
                try? show(source, format: sourceFormat, at: anchor)
            } else {
                try? notes.keepingOrigins { try setSource(source, format: sourceFormat) }
            }
        }
    }
    /// 端末の文字サイズを反映した、表示中の書式。
    private(set) var appliedStyle = PineTextStyle()
    private var textSizeAnchor: (offset: UInt32, point: CGPoint)?
    public let scrollView = PineNativeScrollView()
    public var renderer: PineNativeTextView { scrollView.textView }
    public private(set) var renderingError: Error?
    private var source = ""
    public var text: String {
        get { source }
        set { try? setSource(newValue, format: .plainText) }
    }

    public override init(frame: CGRect) {
        super.init(frame: frame)
        configure()
    }

    public required init?(coder: NSCoder) {
        super.init(coder: coder)
        configure()
    }

    private func configure() {
        scrollView.useViewportSizedCanvas()
        scrollView.contentInsetAdjustmentBehavior = .never
        scrollView.frame = bounds
        addSubview(scrollView)
        renderer.addSubview(selection)
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        if scrollView.bounds.size != bounds.size {
            clearSelection()
            cells = nil
        }
        scrollView.frame = bounds
        scrollView.layoutIfNeeded()
        selection.frame = renderer.bounds
    }

    public override func traitCollectionDidChange(_ previous: UITraitCollection?) {
        super.traitCollectionDidChange(previous)
        guard !source.isEmpty, style.resolvingSystemTextSize(for: traitCollection) != appliedStyle else { return }
        // 設定を続けて変えると、行頭に揃えるたびに少しずつ前へ戻る。
        // 自分で動かしていない間は、最初に読んでいた文字を基準にし続ける。
        let offset = textSizeAnchor.flatMap { $0.point == scrollView.contentOffset ? $0.offset : nil }
            ?? renderer.readingAnchor()?.start ?? 0
        let chapter = chapterID
        let images = documentImages
        do { try notes.keepingOrigins { try setSource(source, format: sourceFormat, note: noteID) } } catch { return }
        setImages(images)
        restore(offset)
        chapterID = chapter
        textSizeAnchor = (offset, scrollView.contentOffset)
    }

    public func setXhtml(_ source: String) throws {
        try setSource(source, format: .xhtml)
    }

    public func setSource(_ source: String, format: PineNativeSourceFormat) throws {
        try setSource(source, format: format, note: nil)
    }

    private func setSource(_ source: String, format: PineNativeSourceFormat, note: String?) throws {
        clearSelection()
        setImages(nil)
        notes.reset()
        noteID = note
        cells = nil
        chapterID = nil
        textSizeAnchor = nil
        shownBook = nil
        renderingError = nil
        let style = style.resolvingSystemTextSize(for: traitCollection)
        appliedStyle = style
        do {
            let (content, kind) = style.input(source, format, note: note)
            try scrollView.setSource(content, format: kind)
            sourceFormat = format
            self.source = source
            scrollView.contentOffset = CGPoint(x: max(0, scrollView.contentSize.width - bounds.width), y: 0)
        } catch {
            renderingError = error
            self.source = ""
            throw error
        }
    }

    /// 文書が用意した画像を表示する。アプリが `renderer.imageProvider` に設定したものは、文書が画像を持つ間だけ置き換える。
    func setImages(_ images: PineNativeImageProvider?) {
        if let old = documentImages, renderer.imageProvider === old { renderer.imageProvider = appImages }
        documentImages = images
        guard let images else { return }
        appImages = renderer.imageProvider
        renderer.imageProvider = images
    }

    /// 書式と本文を一度に替える。替える前の本文を新しい書式で組み直さない。
    func setSource(_ source: String, format: PineNativeSourceFormat, style: PineTextStyle) throws {
        self.source = ""
        self.style = style
        try setSource(source, format: format)
    }
}
