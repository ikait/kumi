@_spi(KumiDeveloper) import Kumi
import UIKit

/// 読み始めからの距離で管理し、縦書きの画面座標への変換は表示時だけ行う。
///
/// ページ送りの stop は一度にめくる画面の番号で、見開きでは 2 ページを含む。
struct BookLayout {
    /// 一ページ、または連続表示の一画面の長さ。
    let extent: CGFloat
    let starts: [CGFloat]
    let lengths: [CGFloat]
    let paged: Bool
    let columns: Int
    var end: CGFloat { paged ? distance(to: lastStop) : max(0, starts.last! + starts[0] - extent) }
    // 連続時はスクロール距離そのものをスライダーの単位にする。
    var lastStop: Int { paged ? (pageCount - 1) / columns : Int(ceil(end)) }
    /// 一画面に入る本文の長さ。
    var span: CGFloat { extent * CGFloat(columns) }
    var pageCount: Int { max(1, page(at: starts.last!)) }
    func page(at distance: CGFloat) -> Int { Int((distance / extent).rounded()) }
    // Rust の座標は Float。ページ先頭が変換誤差で直前のページに落ちないようにする。
    func page(containing distance: CGFloat) -> Int {
        min(pageCount - 1, max(0, Int(((distance + 0.01) / extent).rounded(.down))))
    }
    /// 一画面に並ぶページ。奇数ページで終わる作品の最後の見開きは一枚になる。
    func pages(in stop: Int) -> Range<Int> {
        let first = min(max(0, stop), lastStop) * columns
        return first..<min(first + columns, pageCount)
    }
    func stop(at distance: CGFloat) -> Int {
        paged ? page(at: distance) / columns : Int(distance.rounded())
    }
    func distance(to stop: Int) -> CGFloat { paged ? CGFloat(stop) * span : CGFloat(stop) }

    init(lengths: [CGFloat], extent: CGFloat, paged: Bool, columns: Int = 1, bookMargin: CGFloat = 0) {
        self.extent = extent
        self.lengths = lengths
        self.paged = paged
        self.columns = columns
        var starts: [CGFloat] = [bookMargin]
        for length in lengths {
            // 改ページ済みの末尾の余白を含む。浮動小数点の微差で空ページを作らない。
            let size = paged ? max(1, (length / extent).rounded()) * extent : ceil(length)
            starts.append(starts.last! + size)
        }
        self.starts = starts
    }

    func section(at distance: CGFloat) -> Int {
        starts.dropLast().lastIndex { $0 <= distance } ?? 0
    }

    func constrained(_ distance: CGFloat) -> CGFloat {
        paged ? self.distance(to: page(containing: distance) / columns) : min(end, max(0, distance))
    }
}

/// 本文の下に敷く印。描画面は本文と別なので、印を変えても本文は描き直さない。
final class MarkView: UIView {
    static let found = UIColor { UIColor(rgb: $0.userInterfaceStyle == .dark ? 0x7a5a12 : 0xffdc73) }
    static let marker = UIColor { UIColor(rgb: $0.userInterfaceStyle == .dark ? 0x1f5147 : 0xc9ebdd) }
    static let note = UIColor { UIColor(rgb: $0.userInterfaceStyle == .dark ? 0x5cc2a5 : 0x2f8f73) }

    init(_ frame: CGRect, color: UIColor) {
        super.init(frame: frame)
        backgroundColor = color
        layer.cornerRadius = min(3, frame.width / 2, frame.height / 2)
        isUserInteractionEnabled = false
    }
    required init?(coder: NSCoder) { fatalError() }
}

final class BookViewport: UIScrollView, UIScrollViewDelegate {
    struct Format: Equatable {
        let size: CGSize
        let vertical, paged: Bool
        var style: KumiTextStyle
        var sideInset: CGFloat = 0
        var columns = 1
        var gutter: CGFloat = 0
        // 本文の文字サイズ。文中の画像を文字に合わせるのに使う。
        var fontSize: CGFloat = 18
        // 右から左への連続表示だけは余白も本文と一緒に移動し、途中の列は画面端まで描く。
        var bookMargin: CGFloat { vertical && !paged ? sideInset : 0 }
        var textSize: CGSize {
            if vertical && !paged { return size }
            let width = size.width - 2 * sideInset
            // 端数の幅で組むと、左右のページで列の位置が画素の途中にずれる。
            return CGSize(width: columns == 1 ? width : ((width - gutter) / 2).rounded(.down), height: size.height)
        }
        /// 画面の左端からページの左端まで。縦書きは右、横書きは左のページから読む。
        func pageX(_ page: Int) -> CGFloat {
            columns == 1 || (page % 2 == 0) != vertical ? sideInset : size.width - sideInset - textSize.width
        }
        var extent: CGFloat { vertical ? textSize.width : textSize.height }

        /// widths は各区間を測るのに必要な幅。previous と原文が同じ区間は、測り直さずに前の長さを使う。
        func measure(_ sections: [String], widths: [CGFloat] = [],
                     previous: (sections: [String], layout: BookLayout)? = nil) throws -> BookLayout {
            var lengths = [CGFloat]()
            for (index, source) in sections.enumerated() {
                try Task.checkCancellation()
                if let previous, previous.sections.indices.contains(index), previous.sections[index] == source {
                    lengths.append(previous.layout.lengths[index])
                    continue
                }
                let measured = try autoreleasepool {
                    // 短い最終区間にも余分な空白を足さないように、連続時の縦書きは幅を絞って測る。
                    let narrow = widths.indices.contains(index) ? widths[index] : 1
                    let width = vertical && !paged ? narrow : textSize.width
                    return try style.measureXhtml(source, viewport: CGSize(width: width, height: size.height))
                }
                lengths.append(vertical ? measured.width : measured.height)
            }
            return BookLayout(lengths: lengths, extent: extent, paged: paged, columns: columns, bookMargin: bookMargin)
        }

        /// 見開きにするのは横長で、二分しても一ページに十分な行数と行長が残る画面だけ。
        /// 端末の種類では決めず、画面分割や折りたたみで狭くなれば単ページに戻す。
        static func fitsSpread(_ size: CGSize) -> Bool {
            size.width > size.height && size.width >= 720 && size.height >= 480
        }
    }

    private var sections = [String]()
    private var headings: [Heading] = []
    private var destinations = [Int: CGFloat]()
    private var visible = [Int: KumiTextView]()
    // 印の矩形は書式が変わるまで同じなので、同じ区間の隣のページでは測り直さない。
    private var markRects = [BookRange: [CGRect]]()
    /// 検索で見つけた箇所。原文の範囲で持ち、書式を変えたあとも同じ言葉に付ける。
    var found: BookRange? {
        didSet { if found != oldValue { drawMarks() } }
    }
    struct Marker: Equatable {
        let id: String
        let range: BookRange
        let hasNote: Bool
    }
    /// 利用者が付けたマーカー。
    var markers = [Marker]() {
        didSet { if markers != oldValue { drawMarks() } }
    }
    /// 選択メニューに加える操作。
    var selectionActions = [KumiSelectionAction]() {
        didSet { selection?.actions = selectionActions }
    }
    var selectedRanges: [BookRange] {
        (selection?.selectedRanges ?? []).map {
            BookRange(section: $0.section, start: $0.offsets.lowerBound, end: $0.offsets.upperBound)
        }
    }
    func clearSelection() { selection?.clearSelection() }
    var effect = PageEffect.load()
    private var curl: PageCurl?
    private var curlFrom: Int?
    private var scrubOrigin: Int?
    private var lastPreview = -Double.infinity
    private var selection: KumiSelectionView?
    private var extending = false
    private var plates: IllustrationPlates?
    private var turned = -Double.infinity
    /// 指での操作やページ送りの途中。本文を差し替えると操作が途切れる。
    var isBusy: Bool {
        isTracking || isDragging || isDecelerating || hasSelection || curlFrom != nil || scrubOrigin != nil
            || CACurrentMediaTime() - turned < 0.6
    }
    var hasSelection: Bool { selection?.selectedText != nil }

    private func advanceSelection(_ amount: CGFloat) -> Bool {
        guard let layout else { return false }
        let before = distance
        let target = layout.constrained(distance + amount * (layout.paged ? layout.span : 1))
        guard target != before else { return false }
        extending = true
        defer { extending = false }
        do { try go(to: target) } catch { onError?(error); return false }
        return distance != before
    }
    private var layout: BookLayout?
    private var format: Format?
    private var distance: CGFloat = 0
    // 復元や移動で指定された本文の位置。見開きの後のページにあるとき、画面の先頭を読書位置に
    // すると、回転や開閉で組み直すたびに前のページへ戻ってしまう。
    private var focus: (distance: CGFloat, position: KumiPosition)?
    private(set) var usesMetal = false
    var onMetalFailure: (() -> Void)?
    var onDraw: ((Double) -> Void)? {
        didSet {
            for text in visible.values { text.renderer.onDemoDraw = onDraw }
        }
    }

    // 読書位置と組版を維持したまま、表示中の全区間を一緒に切り替える。
    @discardableResult
    func setMetal(_ enabled: Bool) -> Bool {
        guard let format else { return false }
        do {
            for text in visible.values {
                try text.renderer.setDemoMetal(enabled, vertical: format.vertical, paged: format.paged)
            }
            usesMetal = enabled
            return true
        } catch {
            fallback()
            return false
        }
    }

    private func fallback() {
        usesMetal = false
        guard let format else { return }
        for text in visible.values {
            try? text.renderer.setDemoMetal(false, vertical: format.vertical, paged: format.paged)
        }
        // 描画やスクロールの途中で読書位置の復元を再入させない。
        DispatchQueue.main.async { [weak self] in self?.onMetalFailure?() }
    }

    var comparisonPath: BookComparison.Path? {
        guard let format, let layout, layout.end > 0 else { return nil }
        let horizontal = format.vertical || format.paged
        let extent = horizontal ? bounds.width : bounds.height
        let limit = horizontal ? contentSize.width - bounds.width : contentSize.height - bounds.height
        return BookComparison.Path(origin: contentOffset, horizontal: horizontal, reverse: format.vertical,
                                   limit: limit, extent: extent)
    }

    var onProgress: ((Int, Int) -> Void)?
    var onError: ((Error) -> Void)?
    var currentStop: Int {
        guard let layout else { return 0 }
        return layout.stop(at: distance)
    }

    /// ページ送りで、指定した画面に並ぶページの番号（0 始まり）。連続表示では空。
    func pages(at stop: Int) -> Range<Int> {
        guard let layout, layout.paged else { return 0..<0 }
        return layout.pages(in: stop)
    }
    var pageCount: Int { layout?.pageCount ?? 0 }

    /// 画面の先頭にある文字の位置。本文の位置を指定して移動した後は、動かすまでその位置。
    var position: KumiPosition? {
        if let focus, focus.distance == distance { return focus.position }
        return roughPosition.map(firstCharacter)
    }

    // 文字参照を含む段落や、ページをまたぐルビでは、SDK の表示位置に前のページの文字が返る。画面の先頭にある文字まで進める。
    private func firstCharacter(from rough: KumiPosition) -> KumiPosition {
        guard let section = Int(rough.chapter), sections.indices.contains(section) else { return rough }
        let end = UInt32(sections[section].unicodeScalars.count)
        // タグやルビの読みには表示位置がないので、次に位置の分かる文字で比べる。
        func start(from offset: UInt32) -> CGFloat? {
            guard offset < end else { return nil }
            return (offset..<end).lazy.compactMap { self.start(of: BookRange(section: section, start: $0, end: $0 + 1)) }.first
        }
        func isBeforePage(_ offset: UInt32) -> Bool { start(from: offset).map(self.isBeforePage) ?? false }
        guard isBeforePage(rough.offset) else { return rough }
        var low = rough.offset, high = end
        while low < high {
            let middle = (low + high) / 2
            if isBeforePage(middle) { low = middle + 1 } else { high = middle }
        }
        // タグの位置からは同じ場所に戻れないので、画面にある最初の文字か挿絵の位置にする。
        let source = sections[section].unicodeScalars
        var index = source.index(source.startIndex, offsetBy: Int(low))
        for offset in low..<end {
            let start = source[index...].starts(with: "<img".unicodeScalars) ? imageStart(in: section, at: offset)
                : self.start(of: BookRange(section: section, start: offset, end: offset + 1))
            if let start, !self.isBeforePage(start) { return KumiPosition(chapter: rough.chapter, offset: offset) }
            index = source.index(after: index)
        }
        return rough
    }

    // 挿絵の範囲なら、その先頭までの距離。取得できずに代替テキストで表示しているときは nil。
    private func imageStart(of range: BookRange) -> CGFloat? {
        guard visible.keys.contains(where: { section(of: $0) == range.section }),
              sections[range.section].unicodeScalars.dropFirst(Int(range.start)).starts(with: "<img".unicodeScalars) else { return nil }
        return imageStart(in: range.section, at: range.start)
    }

    private func imageStart(in section: Int, at offset: UInt32) -> CGFloat? {
        guard let layout, let format, let text = visible.first(where: { self.section(of: $0.key) == section })?.value,
              let point = text.readingPoint(at: offset) else { return nil }
        return layout.starts[section] + (format.vertical ? text.scrollView.contentSize.width - point.x : point.y)
    }

    private var roughPosition: KumiPosition? {
        guard let layout else { return nil }
        if distance == 0 { return KumiPosition(chapter: "0", offset: 0) }
        let index = layout.section(at: distance)
        if layout.paged {
            guard let text = visible[layout.page(at: distance)] else { return nil }
            // ページの境界に残る小数点以下の描画誤差を前ページの本文として記録しない。
            return text.position(in: text.bounds.insetBy(dx: 1, dy: 1)) ?? text.position
        }
        guard let text = visible[index] else { return nil }
        // 画面の端に残る小数点以下の部分を数えると、通り過ぎた挿絵の先頭まで戻ってしまう。
        let box = readingBounds.insetBy(dx: format?.vertical == true ? 1 : 0, dy: format?.vertical == true ? 0 : 1)
        return text.position(in: text.convert(box, from: self)) ?? visible[index + 1]?.position ?? text.position
    }

    var currentHeading: Int? {
        guard let layout else { return nil }
        // 見開きの後のページで始まる章も、画面に見えているので現在の章に含める。
        let last = layout.paged ? CGFloat(layout.pages(in: currentStop).upperBound - 1) * layout.extent : distance
        let section = layout.section(at: last)
        return headings.indices.last { i in
            let item = headings[i]
            if item.section != section { return item.section < section || distance >= layout.end }
            return (destinations[i] ?? .infinity) <= distance + 0.5
        }
    }

    func jump(toHeading index: Int) {
        guard layout != nil, headings.indices.contains(index) else { return }
        cancelEffects()
        do {
            // 未表示の区間は本文ビューを一度だけ組んで、現在の書式での移動先を求める。
            if destinations[index] == nil {
                let section = headings[index].section
                _ = try surface(section, page: firstKey(of: section))
            }
            guard let target = destinations[index] else { return }
            try go(to: target)
            if !headings[index].opensBook { focus = (distance, headings[index].position) }
        } catch { onError?(error) }
    }

    private func section(of key: Int) -> Int {
        guard let layout, layout.paged else { return key }
        return layout.section(at: CGFloat(key) * layout.extent)
    }

    private func firstKey(of section: Int) -> Int {
        guard let layout, layout.paged else { return section }
        return layout.page(at: layout.starts[section])
    }

    private func rects(of range: BookRange, in text: KumiTextView) -> [CGRect] {
        if let rects = markRects[range] { return rects }
        let rects = text.textRects(in: range.start..<range.end)
        markRects[range] = rects
        return rects
    }

    private func drawMarks() {
        for (key, text) in visible { drawMarks(in: text, section: section(of: key)) }
    }

    private func drawMarks(in text: KumiTextView, section: Int) {
        for case let mark as MarkView in text.scrollView.subviews { mark.removeFromSuperview() }
        var marks = [MarkView]()
        let markers = markers.filter { $0.range.section == section }
        for marker in markers {
            marks += rects(of: marker.range, in: text).map { MarkView($0, color: MarkView.marker) }
        }
        // 重なったマーカーに隠れないよう、メモの線は塗りのあとに描く。縦書きのルビは右にあるので左に引く。
        for marker in markers where marker.hasNote {
            marks += rects(of: marker.range, in: text).map {
                MarkView(format?.vertical == true ? CGRect(x: $0.minX - 1, y: $0.minY, width: 2, height: $0.height)
                    : CGRect(x: $0.minX, y: $0.maxY - 1, width: $0.width, height: 2), color: MarkView.note)
            }
        }
        if let found, found.section == section {
            marks += rects(of: found, in: text).map { MarkView($0, color: MarkView.found) }
        }
        for (index, mark) in marks.enumerated() { text.scrollView.insertSubview(mark, at: index) }
    }

    /// 指定した位置にあるマーカー。重なっていれば、手前に描いた方。
    func marker(at point: CGPoint) -> String? {
        for (key, text) in visible where !text.isHidden && text.frame.contains(point) {
            let local = text.scrollView.convert(point, from: self)
            if let marker = markers.last(where: { marker in
                marker.range.section == section(of: key)
                    && rects(of: marker.range, in: text).contains { $0.insetBy(dx: -3, dy: -3).contains(local) }
            }) { return marker.id }
        }
        return nil
    }

    /// 範囲の先頭の、読み始めからの距離。区間が表示されていないか、文字のない範囲なら nil。
    func start(of range: BookRange) -> CGFloat? {
        guard let layout, let format,
              let text = visible.first(where: { section(of: $0.key) == range.section })?.value,
              let first = (markRects[range] ?? text.textRects(in: range.start..<range.end)).first else { return nil }
        let local = format.vertical ? text.scrollView.contentSize.width - first.maxX : first.minY
        return layout.starts[range.section] + max(0, local)
    }

    /// 組版の端数を除いて、画面の先頭より前にあるか。
    func isBeforePage(_ start: CGFloat) -> Bool { start < distance - 1 }

    /// 範囲の先頭が画面に出ているか。
    func showsStart(of range: BookRange) -> Bool {
        guard let layout, let start = imageStart(of: range) ?? self.start(of: range) else { return false }
        return !isBeforePage(start) && start < distance + layout.span - 1
    }

    // 読み始めからの距離に直した、本文の範囲の両端。
    private func extent(of range: BookRange) -> ClosedRange<CGFloat>? {
        guard let layout, let format, let rects = markRects[range], let first = rects.first, let last = rects.last,
              let text = visible.first(where: { section(of: $0.key) == range.section })?.value else { return nil }
        let start = layout.starts[range.section]
        let width = text.scrollView.contentSize.width
        let a = format.vertical ? width - first.maxX : first.minY
        let b = format.vertical ? width - last.minX : last.maxY
        return (start + max(0, a))...(start + max(0, a, b))
    }

    /// 検索で見つけた箇所が画面に出ているか。
    var showsFound: Bool {
        guard let found, let layout, let range = extent(of: found) else { return false }
        return range.upperBound > distance && range.lowerBound < distance + layout.span
    }

    /// context は、連続表示で前の文も読めるように画面の端から少し離すかどうか。
    func jump(to range: BookRange, context: Bool = true) {
        guard let format, sections.indices.contains(range.section) else { return }
        cancelEffects()
        do {
            let text = try surface(range.section, page: firstKey(of: range.section))
            // 矩形を求めると、範囲の両端も分かるようになる。
            let boxes = rects(of: range, in: text)
            guard let target = imageStart(of: range) ?? (boxes.isEmpty ? nil : extent(of: range)?.lowerBound) else { return }
            try go(to: target - (format.paged || !context ? 0 : format.extent / 4))
            if format.paged {
                focus = (distance, KumiPosition(chapter: String(range.section), offset: range.start))
            }
        } catch { onError?(error) }
    }

    private func distance(of anchor: KumiPosition?, in text: KumiTextView, section: Int) -> CGFloat {
        guard let layout, let format else { return 0 }
        let local = anchor.flatMap { anchor -> CGFloat? in
            guard anchor.offset > 0 else { return nil }
            let line = text.readingPoint(at: anchor.offset).map {
                format.vertical ? text.scrollView.contentSize.width - $0.x : $0.y
            }
            // 同じ原文範囲を共有する文字では、範囲の最初の行が返る。文字が別の行にあれば、文字の位置を使う。
            guard let box = text.textRects(in: anchor.offset..<(anchor.offset + 1)).first else { return line }
            let character = format.vertical ? text.scrollView.contentSize.width - box.maxX : box.minY
            guard let line, abs(character - line) <= (format.vertical ? box.width : box.height) else { return character }
            return line
        }
        if section == 0 && local == nil { return 0 }
        return layout.starts[section] + max(0, local ?? 0)
    }

    func install(_ sections: [String], format: Format, layout: BookLayout, at anchor: KumiPosition?,
                 headings: [Heading] = [], plates: IllustrationPlates? = nil) throws {
        cancelEffects()
        self.plates = plates
        plates?.onDecode = { [weak self] in self?.redrawIllustrations() }
        delegate = nil
        selection?.removeFromSuperview()
        selection = nil
        self.sections = sections
        self.headings = headings
        destinations.removeAll()
        markRects.removeAll()
        focus = nil
        self.format = format
        self.layout = layout
        visible.values.forEach { $0.removeFromSuperview() }
        visible.removeAll()
        contentInsetAdjustmentBehavior = .never
        isPagingEnabled = format.paged
        configureReadingBounce(vertical: format.vertical, paged: format.paged)
        showsVerticalScrollIndicator = false
        showsHorizontalScrollIndicator = false
        let size = format.size
        if format.paged {
            // 横書きの組版は縦方向に長いが、ページをめくる軸は縦書きと同じく左右にする。
            contentSize = CGSize(width: size.width * CGFloat(layout.lastStop + 1), height: size.height)
        } else {
            contentSize = CGSize(width: size.width + (format.vertical ? layout.end : 0),
                                 height: size.height + (format.vertical ? 0 : layout.end))
        }
        let section = Int(anchor?.chapter ?? "") ?? 0
        let index = sections.indices.contains(section) ? section : 0
        let text = try surface(index, offset: anchor?.offset ?? 0)
        let target = distance(of: anchor, in: text, section: index)
        if layout.paged {
            visible = [layout.page(containing: target): text]
        }
        try go(to: target)
        if let anchor, Int(anchor.chapter) == index { focus = (distance, anchor) }
        let overlay = KumiSelectionView(paged: format.paged, surfaces: { [weak self] in
            guard let self else { return [] }
            if format.paged {
                return layout.pages(in: self.currentStop).compactMap { page in
                    self.visible[page].map { (self.section(of: page), $0) }
                }
            }
            return self.visible.map { ($0.key, $0.value) }
        }, move: { [weak self] in self?.advanceSelection($0) ?? false })
        overlay.frame = readingBounds
        overlay.actions = selectionActions
        selection = overlay
        addSubview(overlay)
        delegate = self
    }

    private func capture(_ stop: Int, delta: Int) -> Bool {
        if curl == nil { curl = PageCurl(size: bounds.size) }
        guard let layout, let format, let curl, let texts = copies(of: stop) else { return false }
        return curl.capture(in: self, right: (delta > 0) == format.vertical, sheets: min(3, abs(delta)),
                            spread: layout.columns > 1) { draw(texts) }
    }

    // 見開きでは、めくった紙の裏に移動先のページが印刷されている。
    private func captureBack(_ stop: Int) {
        guard let layout, layout.columns > 1, let curl, let texts = copies(of: stop) else { return }
        if !curl.captureBack(in: self, drawText: { draw(texts) }) { cancelEffects() }
    }

    private func copies(of stop: Int) -> [(page: Int, source: KumiTextView, text: KumiTextView)]? {
        guard let layout, let format else { return nil }
        var texts = [(page: Int, source: KumiTextView, text: KumiTextView)]()
        for page in layout.pages(in: stop) {
            guard let source = visible[page] else { return nil }
            guard usesMetal else { texts.append((page, source, source)); continue }
            // GPU の表示面は UIKit の画像に含まれない。紙に写すページだけ同じ組版で描き出す。
            let copy = KumiTextView(frame: source.bounds)
            copy.style = format.style
            copy.renderer.imageProvider = plates?.provider(section(of: page))
            let section = section(of: page)
            do { try copy.show(sections[section], format: .xhtml, at: KumiPosition(chapter: String(section), offset: 0)) } catch { return nil }
            copy.scrollView.contentOffset = source.scrollView.contentOffset
            texts.append((page, source, copy))
        }
        return texts
    }

    private func draw(_ texts: [(page: Int, source: KumiTextView, text: KumiTextView)]) {
        guard let format, let context = UIGraphicsGetCurrentContext() else { return }
        for (page, source, text) in texts {
            text.layoutIfNeeded()
            context.saveGState()
            context.translateBy(x: format.pageX(page), y: 0)
            // 見開きの中央の余白に、隣のページの文字が漏れないようにする。
            if format.columns > 1 { context.clip(to: CGRect(origin: .zero, size: format.textSize)) }
            let origin = source.scrollView.contentOffset
            for case let mark as MarkView in source.scrollView.subviews {
                mark.backgroundColor?.setFill()
                UIBezierPath(roundedRect: mark.frame.offsetBy(dx: -origin.x, dy: -origin.y),
                             cornerRadius: mark.layer.cornerRadius).fill()
            }
            text.renderer.draw(text.renderer.bounds)
            context.restoreGState()
        }
    }

    func redrawIllustrations() {
        for text in visible.values { text.renderer.setNeedsDisplay() }
    }

    /// 取得できなかった挿絵の枠の中か。point はこのビューの座標。
    func canRetryIllustration(at point: CGPoint) -> Bool {
        guard let layout, let format, let plates else { return false }
        return visible.contains { key, text in
            let index = format.paged ? section(of: key) : key
            let local = text.convert(point, from: self)
            guard text.bounds.contains(local), plates.items.indices.contains(index) else { return false }
            return plates.items[index].contains { item in
                guard plates.canRetry(item), let corner = text.readingPoint(at: item.illustration.start) else { return false }
                let offset = text.scrollView.contentOffset
                return CGRect(x: corner.x - offset.x - item.box.size.width, y: corner.y - offset.y,
                              width: item.box.size.width, height: item.box.size.height).contains(local)
            }
        }
    }

    func cancelEffects() {
        curl?.stop()
        curlFrom = nil
        scrubOrigin = nil
        lastPreview = -.infinity
    }

    func scrub(_ stop: Int, finished: Bool) {
        guard let layout, layout.paged, effect != .none, !UIAccessibility.isReduceMotionEnabled else {
            if finished { jump(stop) }
            return
        }
        if scrubOrigin == nil { scrubOrigin = currentStop }
        if finished { scrubOrigin = nil }
        let now = CACurrentMediaTime()
        let delta = stop - currentStop
        guard delta != 0, finished || now - lastPreview >= 0.09 else { return }
        lastPreview = now
        selection?.clearSelection()
        let animate = capture(currentStop, delta: delta)
        do {
            try go(to: layout.distance(to: stop))
            if animate { captureBack(stop) }
            if animate { curl?.animate(duration: finished ? 0.21 : 0.145) }
        } catch {
            cancelEffects()
            onError?(error)
        }
    }

    func cancelScrub() {
        if let scrubOrigin { jump(scrubOrigin) }
    }

    func jump(_ stop: Int) {
        cancelEffects()
        guard let layout else { return }
        do { try go(to: layout.distance(to: stop)) } catch { onError?(error) }
    }

    func turn(_ delta: Int) {
        guard let layout, let format, format.paged else { return }
        cancelEffects()
        turned = CACurrentMediaTime()
        let stop = min(layout.lastStop, max(0, currentStop + delta))
        let column = format.vertical ? layout.lastStop - stop : stop
        let point = CGPoint(x: CGFloat(column) * bounds.width, y: 0)
        setContentOffset(point, animated: effect != .none && !UIAccessibility.isReduceMotionEnabled)
    }

    private func go(to value: CGFloat) throws {
        guard let layout, let format else { return }
        let target = layout.constrained(value)
        if format.paged {
            let stop = layout.stop(at: target)
            let column = format.vertical ? layout.lastStop - stop : stop
            setContentOffset(CGPoint(x: CGFloat(column) * bounds.width, y: 0), animated: false)
            try renderPages(layout, format)
            return
        }
        contentOffset = format.vertical ? CGPoint(x: layout.end - target, y: 0) : CGPoint(x: 0, y: target)
        try render(target)
    }

    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        if curlFrom == nil { cancelEffects() }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        if !extending { selection?.clearSelection() }
        selection?.frame = readingBounds
        guard let layout, let format, format.size == bounds.size else { return }
        do {
            if format.paged { try renderPages(layout, format) }
            else { try render(layout.constrained(format.vertical ? layout.end - contentOffset.x : contentOffset.y)) }
        } catch { onError?(error) }
    }

    private func renderPages(_ layout: BookLayout, _ format: Format) throws {
        let column = min(CGFloat(layout.lastStop), max(0, contentOffset.x / bounds.width))
        let page = format.vertical ? CGFloat(layout.lastStop) - column : column
        let previous = currentStop
        distance = layout.distance(to: Int(page.rounded()))
        // 同じ区間の隣り合うページも別々に保持し、ドラッグ中に本文を組み直さない。
        let range = Int(floor(page))...Int(ceil(page))
        // 自動比較は描画方式だけを比べるため、通常のページ移動経路を使う。
        var lifted = false
        let transition = onDraw == nil && !UIAccessibility.isReduceMotionEnabled ? effect : .slide
        if range.count == 1 || transition != .curl || curlFrom.map({ !range.contains($0) }) == true {
            if curlFrom != nil { curl?.stop(); curlFrom = nil }
        } else if curlFrom == nil, range.contains(previous) {
            if capture(previous, delta: previous == range.lowerBound ? 1 : -1) { curlFrom = previous; lifted = true }
        }
        let pages = layout.pages(in: range.lowerBound).lowerBound..<layout.pages(in: range.upperBound).upperBound
        if transition == .slide, range.count == 2, pages.allSatisfy({ visible[$0] != nil }) {
            if previous != currentStop { onProgress?(currentStop, layout.lastStop + 1) }
            return
        }
        for number in pages {
            let stop = number / layout.columns
            let start = CGFloat(number) * layout.extent
            let section = layout.section(at: start)
            let text = try surface(section, page: number)
            let local = start - layout.starts[section]
            let scroll = text.scrollView
            scroll.contentOffset = format.vertical
                ? CGPoint(x: scroll.contentSize.width - format.textSize.width - local, y: 0)
                : CGPoint(x: 0, y: local)
            let x = CGFloat(format.vertical ? layout.lastStop - stop : stop) * bounds.width
            let fixed = range.count == 2 && (curlFrom != nil || transition == .none)
            let origin = fixed ? contentOffset.x : x
            text.frame = CGRect(x: origin + format.pageX(number), y: 0, width: format.textSize.width, height: bounds.height)
            text.isHidden = fixed && (curlFrom.map { $0 == stop } ?? (stop != currentStop))
        }
        if lifted { captureBack(range.lowerBound == curlFrom ? range.upperBound : range.lowerBound) }
        if let from = curlFrom { curl?.show(abs(page - CGFloat(from))) }
        for key in visible.keys where !pages.contains(key) {
            visible.removeValue(forKey: key)?.removeFromSuperview()
        }
        onProgress?(currentStop, layout.lastStop + 1)
    }

    private func surface(_ index: Int, offset: UInt32 = 0, page: Int? = nil) throws -> KumiTextView {
        let key = page ?? index
        if let text = visible[key] { return text }
        guard let format else { throw CocoaError(.coderInvalidValue) }
        let text = KumiTextView(frame: CGRect(origin: .zero, size: format.textSize))
        text.isSelectable = false
        text.scrollView.isScrollEnabled = false
        text.scrollView.showsHorizontalScrollIndicator = false
        text.scrollView.showsVerticalScrollIndicator = false
        // 本文のリンクは取り込み時に除去済み。リンク用のタップ認識が親のページ操作を奪うのを防ぐ。
        text.renderer.gestureRecognizers?.forEach { $0.isEnabled = false }
        text.renderer.backgroundColor = .clear
        text.renderer.isOpaque = false
        text.renderer.imageProvider = plates?.provider(index)
        text.style = format.style
        try text.show(sections[index], format: .xhtml, at: KumiPosition(chapter: String(index), offset: offset))
        if let layout {
            for i in headings.indices where headings[i].section == index && destinations[i] == nil {
                guard let point = text.readingPoint(at: headings[i].offset) else { continue }
                let local = format.vertical ? text.scrollView.contentSize.width - point.x : point.y
                let start = layout.starts[index] + max(0, local)
                destinations[i] = headings[i].opensBook ? 0 : layout.constrained(start)
            }
        }
        drawMarks(in: text, section: index)
        if let selection { insertSubview(text, belowSubview: selection) }
        else { addSubview(text) }
        visible[key] = text
        text.renderer.onDemoDraw = onDraw
        text.renderer.onDemoMetalFailure = { [weak self, weak text] in
            guard let self, let text, self.visible[key] === text, self.usesMetal else { return }
            self.fallback()
        }
        if usesMetal {
            // install で組版条件が変わるたびに visible は空になる。同じ区間なら
            // 読書位置だけが異なるため、隣のページで準備した画像を引き継げる。
            let neighbor = page.flatMap { stop in
                visible.first { key, _ in
                    abs(key - stop) == 1 && layout?.section(at: CGFloat(key) * format.extent) == index
                }?.value
            }
            do {
                try text.renderer.setDemoMetal(true, vertical: format.vertical, paged: format.paged,
                                               sharingSection: neighbor?.renderer)
            } catch { fallback() }
        }
        return text
    }

    private func render(_ value: CGFloat) throws {
        guard let layout, let format else { return }
        distance = value
        let first = layout.section(at: value)
        var index = first
        while index < sections.count && layout.starts[index] < value + layout.extent {
            let text = try surface(index)
            let scroll = text.scrollView
            let local = value - layout.starts[index]
            // 境界をまたぐときは先行区間の末尾と後続区間の先頭を同じ画面に並べる。
            let overflow = format.vertical ? scroll.contentSize.width - format.textSize.width :
                scroll.contentSize.height - format.size.height
            let inside = min(max(0, overflow), max(0, local))
            scroll.contentOffset = format.vertical ? CGPoint(x: overflow - inside, y: 0) : CGPoint(x: 0, y: inside)
            let frame = readingBounds.insetBy(dx: (format.size.width - format.textSize.width) / 2, dy: 0)
            let target = frame.offsetBy(dx: format.vertical ? local - inside : 0,
                                        dy: format.vertical ? 0 : inside - local)
            if text.frame != target { text.frame = target }
            index += 1
        }
        for key in visible.keys where key < first || key >= index {
            visible.removeValue(forKey: key)?.removeFromSuperview()
        }
        onProgress?(currentStop, layout.lastStop + 1)
    }
}
