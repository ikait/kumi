import UIKit

/// ページの生成はスクロール中、本文の描画はその後に行われる。両方を同じ更新に集計する。
@MainActor
final class BookComparison: NSObject {
    struct Path {
        let origin: CGPoint
        let target: CGPoint
        let screen: CGFloat
        let span: CGFloat

        init?(origin: CGPoint, horizontal: Bool, reverse: Bool, limit: CGFloat, extent: CGFloat) {
            let start = horizontal ? origin.x : origin.y
            guard extent > 0, limit > 0, start >= 0, start <= limit else { return nil }
            let forward = reverse ? -start : limit - start
            let backward = reverse ? limit - start : -start
            let shift = abs(forward) >= abs(backward) ? forward : backward
            screen = extent
            span = abs(shift)
            self.origin = origin
            target = horizontal ? CGPoint(x: start + shift, y: origin.y) : CGPoint(x: origin.x, y: start + shift)
        }

        func point(at elapsed: Double, speed: ComparisonSpeed) -> CGPoint {
            let t = speed.offset(at: elapsed, extent: screen, span: span) / span
            return CGPoint(x: origin.x + (target.x - origin.x) * t, y: origin.y + (target.y - origin.y) * t)
        }
    }

    struct Result {
        let name: String
        let fps: Double
        let intervalP95: Double
        let peak: Double
        let work: Double

        let missed: Int

        init(name: String, timing: ComparisonTiming, costs: [Double]) {
            self.name = name
            fps = timing.fps
            intervalP95 = timing.p95
            missed = timing.missed
            peak = (costs.max() ?? 0) * 1000
            work = costs.reduce(0, +) * 1000
        }

        var description: String {
            String(format: "%.1f FPS　更新間隔 p95 %.1f ms\n推定フレーム落ち %d 回\n処理時間　最大 %.2f ms　合計 %.1f ms",
                   fps, intervalP95, missed, peak, work)
        }
    }

    private let body: BookViewport
    private let path: Path
    private let originalMetal: Bool
    private var link: CADisplayLink?
    private var warmup = 0
    private var lastTick: CFTimeInterval?
    private var work = 0.0
    private var timing = ComparisonTiming()
    private var budget = 0.0
    private let speed: ComparisonSpeed
    private var costs = [Double]()
    private var results = [Result]()
    // 先の描画で発生したシステムの後処理が次の測定に重なることがある。
    // 開始前に選んだ方式から測り、順序を入れ替えて比較できるようにする。
    private var measuringMetal: Bool { results.isEmpty ? originalMetal : !originalMetal }
    private var backend: String { measuringMetal ? "Metal" : "Core Graphics" }
    var status: ((String) -> Void)?
    var completion: (([Result]) -> Void)?

    init(body: BookViewport, path: Path, speed: ComparisonSpeed = ComparisonSpeed()) {
        self.speed = speed
        self.body = body
        self.path = path
        originalMetal = body.usesMetal
    }

    func start() {
        body.isUserInteractionEnabled = false
        body.onDraw = { [weak self] seconds in self?.work += seconds }
        let clock = CADisplayLink(target: self, selector: #selector(tick))
        link = clock
        clock.add(to: .main, forMode: .common)
        begin()
    }

    private func begin() {
        lastTick = nil
        timing = ComparisonTiming()
        costs.removeAll()
        warmup = 20
        status?(backend)
        body.setContentOffset(path.origin, animated: false)
        guard body.setMetal(measuringMetal) else { stop(restoreMetal: false); return }
    }

    @objc private func tick(_ clock: CADisplayLink) {
        guard body.usesMetal == measuringMetal else { stop(restoreMetal: false); return }
        if warmup > 0 {
            warmup -= 1
            if warmup > 0 { return }
        }
        if let lastTick {
            timing.append(clock.timestamp - lastTick, budget: budget)
            costs.append(work)
            if timing.elapsed >= ComparisonSpeed.duration {
                results.append(Result(name: backend + "・" + speed.label, timing: timing, costs: costs))
                if results.count == 1 { begin() } else { stop() }
                return
            }
        }
        lastTick = clock.timestamp
        budget = clock.targetTimestamp - clock.timestamp
        work = 0
        let start = CACurrentMediaTime()
        body.setContentOffset(path.point(at: timing.elapsed, speed: speed), animated: false)
        work += CACurrentMediaTime() - start
    }

    func stop(restoreMetal: Bool = true) {
        guard let link else { return }
        link.invalidate()
        self.link = nil
        body.onDraw = nil
        body.isUserInteractionEnabled = true
        body.setContentOffset(path.origin, animated: false)
        body.setMetal(restoreMetal && originalMetal)
        completion?(results.count == 2 ? results : [])
    }
}
