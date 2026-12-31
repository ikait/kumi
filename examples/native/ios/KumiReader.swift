#if canImport(UIKit)
import UIKit

// 同じ章を繰り返す性能確認用の書籍。描画命令は一章だけ保持し、行番号で参照する。
final class ReaderChapter {
    struct Piece {
        let rect: CGRect
        let text: String
        let event: KumiNativeDrawEvent
        var start = 0
    }
    struct Line {
        var pieces: [Piece] = []
        var ruby: [KumiDrawRuby] = []
        var start = 0
        var text = ""
    }

    let xhtml: String
    let size: CGSize
    let vertical: Bool
    let pitch: CGFloat
    let copies: Int
    private(set) var lines: [Line] = []
    private(set) var length = 0
    private var paragraphEnds = Set<Int>()
    private lazy var selectionRects = Set(KumiNativeRendererSample.readerSelection(xhtml, size: size).map { NSValue(cgRect: $0) })
    var totalLines: Int { lines.count * copies }

    init(xhtml: String, size: CGSize, vertical: Bool, pitch: CGFloat, copies: Int) throws {
        self.xhtml = xhtml
        self.size = size
        self.vertical = vertical
        self.pitch = pitch
        self.copies = copies
        let renderer = KumiNativeRendererSample()
        defer { renderer.freeLayout() }
        try renderer.layoutXhtml(xhtml, viewportWidth: Float(size.width), viewportHeight: Float(size.height))
        let sink = KumiNativeRecordingDrawSink()
        let overflow = renderer.leftOverflow
        _ = try renderer.drawVisible(viewportX: -overflow, viewportY: 0,
            viewportWidth: Float(size.width) + overflow, viewportHeight: max(Float(size.height), renderer.contentHeight),
            into: sink)

        func index(_ x: Float, _ y: Float, _ width: Float) -> Int {
            let distance = vertical ? size.width - CGFloat(x + width) : CGFloat(y)
            return max(0, Int((distance / pitch).rounded(.down)))
        }
        for event in sink.events {
            let rect: CGRect
            let text: String
            let row: Int
            switch event {
            case .textRun(let t):
                rect = CGRect(x: CGFloat(t.x), y: CGFloat(t.y), width: CGFloat(t.width), height: CGFloat(t.height))
                row = index(t.x, t.y, t.width)
                text = t.text
            case .inlineAtom(let a):
                rect = CGRect(x: CGFloat(a.x), y: CGFloat(a.y), width: CGFloat(a.width), height: CGFloat(a.height))
                row = index(a.x, a.y, a.width)
                text = a.text
            case .ruby(let r):
                row = index(r.baseX, r.baseY, r.baseWidth)
                while lines.count <= row { lines.append(Line()) }
                lines[row].ruby.append(r)
                continue
            case .image: continue
            }
            while lines.count <= row { lines.append(Line()) }
            lines[row].pieces.append(Piece(rect: rect, text: text, event: event))
        }
        for row in lines.indices {
            lines[row].start = length
            lines[row].pieces.sort { vertical ? $0.rect.minY < $1.rect.minY : $0.rect.minX < $1.rect.minX }
            for j in lines[row].pieces.indices {
                lines[row].pieces[j].start = length
                let part = lines[row].pieces[j].text
                lines[row].text += part
                length += part.count
            }
        }
        guard length > 0 else { throw CocoaError(.fileReadCorruptFile) }
        // 描画上の折り返しをコピー先の改行にせず、入力の段落だけを戻す。
        var end = 0
        for p in xhtml.components(separatedBy: "</p>") {
            end += p.replacingOccurrences(of: "<rt>.*?</rt>|<[^>]+>|[\\r\\n]", with: "", options: .regularExpression).count
            paragraphEnds.insert(end)
        }
    }

    func offset(_ row: Int) -> Int {
        row / lines.count * length + lines[row % lines.count].start
    }

    func row(at offset: Int) -> Int {
        let n = min(max(0, offset), length * copies - 1)
        return n / length * lines.count + (lines.lastIndex { $0.start <= n % length } ?? 0)
    }

    func text(in range: Range<Int>) -> String {
        guard !range.isEmpty else { return "" }
        var result = ""
        for row in self.row(at: range.lowerBound)...self.row(at: range.upperBound - 1) {
            let start = offset(row)
            if lines[row % lines.count].pieces.isEmpty { continue }
            if start > range.lowerBound && (start % length == 0 || paragraphEnds.contains(start % length)) {
                result.append("\n")
            }
            let line = lines[row % lines.count].text
            result += line.prefix(range.upperBound - start).dropFirst(max(0, range.lowerBound - start))
        }
        return result
    }

    func character(row: Int, distance: CGFloat) -> Int {
        let line = lines[row % lines.count]
        let base = row / lines.count * length
        for piece in line.pieces {
            let r = piece.rect
            let t = vertical ? (distance - r.minY) / max(1, r.height) : (distance - r.minX) / max(1, r.width)
            if t < 1 { return base + piece.start + max(0, Int(t * CGFloat(piece.text.count))) }
        }
        return offset(row) + max(0, line.text.count - 1)
    }

    func highlight(for piece: Piece, row: Int, in range: Range<Int>) -> CGRect? {
        let start = row / lines.count * length + piece.start
        let count = piece.text.count
        let lo = max(0, range.lowerBound - start)
        let hi = min(count, range.upperBound - start)
        if hi > lo, selectionRects.contains(NSValue(cgRect: piece.rect)) {
            let r = piece.rect
            var box = r
            if case .textRun = piece.event {
                if vertical {
                    box.origin.y += r.height * CGFloat(lo) / CGFloat(count)
                    box.size.height = r.height * CGFloat(hi - lo) / CGFloat(count)
                } else {
                    box.origin.x += r.width * CGFloat(lo) / CGFloat(count)
                    box.size.width = r.width * CGFloat(hi - lo) / CGFloat(count)
                }
            }
            return box
        }
        return nil
    }

    func draw(row: Int, sink: KumiNativeTextView, selection: Range<Int>?, context: CGContext) {
        let line = lines[row % lines.count]
        for piece in line.pieces {
            if let selection, let box = highlight(for: piece, row: row, in: selection) {
                context.setFillColor(UIColor.systemTeal.withAlphaComponent(0.26).cgColor)
                context.fill(box)
            }
            switch piece.event {
            case .textRun(let t): sink.drawTextRun(t)
            case .inlineAtom(let a): sink.drawInlineAtom(a)
            default: break
            }
        }
        for ruby in line.ruby { sink.drawRuby(ruby) }
    }
}

private final class ReaderPaper: UIView {
    let sink = KumiNativeTextView()
    weak var reader: KumiReader?
    // 字形を毎フレーム描き直さず、表示中の行を再利用する。高解像度でも上限を設ける。
    private let cache = NSCache<NSNumber, UIImage>()
    private weak var renderedBook: ReaderChapter?

    private func image(_ book: ReaderChapter, row: Int, size: CGSize) -> UIImage {
        let key = NSNumber(value: row % book.lines.count)
        if let hit = cache.object(forKey: key) { return hit }
        let format = UIGraphicsImageRendererFormat()
        format.opaque = true
        format.scale = contentScaleFactor
        let result = UIGraphicsImageRenderer(size: size, format: format).image { context in
            UIColor.white.setFill()
            // 行送りに端数があると画像の最終ピクセルが半透明に塗られ、境界に灰色の線が出る。
            context.fill(CGRect(origin: .zero, size: size).integral)
            let pos = CGFloat(key.intValue) * book.pitch
            context.cgContext.translateBy(x: book.vertical ? book.pitch - book.size.width + pos : 0,
                y: book.vertical ? 0 : -pos)
            book.draw(row: row, sink: sink, selection: nil, context: context.cgContext)
        }
        if let cg = result.cgImage {
            cache.setObject(result, forKey: key, cost: cg.height * cg.bytesPerRow)
        }
        return result
    }

    func discardImages() {
        cache.removeAllObjects()
    }

    override func draw(_ rect: CGRect) {
        guard reader?.usesMetal != true else { return }
        guard let context = UIGraphicsGetCurrentContext(), let reader, let book = reader.book else { return }
        let start = CACurrentMediaTime()
        defer { reader.didDraw?(CACurrentMediaTime() - start) }
        if renderedBook !== book {
            cache.removeAllObjects()
            cache.totalCostLimit = 32 * 1024 * 1024
            renderedBook = book
        }
        reader.visible { row, box in
            guard !book.lines[row % book.lines.count].pieces.isEmpty else { return }
            if reader.selection == nil {
                image(book, row: row, size: box.size).draw(at: box.origin)
                return
            }
            context.saveGState()
            context.clip(to: box)
            let pos = CGFloat(row % book.lines.count) * book.pitch
            let x = book.vertical ? box.maxX - book.size.width + pos : box.minX
            let y = book.vertical ? box.minY : box.minY - pos
            context.translateBy(x: x, y: y)
            book.draw(row: row, sink: sink, selection: reader.selection, context: context)
            context.restoreGState()
        }
        if reader.panes == 2 {
            context.setFillColor(UIColor(white: 0.88, alpha: 1).cgColor)
            context.fill(CGRect(x: bounds.midX, y: 0, width: 0.5, height: bounds.height))
        }
    }
}

final class KumiReader: UIScrollView, UIScrollViewDelegate {
    private(set) var book: ReaderChapter?
    private let paper = ReaderPaper()
    private var metal: KumiMetalRenderer?
    var prefetchStats: ReaderPrefetchStats { metal?.prefetchStats ?? ReaderPrefetchStats() }
    var usesMetal: Bool { metal != nil }
    var didFailMetal: (() -> Void)?

    // 操作・読み上げ・読書位置を保つため、描画面だけを差し替える。
    func setMetal(_ enabled: Bool) {
        guard enabled != usesMetal else { return }
        if enabled {
            guard let surface = KumiMetalRenderer.make(reader: self) else {
                didFailMetal?()
                return
            }
            metal = surface
            surface.frame = paper.bounds
            surface.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            paper.addSubview(surface)
            paper.discardImages()
        } else {
            metal?.removeFromSuperview()
            metal = nil
        }
        redraw()
    }

    func metalFailed(_ surface: KumiMetalRenderer) {
        guard metal === surface else { return }
        setMetal(false)
        didFailMetal?()
    }

    func resetImageCache() { paper.discardImages() }

    func redraw() {
        if let metal { metal.setNeedsDisplay() }
        else { paper.setNeedsDisplay() }
    }

    private(set) var panes = 0
    private let sideInset: CGFloat = 24
    private var textWidth: CGFloat { bounds.width - 2 * sideInset }
    private var pageLines = 1
    private var source = ""
    private var settings = ReaderOptions()
    private var builtSize = CGSize.zero
    private var rebuilding = false
    private var startCharacter = 0
    private var resizeAnchor = 0
    private var accessibleStart = -1
    private(set) var selection: Range<Int>?
    var didChange: (() -> Void)?
    var didSelect: (() -> Void)?
    var didRequestSlider: (() -> Void)?
    var pageTaps = PageTapSettings.restore()
    var didDraw: ((Double) -> Void)?
    var vertical: Bool { book?.vertical ?? false }
    var paged: Bool { panes > 0 }
    var horizontalAxis: Bool { vertical || paged }
    private var viewport: CGFloat { horizontalAxis ? bounds.width : bounds.height }
    var limit: CGFloat { max(0, (horizontalAxis ? contentSize.width : contentSize.height) - viewport) }
    var distance: CGFloat {
        let raw = horizontalAxis ? contentOffset.x : contentOffset.y
        return min(limit, max(0, vertical ? limit - raw : raw))
    }
    private var first: Int {
        guard let book else { return 0 }
        let index = paged ? Int((distance / max(1, viewport)).rounded()) * panes * pageLines : Int(distance / book.pitch)
        return min(index, book.totalLines - 1)
    }
    // 読書位置は余白の内側を基準に保ち、右端にまだ見えている列も描く。
    private var firstVisible: Int {
        guard let book, vertical, !paged else { return first }
        return Int(max(0, distance - sideInset) / book.pitch)
    }
    var anchor: Int { book?.offset(first) ?? 0 }
    // 見開きでは左右のページをまとめて移動し、最後の片ページにも到達できるようにする。
    private var stopWidth: CGFloat { paged ? max(1, bounds.width) : 1 }
    var lastStop: Int { paged ? Int((limit / stopWidth).rounded()) : Int(ceil(limit)) }
    var currentStop: Int { distance == limit ? lastStop : Int((distance / stopWidth).rounded()) }
    func jump(_ stop: Int) { seek(CGFloat(stop) * stopWidth) }
    var indicator: String { indicator(at: distance) }
    func preview(_ stop: Int) -> String { indicator(at: min(limit, CGFloat(stop) * stopWidth)) }
    private func indicator(at distance: CGFloat) -> String {
        guard let book else { return "" }
        if !paged { return "\(limit > 0 ? Int((distance / limit * 100).rounded(.down)) : 100)%" }
        let last = (book.totalLines + pageLines - 1) / pageLines
        let page = Int((distance / stopWidth).rounded()) * panes + 1
        return panes == 2 && page < last ? "\(page)–\(page+1)/\(last)" : "\(page)/\(last)"
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        delegate = self
        showsHorizontalScrollIndicator = false
        showsVerticalScrollIndicator = false
        contentInsetAdjustmentBehavior = .never
        paper.backgroundColor = .white
        paper.reader = self
        addSubview(paper)
        paper.addGestureRecognizer(UILongPressGestureRecognizer(target: self, action: #selector(selectText(_:))))
        paper.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped(_:))))
    }
    required init?(coder: NSCoder) { fatalError() }

    func configure(_ text: String, _ options: ReaderOptions, reset: Bool) throws {
        source = text
        settings = options
        try rebuild(at: reset ? 0 : anchor)
    }

    private func rebuild(at anchor: Int) throws {
        guard !source.isEmpty, textWidth > 40, bounds.height > 40 else { return }
        let columns = settings.panes
        let width = columns == 2 ? (textWidth - 20) / 2 : textWidth
        let pitch = settings.pitch
        let newBook = try ReaderChapter(xhtml: source, size: CGSize(width: width, height: bounds.height),
            vertical: settings.vertical, pitch: pitch, copies: settings.count)
        rebuilding = true
        defer { rebuilding = false; sync() }
        builtSize = bounds.size
        let selected = selection != nil
        selection = nil
        if selected { didSelect?() }
        book = newBook
        panes = columns
        accessibleStart = -1
        pageLines = max(1, Int((vertical ? width : bounds.height) / pitch))
        isPagingEnabled = paged
        configureReadingBounce(vertical: vertical, paged: paged)
        let group = pageLines * max(1, panes)
        let extent = paged ? CGFloat((newBook.totalLines + group - 1) / group) * bounds.width :
            CGFloat(newBook.totalLines) * pitch + (vertical ? 2 * sideInset : 0)
        contentSize = horizontalAxis ? CGSize(width: max(bounds.width, extent), height: bounds.height)
            : CGSize(width: bounds.width, height: max(bounds.height, extent))
        let row = newBook.row(at: anchor)
        seek(paged ? CGFloat(row / group) * bounds.width : CGFloat(row) * pitch)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if !rebuilding && builtSize != bounds.size && book != nil {
            try? rebuild(at: resizeAnchor)
        }
        sync()
    }

    func seek(_ distance: CGFloat, animate: Bool = false) {
        let pos = min(limit, max(0, distance))
        setContentOffset(horizontalAxis ? CGPoint(x: vertical ? limit - pos : pos, y: 0) :
            CGPoint(x: 0, y: pos), animated: animate)
    }

    func step(_ delta: Int) {
        let stride = paged ? bounds.width : max(1, (vertical ? textWidth : bounds.height) - (book?.pitch ?? 0))
        let pos = paged ? (distance / stride).rounded() * stride : distance
        seek(pos + CGFloat(delta) * stride, animate: !UIAccessibility.isReduceMotionEnabled)
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) { sync() }

    private func sync() {
        guard !rebuilding, let book, builtSize == bounds.size else { return }
        resizeAnchor = anchor
        let frame = readingBounds
        if paper.frame != frame { paper.frame = frame }
        redraw()
        if accessibleStart != firstVisible || UIAccessibility.isVoiceOverRunning {
            accessibleStart = firstVisible
            var elements: [UIAccessibilityElement] = []
            visible { row, box in
                guard !book.lines[row % book.lines.count].text.isEmpty else { return }
                let item = UIAccessibilityElement(accessibilityContainer: paper)
                item.accessibilityTraits = .staticText
                item.accessibilityLabel = book.lines[row % book.lines.count].text
                item.accessibilityFrameInContainerSpace = box
                elements.append(item)
            }
            paper.accessibilityElements = elements
        }
        didChange?()
    }

    func visible(_ body: (Int, CGRect) throws -> Void) rethrows {
        guard let book else { return }
        let pitch = book.pitch
        let width = book.size.width
        let page = paged ? Int(floor(distance / max(1, bounds.width))) : 0
        let start = paged ? page * panes * pageLines : firstVisible
        let count = paged ? 2 * panes * pageLines : Int(ceil(viewport / pitch)) + 1
        for row in start..<min(book.totalLines, start + count) {
            let leaf = row / pageLines
            let slot = paged ? leaf % panes : 0
            let slide = paged ? CGFloat(leaf / panes) * bounds.width - distance : 0
            let x = sideInset + CGFloat(slot) * (width + 20) + slide
            let offset = paged ? CGFloat(row % pageLines) * pitch : CGFloat(row) * pitch - distance
            let box = vertical
                ? CGRect(x: bounds.width - x - offset - pitch, y: 0, width: pitch, height: bounds.height)
                : CGRect(x: x, y: offset, width: width, height: pitch)
            if box.intersects(paper.bounds) { try body(row, box) }
        }
    }

    // 見開きは左右を一組として扱い、移動方向の隣の組から準備する。
    // スクロール中はすでに見えている範囲のすぐ外だけを対象にする。
    func prefetchRows(forward: Bool, visible: Range<Int>) -> [Int] {
        guard let book, !visible.isEmpty else { return [] }
        if !paged {
            let before = max(0, visible.lowerBound - 4)..<visible.lowerBound
            let after = visible.upperBound..<min(book.totalLines, visible.upperBound + 4)
            return forward ? Array(after) : Array(before.reversed())
        }
        let count = panes * pageLines
        let stop = currentStop
        var result = [Int]()
        // ページ番号は移動の中間で切り替わる。新しいページのまだ見えていない
        // 列をここで破棄すると、ページ後半の各列が同期描画になってしまう。
        for target in (forward ? [stop, stop + 1, stop - 1] : [stop, stop - 1, stop + 1]) {
            guard target >= 0, target <= lastStop else { continue }
            let start = target * count
            let end = min(book.totalLines, start + count)
            for i in 0..<(end - start) {
                let row = forward ? start + i : end - 1 - i
                if !visible.contains(row) { result.append(row) }
            }
        }
        return result
    }

    func clearSelection() { selection = nil; redraw() }
    var selectedText: String? { selection.flatMap { book?.text(in: $0) } }

    private func character(_ point: CGPoint) -> Int? {
        guard let book else { return nil }
        var result: Int?
        visible { row, rect in
            if rect.contains(point) && !book.lines[row % book.lines.count].pieces.isEmpty {
                result = book.character(row: row, distance: vertical ? point.y - rect.minY : point.x - rect.minX)
            }
        }
        return result
    }

    @objc private func selectText(_ recognizer: UILongPressGestureRecognizer) {
        if recognizer.state == .began || recognizer.state == .changed {
            select(at: recognizer.location(in: paper), begin: recognizer.state == .began)
        }
    }

    func select(at point: CGPoint, begin: Bool) {
        guard let book, let index = character(point) else { return }
        if begin {
            startCharacter = index
            let row = book.row(at: index)
            let start = book.offset(row)
            selection = start..<(start + book.lines[row % book.lines.count].text.count)
            didSelect?()
        } else if startCharacter != index {
            selection = min(startCharacter, index)..<(max(startCharacter, index) + 1)
        }
        redraw()
    }

    @objc private func tapped(_ recognizer: UITapGestureRecognizer) {
        if selection != nil { clearSelection(); didSelect?(); return }
        let x = recognizer.location(in: paper).x / bounds.width
        if paged, let delta = pageTaps.step(at: x, vertical: vertical) {
            step(delta)
        } else if limit > 0 {
            didRequestSlider?()
        }
    }
}

extension ReaderChapter: MetalBook {
    var lineCount: Int { lines.count }
    func hasInk(_ index: Int) -> Bool { !lines[index].pieces.isEmpty }
    func events(_ index: Int) -> [KumiNativeDrawEvent] {
        lines[index].pieces.map { $0.event } + lines[index].ruby.map(KumiNativeDrawEvent.ruby)
    }
}

extension KumiReader: MetalSource {
    var metalBook: MetalBook? { book }

    func highlights(_ row: Int) -> [CGRect] {
        guard let selection, let book else { return [] }
        return book.lines[row % book.lines.count].pieces.compactMap {
            book.highlight(for: $0, row: row, in: selection)
        }
    }
}
#endif
