import UIKit

struct KumiTextCell {
    let rect: CGRect
    let vertical: Bool
    let offsets: Range<Int>
    var source: Range<UInt32>?
    var surface = 0
}

private final class Position: UITextPosition {
    let index: Int
    init(_ index: Int) { self.index = index }
}

private final class Span: UITextRange {
    let offsets: Range<Int>
    init(_ offsets: Range<Int>) { self.offsets = offsets }
    override var start: UITextPosition { Position(offsets.lowerBound) }
    override var end: UITextPosition { Position(offsets.upperBound) }
    override var isEmpty: Bool { offsets.isEmpty }
}

private final class Fragment: UITextSelectionRect {
    let box: CGRect
    let vertical: Bool
    let first: Bool
    let last: Bool

    init(_ box: CGRect, vertical: Bool, first: Bool, last: Bool) {
        self.box = box
        self.vertical = vertical
        self.first = first
        self.last = last
    }

    override var rect: CGRect { box }
    override var writingDirection: NSWritingDirection { .leftToRight }
    override var containsStart: Bool { first }
    override var containsEnd: Bool { last }
    override var isVertical: Bool { vertical }
}

/// 選択した本文のうち、一つの区間に含まれる部分。offsets は `KumiPosition.offset` と同じ原文の文字位置。
public struct KumiSelectedRange: Equatable {
    public let section: Int
    public let offsets: Range<UInt32>
}

/// 選択メニューに加える操作。
public struct KumiSelectionAction {
    public let title: String
    public let handler: () -> Void
    public init(title: String, handler: @escaping () -> Void) {
        self.title = title
        self.handler = handler
    }
}

/// ページの差し替えで UIKit の選択操作が途切れないよう、表示領域に固定する。
public final class KumiSelectionView: UIView {
    private let input = KumiSelection(nil)
    public var selectedText: String? { input.text }
    public func clearSelection() { input.clear() }
    /// 選択範囲を区間ごとに分け、読む順に返す。未選択なら空。
    public var selectedRanges: [KumiSelectedRange] { input.ranges }
    /// 標準の選択メニューの先頭に加える。iOS 15 では先頭の四つまで表示する。
    public var actions: [KumiSelectionAction] {
        get { input.actions }
        set { input.actions = newValue }
    }

    /// surfaces は区間番号とその表示ビューを読む順に返す。見開きのように同じ区間を複数のビューで
    /// 表示しているときは、同じ番号でビューごとに返す。move は読書順の移動量（ページ数または pt）を受け取る。
    public init(paged: Bool, surfaces: @escaping () -> [(Int, KumiTextView)],
                move: @escaping (CGFloat) -> Bool) {
        super.init(frame: .zero)
        input.paged = paged
        input.surfaces = surfaces
        input.move = move
        input.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        addSubview(input)
    }

    required init?(coder: NSCoder) { fatalError() }
}

// ハンドル操作を UIKit に任せたまま、指を止めたときも最後の位置を参照する。
private final class DragObserver: UIGestureRecognizer {
    weak var input: KumiSelection?
    override func canBePrevented(by other: UIGestureRecognizer) -> Bool { false }
    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        guard numberOfTouches == 1, let touch = touches.first else { state = .failed; return }
        input?.beginDrag(touch.location(in: input))
    }
    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        if let touch = touches.first { input?.track(touch.location(in: input)) }
    }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { state = .failed }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { state = .failed }
    override func reset() { input?.endDrag(); super.reset() }
}

final class KumiSelection: UIView, UITextInput, UITextInteractionDelegate {
    private weak var view: KumiTextView?
    fileprivate var surfaces: (() -> [(Int, KumiTextView)])?
    fileprivate var move: ((CGFloat) -> Bool)?
    fileprivate var paged = false
    private var sections: [Int: (text: String, cells: [KumiTextCell])] = [:]
    private var moving = false
    private var enabled: Bool { view?.isSelectable ?? (surfaces != nil) }
    private var cells: [KumiTextCell] = []
    private var content = ""
    private var observation: NSKeyValueObservation?
    private let interaction = UITextInteraction(for: .nonEditable)

    init(_ view: KumiTextView?) {
        self.view = view
        super.init(frame: view?.renderer.bounds ?? .zero)
        interaction.delegate = self
        interaction.textInput = self
        addInteraction(interaction)
        let observer = DragObserver()
        observer.input = self
        observer.delaysTouchesEnded = false
        addGestureRecognizer(observer)
        observation = view?.scrollView.observe(\.contentOffset, options: [.old, .new]) { [weak self] _, change in
            if change.oldValue != change.newValue, self?.moving == false { self?.clear() }
        }
    }

    required init?(coder: NSCoder) { fatalError() }

    var text: String? {
        guard let range = selectedTextRange, !range.isEmpty else { return nil }
        return text(in: range)
    }

    var ranges: [KumiSelectedRange] {
        guard let span = selectedTextRange as? Span, !span.isEmpty else { return [] }
        var base = 0
        return sections.keys.sorted().compactMap { id in
            guard let section = sections[id] else { return nil }
            let start = base
            base += section.text.utf16.count + 1
            // 画面の外へ出た文字も選択に含むため、表示中の文字ではなく区間の全体から探す。
            let sources = section.cells.filter {
                $0.offsets.lowerBound + start < span.offsets.upperBound
                    && $0.offsets.upperBound + start > span.offsets.lowerBound
            }.compactMap(\.source)
            guard let first = sources.first, let last = sources.last else { return nil }
            return KumiSelectedRange(section: id, offsets: first.lowerBound..<max(first.upperBound, last.upperBound))
        }
    }

    fileprivate var actions = [KumiSelectionAction]()

    @available(iOS 16, *)
    func editMenu(for textRange: UITextRange, suggestedActions: [UIMenuElement]) -> UIMenu? {
        guard !actions.isEmpty else { return nil }
        let items = actions.map { action in UIAction(title: action.title) { _ in action.handler() } }
        return UIMenu(children: [UIMenu(options: .displayInline, children: items)] + suggestedActions)
    }

    // iOS 15 のメニューは項目ごとにセレクターを要求する。
    private static let selectors = [#selector(action0), #selector(action1), #selector(action2), #selector(action3)]
    @objc private func action0() { actions[0].handler() }
    @objc private func action1() { actions[1].handler() }
    @objc private func action2() { actions[2].handler() }
    @objc private func action3() { actions[3].handler() }
    private var ownsMenuItems = false

    private func installMenuItems(_ install: Bool) {
        if #available(iOS 16, *) { return }
        guard install ? !actions.isEmpty : ownsMenuItems else { return }
        ownsMenuItems = install
        UIMenuController.shared.menuItems = install ? zip(actions, Self.selectors).map {
            UIMenuItem(title: $0.title, action: $1)
        } : nil
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { clear() }
    }

    func clear() {
        endDrag()
        sections.removeAll()
        guard !content.isEmpty || selectedTextRange != nil else { return }
        setRange(nil)
        if isFirstResponder { resignFirstResponder() }
        cells.removeAll()
        content = ""
        installMenuItems(false)
    }

    private func setRange(_ range: Span?) {
        inputDelegate?.selectionWillChange(self)
        selectedTextRange = range
        inputDelegate?.selectionDidChange(self)
    }

    func interactionShouldBegin(_ interaction: UITextInteraction, at point: CGPoint) -> Bool {
        guard enabled else { return false }
        loadCells()
        return !cells.isEmpty
    }

    func interactionWillBegin(_ interaction: UITextInteraction) {
        becomeFirstResponder()
        installMenuItems(true)
    }

    override var canBecomeFirstResponder: Bool { enabled }
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(copy(_:)) { return text != nil }
        if let index = Self.selectors.firstIndex(of: action) { return index < actions.count && text != nil }
        if action == #selector(selectAll(_:)) {
            guard let span = selectedTextRange as? Span else { return false }
            return !span.isEmpty && span.offsets != allVisible
        }
        return super.canPerformAction(action, withSender: sender)
    }

    override func copy(_ sender: Any?) {
        guard let text else { return }
        UIPasteboard.general.string = text
        clear()
    }

    // すべてを選択しても、読み込んだ区間の未表示部分を勝手にコピー対象に加えない。
    private var allVisible: Range<Int>? {
        guard let first = cells.first, let last = cells.last else { return nil }
        let current = (selectedTextRange as? Span)?.offsets ?? first.offsets
        return min(first.offsets.lowerBound, current.lowerBound)..<max(last.offsets.upperBound, current.upperBound)
    }

    override func selectAll(_ sender: Any?) {
        if let allVisible { setRange(Span(allVisible)) }
    }

    func select(from start: CGPoint, to end: CGPoint) -> Bool {
        guard let view, view.isSelectable else { return false }
        view.layoutIfNeeded()
        loadCells()
        guard !cells.isEmpty else { return false }
        let a = nearest(start)
        guard cells[a].rect.insetBy(dx: -12, dy: -12).contains(start) else { clear(); return false }
        let b = nearest(end)
        becomeFirstResponder()
        setRange(Span(cells[min(a, b)].offsets.lowerBound..<cells[max(a, b)].offsets.upperBound))
        return true
    }

    private func loadCells() {
        guard cells.isEmpty, enabled else { return }
        refresh()
    }

    // 区間ごとに文書内の座標を保存し、スクロール時は画面にかかる文字だけを再配置する。
    private func refresh() {
        let sources = surfaces?() ?? view.map { [(0, $0)] } ?? []
        let oldFirst = sections.keys.min()
        var changed = false
        for (id, source) in sources where sections[id] == nil {
            sections[id] = Self.read(source)
            changed = true
        }
        let ids = sections.keys.sorted()
        var base = 0
        cells.removeAll(keepingCapacity: true)
        if changed { content = ids.compactMap { sections[$0]?.text }.joined(separator: "\n") }
        for id in ids {
            guard let section = sections[id] else { continue }
            // 前の区間が加わると、既存の本文は追加した UTF-16 の文字数と改行分だけ後ろへずれる。
            if changed && id == oldFirst && base > 0, let fixed = anchor {
                anchor = (fixed.lowerBound + base)..<(fixed.upperBound + base)
            }
            defer { base += section.text.utf16.count + 1 }
            for (surface, (number, source)) in sources.enumerated() where number == id {
                let origin = convert(CGPoint.zero, from: source)
                let scroll = source.renderer.visibleViewportRect.origin
                // ページの境目の行は、座標の誤差で両側のページにかかる。同じ文字を二度数えない。
                let clip = bounds.intersection(CGRect(origin: origin, size: source.bounds.size)).insetBy(dx: 0.5, dy: 0.5)
                for cell in section.cells {
                    let r = cell.rect.offsetBy(dx: origin.x - scroll.x, dy: origin.y - scroll.y)
                    guard r.intersects(clip) else { continue }
                    cells.append(KumiTextCell(rect: r, vertical: cell.vertical,
                                              offsets: (base + cell.offsets.lowerBound)..<(base + cell.offsets.upperBound),
                                              surface: surface))
                }
            }
        }
    }

    static func read(_ view: KumiTextView) -> (String, [KumiTextCell]) {
        var cells: [KumiTextCell] = []
        var content = ""
        typealias Run = (start: UInt32, end: UInt32, text: String, rect: CGRect, vertical: Bool)
        var runs: [Run] = []
        view.renderer.visitSelectionRuns { start, end, text, rect, vertical in
            guard !text.isEmpty, !rect.isEmpty else { return }
            runs.append((start, end, text, rect, vertical))
        }
        // 描画では本文と縦中横が別々の配列にある。折り返しには改行を補わない。
        // 文字参照を含む段落では複数行が同じ開始位置を持つので、その中の行の順序も保つ。
        runs = runs.enumerated().sorted {
            ($0.element.start, $0.offset) < ($1.element.start, $1.offset)
        }.map(\.element)
        var map = KumiSourceMap(view.text, xhtml: view.sourceFormat == .xhtml)
        let source = view.text.unicodeScalars
        var cursor = source.startIndex
        var previous = 0
        // 原文の位置は Unicode スカラー、UIKit は表示文字列の UTF-16 単位で数える。
        var offset = 0
        for run in runs {
            let start = Int(run.start)
            var paragraph = false
            if previous < start {
                let next = source.index(cursor, offsetBy: start - previous, limitedBy: source.endIndex) ?? source.endIndex
                let gap = cells.isEmpty ? "" : String(source[cursor..<next])
                paragraph = gap.range(of: #"</(p|li|h[1-6]|div)>|<br\b"#, options: [.regularExpression, .caseInsensitive]) != nil ||
                    (!gap.contains("<") && gap.contains("\n"))
                cursor = next
                previous = start
            }
            if previous < Int(run.end) {
                cursor = source.index(cursor, offsetBy: Int(run.end) - previous, limitedBy: source.endIndex) ?? source.endIndex
                previous = Int(run.end)
            }
            let n = CGFloat(run.text.count)
            for (i, char) in run.text.enumerated() {
                var rect = run.rect
                if run.vertical {
                    rect.size.height /= n
                    rect.origin.y += CGFloat(i) * rect.height
                } else {
                    rect.size.width /= n
                    rect.origin.x += CGFloat(i) * rect.width
                }
                if i == 0 && paragraph {
                    content.append("\n")
                    offset += 1
                }
                let start = offset
                content.append(char)
                offset += char.utf16.count
                cells.append(KumiTextCell(rect: rect, vertical: run.vertical, offsets: start..<offset,
                                  source: map.range(of: char, in: run.start..<run.end)))
            }
        }
        return (content, cells)
    }

    static func rects(in view: KumiTextView, for range: Range<UInt32>) -> [CGRect] {
        lines(view.selectionCells().filter { $0.source?.overlaps(range) == true }).map(\.rect)
    }

    // 同じ行・列で隣り合う文字を一つの矩形にまとめる。
    private static func lines(_ cells: [KumiTextCell]) -> [(rect: CGRect, vertical: Bool)] {
        var lines: [(rect: CGRect, vertical: Bool)] = []
        var surface = 0
        for cell in cells {
            let box = cell.rect
            defer { surface = cell.surface }
            // 横書きの見開きでは左右のページの行が同じ高さに並ぶ。間の余白までつなげない。
            if let last = lines.last, last.vertical == cell.vertical, surface == cell.surface,
               cell.vertical ? abs(last.rect.midX - box.midX) < box.width / 2
                             : abs(last.rect.midY - box.midY) < box.height / 2 {
                lines[lines.count - 1].rect = last.rect.union(box)
            } else {
                lines.append((box, cell.vertical))
            }
        }
        return lines
    }

    private var timer: Timer?
    private var point = CGPoint.zero
    private var anchor: Range<Int>?
    private var direction: CGFloat = 0
    private var extended: Span?
    private var usesPages: Bool { view?.style.pageExtent != nil || paged }

    fileprivate func beginDrag(_ start: CGPoint) {
        endDrag()
        guard let span = selectedTextRange as? Span, !span.isEmpty else { return }
        // 片端が画面外でも、もう一方を戻して選択を短くできるよう固定端だけを残す。
        let range = span.offsets
        let first = cells.first { $0.offsets.contains(range.lowerBound) }
        let last = cells.last { $0.offsets.contains(range.upperBound - 1) }
        func distance(_ cell: KumiTextCell?) -> CGFloat {
            guard let cell else { return .infinity }
            return hypot(start.x - cell.rect.midX, start.y - cell.rect.midY)
        }
        let index = distance(first) < distance(last) ? range.upperBound - 1 : range.lowerBound
        let fixed = (content as NSString).rangeOfComposedCharacterSequence(at: index)
        anchor = fixed.lowerBound..<fixed.upperBound
    }

    fileprivate func endDrag() {
        timer?.invalidate()
        timer = nil
        direction = 0
        anchor = nil
        extended = nil
    }

    fileprivate func track(_ next: CGPoint) {
        guard let span = selectedTextRange as? Span, !span.isEmpty,
              let vertical = cells.first?.vertical else { return }
        if anchor == nil { anchor = span.offsets }
        point = next
        if extended != nil { extend() }
        let edge: CGFloat = 32
        let sign: CGFloat
        if vertical { sign = point.x < edge ? 1 : point.x > bounds.width - edge ? -1 : 0 }
        else if usesPages && point.x > bounds.width - edge { sign = 1 }
        else if usesPages && point.x < edge { sign = -1 }
        else { sign = point.y > bounds.height - edge ? 1 : point.y < edge ? -1 : 0 }
        guard sign != direction else { return }
        direction = sign
        timer?.invalidate()
        guard sign != 0 else { return }
        let timer = Timer(timeInterval: usesPages ? 0.68 : 1 / 30, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.advance() }
        }
        timer.fireDate = Date(timeIntervalSinceNow: usesPages ? 0.48 : 0.18)
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    private func advance() {
        guard window != nil, anchor != nil, let vertical = cells.first?.vertical else { endDrag(); return }
        // 連続表示は毎秒約 240 pt、ページ表示では端で待っている間だけ一枚ずつ進める。
        let amount = direction * (usesPages ? 1 : 8)
        moving = true
        defer { moving = false }
        if let move {
            guard move(amount) else { timer?.invalidate(); return }
        } else if let view {
            let scroll = view.scrollView
            let before = scroll.contentOffset
            let step = amount * CGFloat(view.style.pageExtent ?? 1)
            if vertical {
                scroll.contentOffset.x = min(max(0, scroll.contentSize.width - bounds.width), max(0, before.x - step))
            } else {
                scroll.contentOffset.y = min(max(0, scroll.contentSize.height - bounds.height), max(0, before.y + step))
            }
            guard before != scroll.contentOffset else { timer?.invalidate(); return }
            scroll.layoutIfNeeded()
        }
        refresh()
        extend()
    }

    private func extend() {
        guard let fixed = anchor, !cells.isEmpty else { return }
        let end = cells[nearest(point)].offsets
        let range = Span(min(fixed.lowerBound, end.lowerBound)..<max(fixed.upperBound, end.upperBound))
        extended = range
        setRange(range)
    }

    private func nearest(_ point: CGPoint) -> Int {
        var best = 0
        var distance = CGFloat.infinity
        for (i, cell) in cells.enumerated() {
            let box = cell.rect
            let dx = max(0, box.minX - point.x, point.x - box.maxX)
            let dy = max(0, box.minY - point.y, point.y - box.maxY)
            let score = dx * dx + dy * dy
            if score < distance { distance = score; best = i }
            if score == 0 { break }
        }
        return best
    }

    weak var inputDelegate: UITextInputDelegate?
    lazy var tokenizer: UITextInputTokenizer = UITextInputStringTokenizer(textInput: self)
    private var selection: UITextRange?
    var selectedTextRange: UITextRange? {
        get { selection }
        set { selection = extended ?? newValue }
    }
    var beginningOfDocument: UITextPosition { Position(0) }
    var endOfDocument: UITextPosition { loadCells(); return Position(content.utf16.count) }
    var hasText: Bool { loadCells(); return !content.isEmpty }
    var isEditable: Bool { false }
    var markedTextRange: UITextRange? { nil }
    var markedTextStyle: [NSAttributedString.Key: Any]?
    func insertText(_ text: String) {}
    func deleteBackward() {}
    func replace(_ range: UITextRange, withText text: String) {}
    func setMarkedText(_ markedText: String?, selectedRange: NSRange) {}
    func unmarkText() {}
    func baseWritingDirection(for position: UITextPosition, in direction: UITextStorageDirection) -> NSWritingDirection { .leftToRight }
    func setBaseWritingDirection(_ writingDirection: NSWritingDirection, for range: UITextRange) {}

    private func index(_ position: UITextPosition) -> Int {
        min((position as? Position)?.index ?? 0, content.utf16.count)
    }

    func text(in range: UITextRange) -> String? {
        guard let span = range as? Span, span.offsets.upperBound <= content.utf16.count else { return nil }
        return (content as NSString).substring(with: NSRange(span.offsets))
    }

    func textRange(from: UITextPosition, to: UITextPosition) -> UITextRange? {
        let a = index(from), b = index(to)
        return Span(min(a, b)..<max(a, b))
    }

    func position(from position: UITextPosition, offset: Int) -> UITextPosition? {
        let i = index(position)
        guard offset >= -i && offset <= content.utf16.count - i else { return nil }
        return Position(i + offset)
    }

    private func forward(_ direction: UITextLayoutDirection) -> Bool {
        direction == .down || direction == (cells.first?.vertical == true ? .left : .right)
    }

    func position(from position: UITextPosition, in direction: UITextLayoutDirection, offset: Int) -> UITextPosition? {
        guard offset != Int.min else { return nil }
        return self.position(from: position, offset: forward(direction) ? offset : -offset)
    }

    func compare(_ position: UITextPosition, to other: UITextPosition) -> ComparisonResult {
        let delta = offset(from: position, to: other)
        return delta == 0 ? .orderedSame : delta > 0 ? .orderedAscending : .orderedDescending
    }

    func offset(from: UITextPosition, to: UITextPosition) -> Int { index(to) - index(from) }

    func position(within range: UITextRange, farthestIn direction: UITextLayoutDirection) -> UITextPosition? {
        forward(direction) ? range.end : range.start
    }

    func characterRange(byExtending position: UITextPosition, in direction: UITextLayoutDirection) -> UITextRange? {
        let i = index(position) - (forward(direction) ? 0 : 1)
        guard i >= 0, i < content.utf16.count else { return nil }
        let range = (content as NSString).rangeOfComposedCharacterSequence(at: i)
        return Span(range.lowerBound..<range.upperBound)
    }

    func firstRect(for range: UITextRange) -> CGRect {
        selectionRects(for: range).first?.rect ?? caretRect(for: range.start)
    }

    func caretRect(for position: UITextPosition) -> CGRect {
        let i = index(position)
        guard let cell = cells.first(where: { $0.offsets.upperBound > i }) ?? cells.last else { return .zero }
        let r = cell.rect
        let end = i >= cell.offsets.upperBound
        return cell.vertical
            ? CGRect(x: r.minX, y: end ? r.maxY : r.minY, width: r.width, height: 2)
            : CGRect(x: end ? r.maxX : r.minX, y: r.minY, width: 2, height: r.height)
    }

    func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        guard let span = range as? Span, !span.isEmpty else { return [] }
        let lines = Self.lines(cells.filter { $0.offsets.overlaps(span.offsets) })
        guard let first = cells.first, let last = cells.last else { return [] }
        return lines.enumerated().map { i, line in
            Fragment(line.rect, vertical: line.vertical,
                     first: i == 0 && span.offsets.lowerBound >= first.offsets.lowerBound,
                     last: i == lines.count - 1 && span.offsets.upperBound <= last.offsets.upperBound)
        }
    }

    func closestPosition(to point: CGPoint) -> UITextPosition? {
        loadCells()
        guard !cells.isEmpty else { return nil }
        let cell = cells[nearest(point)]
        let after = cell.vertical ? point.y >= cell.rect.midY : point.x >= cell.rect.midX
        return Position(after ? cell.offsets.upperBound : cell.offsets.lowerBound)
    }

    func closestPosition(to point: CGPoint, within range: UITextRange) -> UITextPosition? {
        guard let p = closestPosition(to: point) else { return nil }
        return Position(min(index(range.end), max(index(range.start), index(p))))
    }

    func characterRange(at point: CGPoint) -> UITextRange? {
        loadCells()
        guard !cells.isEmpty else { return nil }
        return Span(cells[nearest(point)].offsets)
    }
}
