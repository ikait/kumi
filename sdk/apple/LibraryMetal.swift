import MetalKit

// 文庫は行送りや改ページ位置が一定とは限らない。組版結果を帯状に区切り、
// 境界に掛かる字形は両方の帯に描いて、それぞれの画像の端で切る。
private final class LibraryStrips: MetalBook {
    let size: CGSize
    let vertical: Bool
    let pitch: CGFloat
    private var strips: [[PineNativeDrawEvent]]
    var totalLines: Int { strips.count }
    var lineCount: Int { strips.count }
    func hasInk(_ index: Int) -> Bool { !strips[index].isEmpty }
    func events(_ index: Int) -> [PineNativeDrawEvent] { strips[index] }

    init(size: CGSize, vertical: Bool, length: CGFloat, events: [PineNativeDrawEvent]) throws {
        self.size = size
        self.vertical = vertical
        pitch = 96
        strips = Array(repeating: [], count: max(1, Int(ceil(length / pitch))))
        for event in events {
            let start, span, margin: CGFloat
            switch event {
            case .textRun(let run):
                start = CGFloat(vertical ? run.x : run.y)
                span = CGFloat(vertical ? run.width : run.height)
                margin = CGFloat(run.fontSize)
            case .inlineAtom(let atom):
                start = CGFloat(vertical ? atom.x : atom.y)
                span = CGFloat(vertical ? atom.width : atom.height)
                margin = CGFloat(atom.fontSize)
            case .ruby(let r):
                start = CGFloat(vertical ? r.rubyX : r.rubyY)
                span = CGFloat(vertical ? r.rubyWidth : r.rubyHeight)
                margin = CGFloat(r.fontSize)
            case .image:
                throw CocoaError(.featureUnsupported)
            }
            let offset = vertical ? size.width - start - span : start
            let first = max(0, Int(floor((offset - margin) / pitch)))
            let last = min(strips.count - 1, Int(floor((offset + span + margin) / pitch)))
            if first <= last {
                for slot in first...last { strips[slot].append(event) }
            }
        }
    }
}

@MainActor
final class LibraryMetalSource: MetalSource {
    weak var text: PineNativeTextView?
    private var strips: LibraryStrips
    private var generation: UInt64
    private let paged: Bool
    private(set) var view: PineMetalRenderer?
    var bounds: CGRect { text?.bounds ?? .zero }
    var metalBook: MetalBook? { strips }
    var currentStop: Int { 0 }
    var panes: Int { paged ? 1 : 0 }
    var didDraw: ((Double) -> Void)? { text?.onDemoDraw }
    private var stripOrigin: CGFloat?
    var distance: CGFloat {
        if let stripOrigin { return stripOrigin }
        guard let text else { return 0 }
        return strips.vertical ? -text.viewportOrigin.x : text.viewportOrigin.y
    }

    private static func makeStrips(_ text: PineNativeTextView, vertical: Bool) throws -> LibraryStrips {
        let region = text.visibleViewportRect.size
        let length = vertical ? region.width + text.demoOverflow : max(region.height, text.contentHeight)
        return try LibraryStrips(size: region, vertical: vertical, length: length, events: text.demoEvents())
    }

    init(_ text: PineNativeTextView, vertical: Bool, paged: Bool, sharing other: LibraryMetalSource?) throws {
        self.text = text
        self.paged = paged
        generation = text.layoutGenerationValue
        if paged, let other, other.paged, other.generation == other.text?.layoutGenerationValue,
           other.strips.size == text.visibleViewportRect.size, other.strips.vertical == vertical {
            strips = other.strips
        } else {
            strips = try Self.makeStrips(text, vertical: vertical)
        }
        guard let surface = PineMetalRenderer.make(reader: self, sharing: other?.view) else {
            throw CocoaError(.featureUnsupported)
        }
        surface.isOpaque = false
        surface.backgroundColor = .clear
        surface.clearColor = MTLClearColorMake(0, 0, 0, 0)
        surface.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view = surface
        surface.frame = text.bounds
        if strips.vertical && !paged {
            surface.frame.size.width += strips.pitch
            surface.presentsWithTransaction = true
            scroll()
        }
        // UIKit の選択ハンドルとハイライトを本文より前に保つ。
        text.insertSubview(surface, at: 0)
    }

    func scroll() {
        guard let text, let view else { return }
        guard strips.vertical && !paged else {
            view.setNeedsDisplay()
            return
        }
        // 画面の左に一帯分を余分に用意し、同じ帯の中では画像を動かすだけにする。
        // 右端に揃えた原点で切り替えると、戻る方向でも同じ帯を再利用できる。
        let start = -text.viewportOrigin.x
        let pitch = strips.pitch
        let origin = floor(start / pitch) * pitch
        view.center.x = text.bounds.midX + start - origin - pitch / 2
        if stripOrigin != origin {
            stripOrigin = origin
            view.setNeedsDisplay()
        }
    }

    func refresh() {
        guard let text, let view else { return }
        if generation != text.layoutGenerationValue {
            do {
                strips = try Self.makeStrips(text, vertical: strips.vertical)
                generation = text.layoutGenerationValue
            } catch { metalFailed(view); return }
            view.setNeedsDisplay()
        }
    }

    func visible(_ body: (Int, CGRect) throws -> Void) rethrows {
        let start = distance
        let size = view?.bounds.size ?? strips.size
        let pitch = strips.pitch
        let first = max(0, Int(floor(start / pitch)))
        let end = min(strips.totalLines, Int(ceil((start + (strips.vertical ? size.width : size.height)) / pitch)))
        guard first < end else { return }
        for i in first..<end {
            let offset = CGFloat(i) * pitch - start
            let box = strips.vertical
                ? CGRect(x: size.width - offset - pitch, y: 0, width: pitch, height: size.height)
                : CGRect(x: 0, y: offset, width: size.width, height: pitch)
            try body(i, box)
        }
    }

    func highlights(_ row: Int) -> [CGRect] { [] }

    func prefetchRows(forward: Bool, visible: Range<Int>) -> [Int] {
        // ページ境界が帯の途中にある場合、重なる部分は既に表示している。
        let extent = strips.vertical ? strips.size.width : strips.size.height
        let count = paged ? Int(ceil(extent / strips.pitch)) : 2
        if forward { return Array(visible.upperBound..<min(strips.totalLines, visible.upperBound + count)) }
        return Array((max(0, visible.lowerBound - count)..<visible.lowerBound).reversed())
    }

    func metalFailed(_ surface: PineMetalRenderer) {
        guard let text, text.librarySurface === self, view === surface else { return }
        text.clearDemoMetal()
        text.onDemoMetalFailure?()
    }
}

extension PineNativeTextView {
    @_spi(PineDeveloper) public static func prepareDemoMetal() async -> Bool {
        await PineMetalRenderer.prepare()
    }

    func clearDemoMetal() {
        librarySurface?.view?.removeFromSuperview()
        librarySurface = nil
        setNeedsDisplay()
    }

    @_spi(PineDeveloper) public func setDemoMetal(_ enabled: Bool, vertical: Bool, paged: Bool,
                                                   sharingSection other: PineNativeTextView? = nil) throws {
        guard enabled != (librarySurface != nil) else { return }
        if enabled {
            librarySurface = try LibraryMetalSource(self, vertical: vertical, paged: paged, sharing: other?.librarySurface)
            setNeedsDisplay()
        } else {
            clearDemoMetal()
        }
    }
}
