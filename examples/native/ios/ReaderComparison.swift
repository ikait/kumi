#if canImport(UIKit)
import UIKit

/// 更新に遅れが出ても同じ速度で進み、同じ時間の経路を比較する。
final class ReaderComparison {
    struct Result: Codable {
        let backend: String
        let draws: Int
        let screensPerSecond: Int
        let estimatedMissedFrames: Int
        let fps: Double
        let drawP95MS: Double
        let drawMaxMS: Double
        let intervalP95MS: Double
        let prefetch: ReaderPrefetchStats

        var label: String {
            String(format: "%@  %.1f FPS   落ち %d   描画 %.2f / 間隔 %.1f ms",
                   backend, fps, estimatedMissedFrames, drawP95MS, intervalP95MS)
        }
    }

    let originalDistance: CGFloat
    let originalMetal: Bool
    let size: CGSize
    let start: CGFloat
    let travel: CGFloat
    private let warmup = 20
    private let speed: ComparisonSpeed
    private let screen: CGFloat
    private var timing = ComparisonTiming()
    private var budget = 0.0
    private var durations: [Double] = []
    private var pending: Double?
    private var step = 0
    private(set) var results: [Result] = []
    var metal: Bool { results.count == 1 }
    var backend: String { metal ? "Metal" : "Core Graphics" }
    var operation: String { travel == 0 ? "静止画の再描画" : "スクロール" }

    init(_ reader: PineReader, speed: ComparisonSpeed) {
        self.speed = speed
        originalDistance = reader.distance
        originalMetal = reader.usesMetal
        size = reader.bounds.size
        screen = reader.horizontalAxis ? size.width : size.height
        travel = min(reader.limit, screen * CGFloat(speed.rate) * CGFloat(ComparisonSpeed.duration))
        start = min(reader.distance, reader.limit - travel)
    }

    func record(_ seconds: Double) { pending = seconds }

    func beginPass(_ reader: PineReader) {
        step = 0
        pending = nil
        timing = ComparisonTiming()
        durations.removeAll()
        reader.setMetal(metal)
        reader.seek(start)
        reader.redraw()
    }

    func advance(_ reader: PineReader, interval: Double, nextBudget: Double) -> Bool {
        defer { budget = nextBudget; pending = nil }
        if step < warmup {
            if pending != nil { step += 1 }
            reader.redraw()
            return false
        }
        timing.append(interval, budget: budget)
        if let pending { durations.append(pending) }
        let offset = speed.offset(at: timing.elapsed, extent: screen, span: travel)
        reader.seek(start + offset)
        reader.redraw()
        guard timing.elapsed >= ComparisonSpeed.duration else { return false }
        let p95 = durations.isEmpty ? 0 : durations.sorted()[Int(ceil(Double(durations.count) * 0.95)) - 1]
        results.append(Result(backend: backend, draws: durations.count, screensPerSecond: speed.rate,
            estimatedMissedFrames: timing.missed, fps: timing.fps, drawP95MS: p95 * 1000,
            drawMaxMS: (durations.max() ?? 0) * 1000, intervalP95MS: timing.p95, prefetch: reader.prefetchStats))
        return true
    }
}
#endif
