import MetalKit
import UIKit

enum PageEffect: String, CaseIterable {
    case slide, curl, none
    static let titles = ["スライド", "紙めくり", "なし"]
    static func load() -> Self {
        Self(rawValue: UserDefaults.standard.string(forKey: "pageEffect") ?? "") ?? .slide
    }
}

// 折り目の手前は次ページが見える透明な領域。裏面は円筒を投影した帯として
// 逆算し、表の印刷を薄く透かす。右からめくるときも表の文字は反転させない。
private let pageShader = """
#include <metal_stdlib>
using namespace metal;
struct Vertex { float4 position [[position]]; float2 uv; };
vertex Vertex pageVertex(uint id [[vertex_id]]) {
    float2 p = float2(id == 1 ? 2 : 0, id == 2 ? 2 : 0);
    return { float4(p.x * 2 - 1, 1 - p.y * 2, 0, 1), p };
}
fragment float4 pageFragment(Vertex v [[stage_in]], texture2d<float> page [[texture(0)]],
                             texture2d<float> back [[texture(1)]],
                             constant float4 &args [[buffer(0)]], constant float &spine [[buffer(1)]]) {
    constexpr sampler samplePage(filter::linear, address::clamp_to_edge);
    float2 uv = v.uv;
    bool right = args.y > 0;
    float x = right ? uv.x : 1 - uv.x;
    float shade = 1;
    int sheets = int(args.z);
    if (spine > 0) {
        // 見開きの紙は中央で綴じられている。折り目は綴じ目を越えず、折り返した裏には
        // 移動先のページを、綴じ目の反対側へ開き終わったときの位置に合わせて描く。
        float bound = right ? spine : 1 - spine;
        bool landed = x >= bound;
        for (int n = 0; n < sheets; n++) {
            // めくる前の側では最初の紙が、めくった先では最後の紙が一番上に重なる。
            int i = landed ? sheets - 1 - n : n;
            float t = saturate(args.x * (1 + 0.24 * (sheets - 1)) - 0.24 * i);
            float arc = sin(t * M_PI_F);
            float fold = min(bound, bound * t + (0.04 + 0.04 * (1 - 2 * uv.y)) * arc);
            float edge = fold * 2;
            if (x < fold) {
                shade *= 1 - 0.30 * arc * smoothstep(fold - 0.10, fold, x);
                continue;
            }
            if (x < edge) {
                float s = 2 * bound - edge + x;
                float3 ink = back.sample(samplePage, float2(right ? s : 1 - s, uv.y)).rgb;
                float u = (x - fold) / max(0.0001, fold);
                float light = 1 - arc * (0.34 * pow(1 - u, 7.0) + 0.05 * u);
                return float4((ink * light + 0.10 * arc * pow(sin(M_PI_F * saturate(u * 2)), 2.0) * (1 - args.w)) * shade, 1);
            }
            shade *= 1 - 0.26 * arc * (1 - smoothstep(edge, edge + 0.05, x));
            if (!landed) return float4(page.sample(samplePage, uv).rgb * shade, 1);
        }
        if (landed) return float4(page.sample(samplePage, uv).rgb * shade, 1);
        return float4(0, 0, 0, 1 - shade);
    }
    for (int i = 0; i < sheets; i++) {
        float t = saturate(args.x * (1 + 0.24 * (sheets - 1)) - 0.24 * i);
        if (t >= 1) continue;
        float arc = sin(t * M_PI_F);
        float fold = t + (0.12 + 0.10 * (1 - 2 * uv.y)) * arc;
        float width = max(0.0001, 0.32 * arc);
        float u = (x - fold) / width + 1;
        if (u >= 1) return float4(page.sample(samplePage, uv).rgb * shade, 1);
        if (u >= 0) {
            float s = fold - (1 - asin(u) * (2 / M_PI_F)) * width * 1.5;
            float3 ink = page.sample(samplePage, float2(right ? s : 1 - s, uv.y)).rgb;
            float3 paper = mix(float3(args.w), ink, 0.16);
            float light = 0.76 + 0.24 * smoothstep(0.0, 0.6, u) - 0.34 * pow(u, 14.0);
            return float4((paper * light + 0.12 * sin(M_PI_F * u)) * shade, 1);
        }
        shade *= 1 - 0.32 * smoothstep(-0.36, 0.0, u);
    }
    return float4(0, 0, 0, 1 - shade);
}
"""

private final class PagePipeline {
    let device: MTLDevice
    let queue: MTLCommandQueue
    let state: MTLRenderPipelineState

    init?() {
        guard let gpu = MTLCreateSystemDefaultDevice(), let commands = gpu.makeCommandQueue(),
              let library = try? gpu.makeLibrary(source: pageShader, options: nil) else { return nil }
        let descriptor = MTLRenderPipelineDescriptor()
        descriptor.vertexFunction = library.makeFunction(name: "pageVertex")
        descriptor.fragmentFunction = library.makeFunction(name: "pageFragment")
        descriptor.colorAttachments[0].pixelFormat = .bgra8Unorm
        guard let pipeline = try? gpu.makeRenderPipelineState(descriptor: descriptor) else { return nil }
        device = gpu
        queue = commands
        state = pipeline
    }
    static let shared = PagePipeline()
}

final class PageCurl: MTKView {
    private let pipeline: PagePipeline
    private var page: MTLTexture?
    private var back: MTLTexture?
    // 綴じ目の横位置。画面の幅を 1 とし、単ページでは 0。
    private var spine: Float = 0
    private var parameters = SIMD4<Float>()
    private var link: CADisplayLink?
    private var started: CFTimeInterval = 0
    private var duration = 0.0

    static func prepare() {
        DispatchQueue.global(qos: .userInitiated).async { _ = PagePipeline.shared }
    }

    init?(size: CGSize) {
        guard let pipeline = PagePipeline.shared else { return nil }
        self.pipeline = pipeline
        super.init(frame: CGRect(origin: .zero, size: size), device: pipeline.device)
        isOpaque = false
        backgroundColor = .clear
        clearColor = MTLClearColorMake(0, 0, 0, 0)
        isUserInteractionEnabled = false
        // 本文のスクロールと紙を同じ画面更新で合成する。別々に提示すると、
        // フッター側の折り目だけが前のフレームに取り残されることがある。
        presentsWithTransaction = true
        isPaused = true
        enableSetNeedsDisplay = false
    }
    required init(coder: NSCoder) { fatalError() }

    func capture(in view: UIView, right: Bool, sheets: Int, spread: Bool = false, drawText: () -> Void) -> Bool {
        stop()
        guard let container = view.superview, !container.bounds.isEmpty,
              let texture = self.texture(of: view, in: container, drawText: drawText) else { return false }
        page = texture
        spine = spread ? Float((view.convert(view.bounds, to: container).midX - frame.minX) / frame.width) : 0
        parameters = SIMD4(0, right ? 1 : 0, Float(sheets), view.traitCollection.userInterfaceStyle == .dark ? 0 : 1)
        container.insertSubview(self, aboveSubview: view)
        return true
    }

    /// 見開きの紙の裏に見える、移動先の画面を渡す。
    func captureBack(in view: UIView, drawText: () -> Void) -> Bool {
        guard let container = superview, let texture = self.texture(of: view, in: container, drawText: drawText) else { return false }
        back = texture
        return true
    }

    private func texture(of view: UIView, in container: UIView, drawText: () -> Void) -> MTLTexture? {
        frame = container.bounds
        let body = view.convert(view.bounds, to: container).offsetBy(dx: -frame.minX, dy: -frame.minY)
        let format = UIGraphicsImageRendererFormat()
        format.opaque = true
        format.scale = min(2, view.traitCollection.displayScale)
        let image = UIGraphicsImageRenderer(size: bounds.size, format: format).image { context in
            UIColor.systemBackground.setFill()
            context.fill(bounds)
            // 紙の余白に隣のページの文字が漏れないよう、本文だけ組版時の矩形で切り取る。
            context.cgContext.clip(to: body)
            context.cgContext.translateBy(x: body.minX, y: body.minY)
            drawText()
        }
        guard let cg = image.cgImage else { return nil }
        return try? MTKTextureLoader(device: pipeline.device).newTexture(cgImage: cg, options: [.SRGB: false])
    }

    func show(_ fraction: CGFloat) {
        guard let view = superview else { return }
        frame = view.bounds
        parameters.x = Float(fraction)
        // MTKView は draw() の終了時に描画先を返却する。提示済みのバッファへの
        // 再描画ではスクロール範囲外の余白に古い折り目が残ってしまう。
        draw()
    }

    override func draw(_ rect: CGRect) {
        guard let page else { return }
        guard let buffer = pipeline.queue.makeCommandBuffer(), let pass = currentRenderPassDescriptor,
              let drawable = currentDrawable, let encoder = buffer.makeRenderCommandEncoder(descriptor: pass) else {
            stop()
            return
        }
        encoder.setRenderPipelineState(pipeline.state)
        encoder.setFragmentTexture(page, index: 0)
        encoder.setFragmentTexture(back ?? page, index: 1)
        encoder.setFragmentBytes(&parameters, length: MemoryLayout<SIMD4<Float>>.stride, index: 0)
        encoder.setFragmentBytes(&spine, length: MemoryLayout<Float>.stride, index: 1)
        encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        encoder.endEncoding()
        buffer.commit()
        buffer.waitUntilScheduled()
        drawable.present()
    }

    func animate(duration: Double) {
        self.duration = duration
        started = CACurrentMediaTime()
        link = CADisplayLink(target: self, selector: #selector(step))
        link?.add(to: .main, forMode: .common)
        show(0)
    }

    @objc private func step(_ tick: CADisplayLink) {
        let t = (tick.targetTimestamp - started) / duration
        if t >= 1 || window == nil { stop() }
        else { show(CGFloat(max(0, t))) }
    }

    func stop() {
        link?.invalidate()
        link = nil
        page = nil
        back = nil
        removeFromSuperview()
    }
}
