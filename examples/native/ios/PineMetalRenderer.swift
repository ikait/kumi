#if canImport(UIKit)
@preconcurrency import MetalKit
import PineFFI

struct ReaderPrefetchStats: Codable {
    var hits = 0
    var onDemand = 0
    var scheduleMaxMS = 0.0
    var backgroundMS = 0.0
    var backgroundMaxMS = 0.0
}

protocol MetalBook: AnyObject {
    var size: CGSize { get }
    var vertical: Bool { get }
    var pitch: CGFloat { get }
    var totalLines: Int { get }
    var lineCount: Int { get }
    func hasInk(_ index: Int) -> Bool
    func events(_ index: Int) -> [PineNativeDrawEvent]
}

@MainActor
protocol MetalSource: AnyObject {
    var bounds: CGRect { get }
    var metalBook: MetalBook? { get }
    var distance: CGFloat { get }
    var currentStop: Int { get }
    var panes: Int { get }
    var didDraw: ((Double) -> Void)? { get }
    func visible(_ body: (Int, CGRect) throws -> Void) rethrows
    func highlights(_ row: Int) -> [CGRect]
    func prefetchRows(forward: Bool, visible: Range<Int>) -> [Int]
    func metalFailed(_ surface: PineMetalRenderer)
}


// 転送と頂点データを同じフレーム用の領域に詰める。入り切らない分はコマンドが
// 完了まで保持するので、次の描画に残すバッファは最後の一つでよい。
private final class FrameStorage {
    private(set) var current: MTLBuffer?
    private var offset = 0
    private var blit: MTLBlitCommandEncoder?
    let command: MTLCommandBuffer

    init(_ command: MTLCommandBuffer, reuse: MTLBuffer?) {
        self.command = command
        current = reuse
    }

    func allocate(_ length: Int) throws -> (MTLBuffer, Int) {
        if length > (current?.length ?? 0) - offset {
            current = command.device.makeBuffer(length: max(1024 * 1024, length), options: .storageModeShared)
            offset = 0
        }
        guard let current else { throw LineAtlas.Failure.allocation }
        let start = offset
        offset += (length + 255) / 256 * 256
        return (current, start)
    }

    func upload() throws -> MTLBlitCommandEncoder {
        if let blit { return blit }
        guard let encoder = command.makeBlitCommandEncoder() else { throw LineAtlas.Failure.allocation }
        blit = encoder
        return encoder
    }

    func finishUploads() {
        blit?.endEncoding()
        blit = nil
    }
}

// 新しい行画像は同じコマンドキューで転送してから読む。前のフレームの描画中に
// CPU がテクスチャを書き換えたり、GPU の完了を同期的に待ったりしない。
private final class LineAtlas {
    enum Failure: Error { case full, allocation }
    let texture: MTLTexture
    let scale: CGFloat

    init(device: MTLDevice, scale: CGFloat, grid: RowGrid) throws {
        self.scale = scale
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .bgra8Unorm, width: grid.textureWidth, height: grid.textureHeight, mipmapped: false)
        descriptor.storageMode = .private
        descriptor.usage = .shaderRead
        guard let texture = device.makeTexture(descriptor: descriptor) else { throw Failure.allocation }
        self.texture = texture
    }

    func upload(_ tile: CGRect, frame: FrameStorage, draw: (CGContext) -> Void) throws {
        let width = Int(tile.width), height = Int(tile.height)
        let stride = Self.rowBytes(width)
        let (buffer, offset) = try frame.allocate(stride * height)
        try Self.paint(width: width, height: height, scale: scale, buffer: buffer, offset: offset, draw: draw)
        try copy(tile, from: buffer, offset: offset, frame: frame)
    }

    static func rowBytes(_ width: Int) -> Int { (width * 4 + 63) / 64 * 64 }

    static func paint(width: Int, height: Int, scale: CGFloat, buffer: MTLBuffer, offset: Int,
                      draw: (CGContext) -> Void) throws {
        let stride = Self.rowBytes(width)
        guard let context = CGContext(data: buffer.contents().advanced(by: offset), width: width, height: height,
                bitsPerComponent: 8, bytesPerRow: stride, space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue)
        else { throw Failure.allocation }
        context.clear(CGRect(x: 0, y: 0, width: width, height: height))
        context.translateBy(x: 0, y: CGFloat(height))
        context.scaleBy(x: scale, y: -scale)
        UIGraphicsPushContext(context)
        draw(context)
        UIGraphicsPopContext()
    }

    func copy(_ tile: CGRect, from buffer: MTLBuffer, offset: Int, frame: FrameStorage) throws {
        let width = Int(tile.width), height = Int(tile.height)
        let stride = Self.rowBytes(width)
        try frame.upload().copy(from: buffer, sourceOffset: offset, sourceBytesPerRow: stride,
            sourceBytesPerImage: stride * height, sourceSize: MTLSize(width: width, height: height, depth: 1),
            to: texture, destinationSlice: 0, destinationLevel: 0,
            destinationOrigin: MTLOrigin(x: Int(tile.minX), y: Int(tile.minY), z: 0))
    }
}

// 座標と UV はピクセル単位。Metal 側の Quad と同じ並びで渡す。
private struct Quad {
    var box: SIMD4<Float>
    var tile: SIMD4<Float>
    var clip: SIMD4<Float>
    var color: SIMD4<Float>
}

private extension CGRect {
    var vector: SIMD4<Float> { SIMD4(Float(minX), Float(minY), Float(width), Float(height)) }
}

// ビューやアトラスはメインスレッドだけが操作する。バックグラウンドには
// 確定した文字と座標・描画属性を渡し、行ごとに独立した転送領域に描く。
private struct LineInk {
    let text: String
    let rect: CGRect
    let attributes: [NSAttributedString.Key: Any]
    let vertical: Bool
    let centered: Bool

    func draw(in context: CGContext, measurements: PineNativeVerticalText.Measurements) {
        if vertical {
            let layout = PineNativeVerticalText.layout(text, height: rect.height, attributes: attributes,
                                                       measurements: measurements)
            PineNativeVerticalText.draw(layout, in: rect, attributes: attributes, context: context)
        } else {
            PineNativeTextView.drawHorizontalText(text, in: rect, attributes: attributes, centered: centered)
        }
    }
}

@MainActor
private final class PendingRow {
    var buffer: MTLBuffer?
}

// 先読みと実描画で同じ区画を判定する。章が丸ごと入るときだけ繰り返し部分を共有する。
private struct RowGrid {
    let width: Int
    let height: Int
    let columns: Int
    let capacity: Int
    let count: Int

    let textureWidth: Int
    let textureHeight: Int

    init(book: MetalBook, scale: CGFloat) throws {
        width = max(1, Int(ceil((book.vertical ? book.pitch : book.size.width) * scale)))
        height = max(1, Int(ceil((book.vertical ? book.size.height : book.pitch) * scale)))
        // 縦長の列でも余った領域が大きくならないよう、長辺から区画数を決める。
        // 画像は BGRA の4バイトなので、総画素数の上限を32 MiB分にする。
        let pixels = 4096 * 2048
        let rows: Int
        if book.vertical {
            rows = 4096 / height
            guard rows > 0 else { throw LineAtlas.Failure.full }
            columns = min(4096, pixels / (rows * height)) / width
        } else {
            columns = 4096 / width
            guard columns > 0 else { throw LineAtlas.Failure.full }
            rows = min(4096, pixels / (columns * width)) / height
        }
        capacity = columns * rows
        guard capacity > 0 else { throw LineAtlas.Failure.full }
        textureWidth = columns * width
        textureHeight = rows * height
        count = book.lineCount
    }

    func slot(_ row: Int) -> Int { row % min(count, capacity) }
}

// Core Text の計測値を参照するのはこの直列キューの仕事だけに限定する。
private final class LineWorker: @unchecked Sendable {
    private let queue = DispatchQueue(label: "dev.pine.demo.rows", qos: .userInitiated)
    private let measurements = PineNativeVerticalText.Measurements()

    func schedule(_ draw: @escaping @Sendable (PineNativeVerticalText.Measurements) -> Void) {
        queue.async { draw(self.measurements) }
    }
}

@MainActor
private final class MetalChapter {
    private let atlas: LineAtlas
    private let grid: RowGrid
    private let sink = PineNativeTextView()
    private let worker = LineWorker()
    private struct StyleKey: Hashable {
        let family: String
        let size: CGFloat
        let weight: UInt16
        let color: UInt32
    }
    private var styles: [StyleKey: [NSAttributedString.Key: Any]] = [:]
    private var cachedRows: [Int: Int] = [:]
    private var pending: [Int: PendingRow] = [:]
    private var previousDistance: CGFloat?
    private var forward = true
    private var lastWindow: Range<Int>?
    private var lastStop = -1
    var stats = ReaderPrefetchStats()
    weak var book: MetalBook?
    var texture: MTLTexture { atlas.texture }
    var scale: CGFloat { atlas.scale }

    init(_ book: MetalBook, device: MTLDevice, scale: CGFloat) throws {
        self.book = book
        grid = try RowGrid(book: book, scale: scale)
        atlas = try LineAtlas(device: device, scale: scale, grid: grid)
    }

    // 先読みの予約時に同じフォントと色の辞書を文字列ごとに作り直さない。
    private func attributes(_ family: String, _ size: CGFloat, _ weight: UInt16, _ color: UInt32)
        -> [NSAttributedString.Key: Any] {
        let key = StyleKey(family: family, size: size, weight: weight, color: color)
        if let style = styles[key] { return style }
        let style = sink.textAttributes(fontFamily: family, fontSize: size, fontWeight: weight, colorRgba: color)
        styles[key] = style
        return style
    }

    private func ink(_ events: [PineNativeDrawEvent]) -> [LineInk] {
        var result = [LineInk]()
        result.reserveCapacity(events.count)
        for event in events {
            switch event {
            case .textRun(let t):
                let rect = CGRect(x: CGFloat(t.x), y: CGFloat(t.y), width: CGFloat(t.width), height: CGFloat(t.height))
                result.append(LineInk(text: t.text, rect: rect,
                    attributes: attributes(t.fontFamily, CGFloat(t.fontSize), t.fontWeight, t.colorRgba),
                    vertical: PineNativeVerticalText.isVertical(writingMode: t.writingMode), centered: false))
            case .inlineAtom(let a):
                let rect = CGRect(x: CGFloat(a.x), y: CGFloat(a.y), width: CGFloat(a.width), height: CGFloat(a.height))
                let vertical = PineNativeVerticalText.isVertical(writingMode: a.writingMode)
                result.append(LineInk(text: a.text, rect: rect,
                    attributes: attributes(a.fontFamily, CGFloat(a.fontSize), a.fontWeight, a.colorRgba),
                    vertical: vertical && a.kind != UInt32(PINE_INLINE_ATOM_TATE_CHU_YOKO), centered: vertical))
            case .ruby(let ruby):
                let vertical = PineNativeVerticalText.isVertical(writingMode: ruby.writingMode)
                let box = CGRect(x: CGFloat(ruby.rubyX), y: CGFloat(ruby.rubyY),
                                 width: CGFloat(ruby.rubyWidth), height: CGFloat(ruby.rubyHeight))
                let length = vertical ? box.height : box.width
                let size = min(vertical ? box.width : box.height, length / CGFloat(max(1, ruby.text.count)))
                guard size > 0 else { continue }
                result.append(LineInk(text: ruby.text, rect: box,
                    attributes: attributes(ruby.fontFamily, size, ruby.fontWeight, ruby.colorRgba),
                    vertical: vertical, centered: true))
            case .image: break
            }
        }
        return result
    }

    private func translation(_ index: Int, book: MetalBook) -> CGPoint {
        let offset = CGFloat(index) * book.pitch
        return book.vertical ? CGPoint(x: book.pitch - book.size.width + offset, y: 0)
                             : CGPoint(x: 0, y: -offset)
    }

    private func scheduleRows(_ targets: [Int], book: MetalBook) {
        let width = grid.width, height = grid.height
        let bytes = LineAtlas.rowBytes(width) * height
        // 長い章やジャンプの連続でも、準備中の行画像は合計16 MiBまでにする。
        let limit = (16 * 1024 * 1024) / bytes
        var wanted = [Int: PendingRow]()
        for row in targets {
            guard wanted.count < limit else { break }
            let index = row % book.lineCount
            let slot = grid.slot(row)
            guard cachedRows[slot] != index, wanted[index] == nil,
                  book.hasInk(index) else { continue }
            if let job = pending[index] { wanted[index] = job; continue }
            let runs = ink(book.events(index))
            let job = PendingRow()
            wanted[index] = job
            let shift = translation(index, book: book)
            let device = texture.device, scale = self.scale
            // 古い位置の仕事は辞書から外れた時点で無効になる。遅れた完了通知が
            // 同じ行番号の新しい仕事や表示中の画像を上書きしないようにする。
            worker.schedule { [weak self, weak job] measurements in
                guard job != nil else { return }
                let start = CACurrentMediaTime()
                guard let buffer = device.makeBuffer(length: bytes, options: .storageModeShared) else { return }
                do {
                    try LineAtlas.paint(width: width, height: height, scale: scale, buffer: buffer, offset: 0) { ctx in
                        ctx.translateBy(x: shift.x, y: shift.y)
                        for run in runs { run.draw(in: ctx, measurements: measurements) }
                    }
                } catch { return }
                let elapsed = CACurrentMediaTime() - start
                DispatchQueue.main.async { [weak self, weak job] in
                    if let self {
                        self.stats.backgroundMS += elapsed * 1000
                        self.stats.backgroundMaxMS = max(self.stats.backgroundMaxMS, elapsed * 1000)
                    }
                    job?.buffer = buffer
                }
            }
        }
        pending = wanted
    }

    // 行送りが一定なので、画面を過ぎた行の場所を巡回して使う。
    private func lineTile(_ row: Int, book: MetalBook, frame: FrameStorage,
                          visibleSlots: inout Set<Int>) throws -> CGRect {
        let width = grid.width, height = grid.height, columns = grid.columns
        let index = row % book.lineCount
        let slot = grid.slot(row)
        if grid.count > grid.capacity && !visibleSlots.insert(slot).inserted { throw LineAtlas.Failure.full }
        let tile = CGRect(x: slot % columns * width, y: slot / columns * height, width: width, height: height)
        if cachedRows[slot] != index {
            if let buffer = pending.removeValue(forKey: index)?.buffer {
                try atlas.copy(tile, from: buffer, offset: 0, frame: frame)
                stats.hits += 1
            } else {
                // 急なジャンプや準備中の行では先読みを待たず、その場で描く。
                if lastWindow != nil { stats.onDemand += 1 }
                let shift = translation(index, book: book)
                try atlas.upload(tile, frame: frame) { context in
                    context.translateBy(x: shift.x, y: shift.y)
                    for event in book.events(index) {
                        switch event {
                        case .textRun(let run): sink.drawTextRun(run)
                        case .inlineAtom(let atom): sink.drawInlineAtom(atom)
                        case .ruby(let ruby): sink.drawRuby(ruby)
                        case .image: break
                        }
                    }
                }
            }
            cachedRows[slot] = index
        }
        return tile
    }

    func frame(_ reader: MetalSource, frame: FrameStorage) throws -> [Quad] {
        defer { frame.finishUploads() }
        guard let book else { return [] }
        let pixels = CGAffineTransform(scaleX: scale, y: scale)
        var result: [Quad] = []
        var visibleSlots = Set<Int>()
        var first = book.totalLines, end = 0
        try reader.visible { row, box in
            first = min(first, row)
            end = row + 1
            let index = row % book.lineCount
            guard book.hasInk(index) else { return }
            let clip = box.applying(pixels).vector
            let highlights = reader.highlights(row)
            if !highlights.isEmpty {
                let shift = translation(index, book: book)
                for hit in highlights {
                    let area = hit.offsetBy(dx: box.minX + shift.x, dy: box.minY + shift.y).applying(pixels)
                    result.append(Quad(box: area.vector, tile: .zero, clip: clip, color: SIMD4(0.74, 0.916, 0.932, 1)))
                }
            }
            let tile = try lineTile(row, book: book, frame: frame, visibleSlots: &visibleSlots)
            let area = SIMD4(clip.x, clip.y, Float(tile.width), Float(tile.height))
            result.append(Quad(box: area, tile: tile.vector, clip: clip, color: .one))
        }
        if first < end {
            let distance = reader.distance
            let heading = previousDistance.map { $0 == distance ? forward : distance > $0 } ?? true
            previousDistance = distance
            let window = first..<end
            let stop = reader.panes > 0 ? reader.currentStop : 0
            if window != lastWindow || heading != forward || stop != lastStop {
                lastWindow = window
                lastStop = stop
                forward = heading
                let start = CACurrentMediaTime()
                let targets = reader.prefetchRows(forward: forward, visible: window)
                scheduleRows(targets, book: book)
                stats.scheduleMaxMS = max(stats.scheduleMaxMS, (CACurrentMediaTime() - start) * 1000)
            }
        }
        if reader.panes == 2 {
            let area = CGRect(x: reader.bounds.width / 2, y: 0, width: 0.5, height: reader.bounds.height)
                .applying(pixels).vector
            result.append(Quad(box: area, tile: .zero, clip: area, color: SIMD4(0.88, 0.88, 0.88, 1)))
        }
        return result
    }
}

// 静止中に独自の描画ループを回さず、スクロールと選択の更新に合わせて描画する。
final class PineMetalRenderer: MTKView {
    private weak var reader: MetalSource?
    private var chapter: MetalChapter?
    private let queue: MTLCommandQueue
    private let pipeline: MTLRenderPipelineState
    private var available: [MTLBuffer] = []
    var prefetchStats: ReaderPrefetchStats { chapter?.stats ?? ReaderPrefetchStats() }

    // 文庫はページごとに描画ビューが入れ替わる。同じシェーダーを毎回コンパイルしない。
    nonisolated private static let sharedPipeline: MTLRenderPipelineState? = {
        guard let device = MTLCreateSystemDefaultDevice() else { return nil }
        do {
            let library = try device.makeLibrary(source: shader, options: nil)
            let descriptor = MTLRenderPipelineDescriptor()
            descriptor.vertexFunction = library.makeFunction(name: "place")
            descriptor.fragmentFunction = library.makeFunction(name: "ink")
            let color = descriptor.colorAttachments[0]!
            color.pixelFormat = .bgra8Unorm
            color.isBlendingEnabled = true
            color.sourceRGBBlendFactor = .one
            color.sourceAlphaBlendFactor = .one
            color.destinationRGBBlendFactor = .oneMinusSourceAlpha
            color.destinationAlphaBlendFactor = .oneMinusSourceAlpha
            return try device.makeRenderPipelineState(descriptor: descriptor)
        } catch {
            NSLog("Pine Metal: %@", error.localizedDescription)
            return nil
        }
    }()

    // 同じ区間のページは転送先も共有する。別ページの読み取り前に同じ領域が
    // 上書きされないよう、転送と描画の順番を一つのキューで保証する。
    nonisolated private static let sharedQueue = sharedPipeline?.device.makeCommandQueue()

    // 初回だけシェーダーのコンパイルに数百 ms かかることがある。
    // 計測画面を開くまで開始せず、開くアニメーションや本文の操作も止めない。
    static func prepare() async -> Bool {
        await Task.detached(priority: .userInitiated) { sharedQueue != nil }.value
    }

    static func make(reader: MetalSource, sharing other: PineMetalRenderer? = nil) -> PineMetalRenderer? {
        guard let pipeline = sharedPipeline, let queue = sharedQueue else { return nil }
        let view = PineMetalRenderer(reader, queue: queue, pipeline: pipeline)
        if let chapter = other?.chapter, chapter.book === reader.metalBook {
            view.chapter = chapter
        }
        return view
    }

    private init(_ reader: MetalSource, queue: MTLCommandQueue, pipeline: MTLRenderPipelineState) {
        self.reader = reader
        self.queue = queue
        self.pipeline = pipeline
        super.init(frame: .zero, device: queue.device)
        isPaused = true
        enableSetNeedsDisplay = true
        isUserInteractionEnabled = false
        accessibilityElementsHidden = true
        clearColor = MTLClearColorMake(1, 1, 1, 1)
    }

    required init(coder: NSCoder) { fatalError() }

    override func draw(_ rect: CGRect) {
        guard let reader, let book = reader.metalBook, window != nil, !bounds.isEmpty else { return }
        let start = CACurrentMediaTime()
        do {
            try render(reader, book)
            reader.didDraw?(CACurrentMediaTime() - start)
        } catch {
            NSLog("Pine Metal frame: %@", String(describing: error))
            fail()
        }
    }

    private func fail() {
        // 描画コールバック内でビュー階層を変更しない。
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.reader?.metalFailed(self)
        }
    }

    private func render(_ reader: MetalSource, _ book: MetalBook) throws {
        let scale = contentScaleFactor
        if chapter?.book !== book || chapter?.scale != scale {
            chapter = try MetalChapter(book, device: queue.device, scale: scale)
        }
        guard let chapter, let command = queue.makeCommandBuffer() else { throw LineAtlas.Failure.allocation }
        let frame = FrameStorage(command, reuse: available.popLast())
        let quads = try chapter.frame(reader, frame: frame)
        let vertices: (MTLBuffer, Int)? = try quads.withUnsafeBytes { bytes in
            guard !bytes.isEmpty, let data = bytes.baseAddress else { return nil }
            let (buffer, offset) = try frame.allocate(bytes.count)
            buffer.contents().advanced(by: offset).copyMemory(from: data, byteCount: bytes.count)
            return (buffer, offset)
        }
        guard let pass = currentRenderPassDescriptor, let drawable = currentDrawable,
              let encoder = command.makeRenderCommandEncoder(descriptor: pass) else {
            throw LineAtlas.Failure.allocation
        }
        if let (buffer, offset) = vertices {
            var size = SIMD2<Float>(Float(drawable.texture.width), Float(drawable.texture.height))
            encoder.setRenderPipelineState(pipeline)
            encoder.setVertexBuffer(buffer, offset: offset, index: 0)
            encoder.setVertexBytes(&size, length: MemoryLayout.size(ofValue: size), index: 1)
            encoder.setFragmentTexture(chapter.texture, index: 0)
            encoder.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4, instanceCount: quads.count)
        }
        encoder.endEncoding()
        if presentsWithTransaction {
            // 帯を入れ替えると同時にビューの原点も変わる。古い画像だけが
            // 新しい座標で一瞬表示されないよう、同じ画面更新で反映する。
            submit(frame)
            command.waitUntilScheduled()
            drawable.present()
        } else {
            command.present(drawable)
            submit(frame)
        }
    }

    private func submit(_ frame: FrameStorage) {
        let command = frame.command
        // 上書きは GPU の読み取り完了後だけ許可する。遅れたフレームを待って UI を止めない。
        command.addCompletedHandler { [weak self, reusable = frame.current] buffer in
            DispatchQueue.main.async {
                guard let self else { return }
                if buffer.status == .error {
                    NSLog("Pine Metal command: %@", String(describing: buffer.error))
                    self.reader?.metalFailed(self)
                } else if let reusable, self.available.count < 3 {
                    self.available.append(reusable)
                }
            }
        }
        command.commit()
    }

    // swiftc 単独で組み立てる画面テストでも、Xcode と同じシェーダーを使う。
    nonisolated private static let shader = """
    #include <metal_stdlib>
    using namespace metal;
    struct Quad { float4 box, tile, bounds, color; };
    struct Vertex { float4 position [[position]]; float2 uv; float4 color; };
    vertex Vertex place(uint v [[vertex_id]], uint i [[instance_id]],
                        const device Quad *quads [[buffer(0)]], constant float2 &size [[buffer(1)]]) {
        Quad q = quads[i];
        float2 corner = float2(v & 1, v >> 1);
        float2 origin = round(q.box.xy);
        float2 p = clamp(origin + corner * q.box.zw, q.bounds.xy, q.bounds.xy + q.bounds.zw);
        Vertex out;
        out.position = float4(p / size * float2(2, -2) + float2(-1, 1), 0, 1);
        out.uv = q.tile.z == 0 ? float2(-1) : q.tile.xy + p - origin;
        out.color = q.color;
        return out;
    }
    fragment float4 ink(Vertex in [[stage_in]], texture2d<float, access::read> atlas [[texture(0)]]) {
        return in.uv.x < 0 ? in.color : atlas.read(uint2(in.uv));
    }
    """
}
#endif
