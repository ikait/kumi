import ImageIO
import Kumi
import UIKit

/// 挿絵の取得と、端末のキャッシュ。
struct IllustrationFiles {
    static let maxBytes = 8 << 20
    static let maxPixels = 32_000_000
    let directory: URL
    let session: URLSession

    // 取得した画像は自分で保存するので、通信側のキャッシュには残さない。
    private static let session = URLSession(configuration: .ephemeral)

    /// 作品の更新日を含む名前で分け、差し替えられた画像を古いまま使い続けない。
    init(key: String, caches: URL = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0],
         session: URLSession? = nil) {
        directory = caches.appendingPathComponent("illustrations").appendingPathComponent(key)
        self.session = session ?? Self.session
    }

    func file(for url: URL) -> URL {
        // cards/000123/files/fig.png の番号も含める。別の作品の画像を参照していても名前が重ならない。
        let parts = url.pathComponents.suffix(3)
        return directory.appendingPathComponent("\(parts.first ?? "")-\(url.lastPathComponent)")
    }

    /// 保存済みの画像の大きさ。壊れていれば消して取得し直せるようにする。
    func cachedSize(_ url: URL) -> CGSize? {
        let file = file(for: url)
        guard FileManager.default.fileExists(atPath: file.path) else { return nil }
        if let source = CGImageSourceCreateWithURL(file as CFURL, nil), let size = Self.size(of: source) { return size }
        try? FileManager.default.removeItem(at: file)
        return nil
    }

    /// 展開せずに形式と画素数を確かめる。
    static func size(of source: CGImageSource) -> CGSize? {
        guard let type = CGImageSourceGetType(source) as String?,
              ["public.png", "public.jpeg", "com.compuserve.gif"].contains(type),
              let values = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = values[kCGImagePropertyPixelWidth] as? Int,
              let height = values[kCGImagePropertyPixelHeight] as? Int,
              width > 0, height > 0, width <= maxPixels, height <= maxPixels / width else { return nil }
        return CGSize(width: width, height: height)
    }

    private final class RedirectGuard: NSObject, URLSessionTaskDelegate {
        func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                        newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
            completionHandler(request.url.map(Illustration.allows) == true ? request : nil)
        }
    }

    func fetch(_ url: URL) async throws -> CGSize {
        guard Illustration.allows(url) else { throw URLError(.unsupportedURL) }
        let (bytes, response) = try await session.bytes(for: URLRequest(url: url, timeoutInterval: 20),
                                                        delegate: RedirectGuard())
        defer { bytes.task.cancel() }
        guard let http = response as? HTTPURLResponse, http.statusCode == 200,
              http.url.map(Illustration.allows) == true,
              http.expectedContentLength <= Self.maxBytes else { throw URLError(.badServerResponse) }
        var data = Data()
        // 大きさの申告がない、または実際と違う応答でも、上限を超えて読み込まない。
        for try await byte in bytes {
            guard data.count < Self.maxBytes else { throw URLError(.dataLengthExceedsMaximum) }
            data.append(byte)
        }
        guard let source = CGImageSourceCreateWithData(data as CFData, nil), let size = Self.size(of: source) else {
            throw URLError(.cannotDecodeContentData)
        }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try data.write(to: file(for: url), options: .atomic)
        return size
    }

    /// 必要な大きさまで縮めながら展開する。元より大きくはしない。
    func image(_ url: URL, pixels: CGFloat) -> CGImage? {
        guard let source = CGImageSourceCreateWithURL(file(for: url) as CFURL, nil), Self.size(of: source) != nil else {
            return nil
        }
        return CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(pixels.rounded(.up)),
            kCGImageSourceShouldCacheImmediately: true,
        ] as CFDictionary)
    }
}

/// 一作品の挿絵の取得状況。本文の表示とは別に進め、組版に関わる変化は最後にまとめて知らせる。
@MainActor
final class IllustrationStore {
    enum State: Equatable { case waiting, ready, failed }

    let files: IllustrationFiles
    private(set) var shapes = IllustrationShapes()
    private var states: [URL: State] = [:]
    private let uses: [(section: Int, illustration: Illustration)]
    private var loading: Task<Void, Never>?
    fileprivate let cache = NSCache<NSString, UIImage>()
    /// 画像の表示だけが変わったとき。
    var onChange: (() -> Void)?
    /// 取得が一通り終わったとき。shapes が変わっていれば組み直しが必要。
    var onSettled: (() -> Void)?

    var failures: Int { states.values.filter { $0 == .failed }.count }
    func state(_ url: URL) -> State { states[url] ?? .waiting }

    init(_ content: BookContent, files: IllustrationFiles) {
        self.files = files
        uses = content.illustrations.sorted { $0.key < $1.key }.flatMap { section, items in
            items.map { (section, $0) }
        }
        cache.totalCostLimit = 48 << 20
    }

    deinit { loading?.cancel() }

    /// 保存済みの画像の大きさを最初の組版に使い、開き直したときの組み直しをなくす。
    func restore() async {
        let urls = Set(uses.map(\.illustration.url)), files = files
        let sizes = await Task.detached(priority: .userInitiated) {
            urls.reduce(into: [URL: CGSize]()) { $0[$1] = files.cachedSize($1) }
        }.value
        for (url, size) in sizes { finish(url, size) }
    }

    /// 読んでいる区間に近い画像から取得する。
    func load(near section: Int) {
        guard loading == nil else { return }
        var seen = Set<URL>()
        let urls = uses.sorted { abs($0.section - section) < abs($1.section - section) }.map(\.illustration.url)
            .filter { state($0) != .ready && seen.insert($0).inserted }
        guard !urls.isEmpty else { return }
        urls.forEach { states[$0] = .waiting }
        onChange?()
        let files = files
        loading = Task { [weak self] in
            // つながらない間は、残りの全部で時間切れを待たない。
            var offline = 0
            await withTaskGroup(of: (URL, Result<CGSize, Error>).self) { group in
                var rest = urls[...]
                func next() {
                    guard offline < 3, !Task.isCancelled, let url = rest.popFirst() else { return }
                    group.addTask {
                        do { return (url, .success(try await files.fetch(url))) } catch { return (url, .failure(error)) }
                    }
                }
                for _ in 0..<3 { next() }
                for await (url, result) in group {
                    switch result {
                    case .success(let size): offline = 0; self?.finish(url, size)
                    case .failure(let error):
                        let code = (error as? URLError)?.code
                        let reached = [.badServerResponse, .cannotDecodeContentData, .dataLengthExceedsMaximum].contains(code)
                        offline = reached ? 0 : offline + 1
                        self?.finish(url, nil)
                    }
                    self?.onChange?()
                    next()
                }
                rest.forEach { self?.finish($0, nil) }
            }
            guard let self, !Task.isCancelled else { return }
            loading = nil
            onChange?()
            onSettled?()
        }
    }

    private func finish(_ url: URL, _ size: CGSize?) {
        let items = uses.map(\.illustration).filter { $0.url == url }
        guard let size else {
            states[url] = .failed
            if items.contains(where: \.small) { shapes.missing.insert(url) }
            return
        }
        states[url] = .ready
        shapes.missing.remove(url)
        // HTML の大きさには誤記がある。縦横比が違うときは実際の画像に合わせる。
        let differs = items.contains { item in
            guard let known = item.size else { return true }
            return abs(known.width * size.height - known.height * size.width) > 0.03 * known.width * size.height
        }
        if differs { shapes.sizes[url] = size }
    }

    fileprivate func reject(_ url: URL) {
        try? FileManager.default.removeItem(at: files.file(for: url))
        finish(url, nil)
        onChange?()
        if loading == nil { onSettled?() }
    }
}

/// 組版済みの本文に渡す画像。取得中や失敗時の表示も同じ枠の画像にして、本文の配置を変えない。
@MainActor
final class IllustrationPlates {
    private final class Provider: NSObject, KumiNativeImageProvider {
        weak var plates: IllustrationPlates?
        let section: Int
        init(_ plates: IllustrationPlates, _ section: Int) { self.plates = plates; self.section = section }
        func image(forAssetId assetId: UInt32) -> UIImage? {
            MainActor.assumeIsolated { plates?.image(section, Int(assetId)) }
        }
    }

    struct Colors: Equatable {
        let text, secondary, background: UIColor
        // 画像を描き直す必要があるかを調べるための値。
        let dark: Bool
        init(text: UInt32, traits: UITraitCollection) {
            func channel(_ shift: UInt32) -> CGFloat { CGFloat((text >> shift) & 0xff) / 255 }
            self.text = UIColor(red: channel(24), green: channel(16), blue: channel(8), alpha: channel(0))
            secondary = UIColor.secondaryLabel.resolvedColor(with: traits)
            background = UIColor.secondarySystemBackground.resolvedColor(with: traits)
            dark = traits.userInterfaceStyle == .dark
        }
    }

    let items: [[IllustratedText.Item]]
    private let store: IllustrationStore
    private let colors: Colors
    private let scale: CGFloat
    private var providers: [Int: Provider] = [:]
    private var pending = Set<String>()
    var onDecode: (() -> Void)?

    init(_ items: [[IllustratedText.Item]], store: IllustrationStore, colors: Colors, scale: CGFloat) {
        self.items = items
        self.store = store
        self.colors = colors
        self.scale = max(1, scale)
    }

    // SDK は画像の提供元を弱く参照するので、ここで保持する。
    func provider(_ section: Int) -> KumiNativeImageProvider? {
        guard items.indices.contains(section), !items[section].isEmpty else { return nil }
        if let known = providers[section] { return known }
        let provider = Provider(self, section)
        providers[section] = provider
        return provider
    }

    /// 枠の中にタップで再試行できる表示を出しているか。
    func canRetry(_ item: IllustratedText.Item) -> Bool {
        !item.illustration.small && store.state(item.illustration.url) == .failed
    }

    private func image(_ section: Int, _ asset: Int) -> UIImage? {
        guard items.indices.contains(section), items[section].indices.contains(asset) else { return nil }
        let item = items[section][asset], url = item.illustration.url, state = store.state(url)
        let key = "\(url.absoluteString) \(item.box) \(item.illustration.inline) \(colors.dark) \(state)"
        if let image = store.cache.object(forKey: key as NSString) { return image }
        guard state == .ready else {
            let image = Self.message(item, failed: state == .failed, colors: colors)
            store.cache.setObject(image, forKey: key as NSString, cost: Self.cost(image))
            return image
        }
        if pending.insert(key).inserted {
            let files = store.files, colors = colors, scale = scale
            Task { [weak self] in
                let image = await Task.detached(priority: .userInitiated) {
                    Self.plate(item, files: files, colors: colors, scale: scale)
                }.value
                guard let self else { return }
                pending.remove(key)
                if let image {
                    store.cache.setObject(image, forKey: key as NSString, cost: Self.cost(image))
                    onDecode?()
                } else {
                    store.reject(url)
                }
            }
        }
        // 保存済みの画像はすぐに表示できる。その間に読み込み中の文字がちらつかないよう、何も描かない。
        return Self.empty
    }

    private static let empty = UIGraphicsImageRenderer(size: CGSize(width: 1, height: 1)).image { _ in }

    private static func cost(_ image: UIImage) -> Int {
        image.cgImage.map { $0.bytesPerRow * $0.height } ?? 1
    }

    nonisolated private static func plate(_ item: IllustratedText.Item, files: IllustrationFiles, colors: Colors,
                                          scale: CGFloat) -> UIImage? {
        let box = item.box, frame = box.image
        guard let image = files.image(item.illustration.url, pixels: max(frame.width, frame.height) * scale) else {
            return nil
        }
        // 元の画素数を超える大きさでは描かない。余白を含む枠の画像がメモリを占有するのを抑える。
        let density = min(scale, max(1, CGFloat(image.width) / frame.width))
        let format = UIGraphicsImageRendererFormat()
        format.scale = density
        format.opaque = false
        // 取得した画像の縦横比が枠と違っても歪ませない。
        let ratio = min(frame.width / CGFloat(image.width), frame.height / CGFloat(image.height))
        let size = CGSize(width: CGFloat(image.width) * ratio, height: CGFloat(image.height) * ratio)
        func snap(_ value: CGFloat) -> CGFloat { (value * density).rounded() / density }
        let target = CGRect(x: snap(frame.midX - size.width / 2), y: snap(frame.midY - size.height / 2),
                            width: size.width, height: size.height)
        let content = item.illustration.inline ? tinted(image, colors.text) ?? image : image
        return UIGraphicsImageRenderer(size: box.size, format: format).image { context in
            if !item.illustration.inline {
                // 透過画像の黒い線が、暗い背景に埋もれるのを防ぐ。
                UIColor.white.setFill()
                context.fill(target)
            }
            context.cgContext.interpolationQuality = .high
            UIImage(cgImage: content).draw(in: target)
        }
    }

    /// 文中の数式や梵字を、暗い画面でも本文と同じ色で読めるようにする。白い紙の部分は透明にする。
    nonisolated private static func tinted(_ image: CGImage, _ color: UIColor) -> CGImage? {
        let width = image.width, height = image.height
        guard let gray = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width,
                                   space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue),
              let output = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                     space: CGColorSpaceCreateDeviceRGB(),
                                     bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        let area = CGRect(x: 0, y: 0, width: width, height: height)
        gray.setFillColor(gray: 1, alpha: 1)
        gray.fill(area)
        gray.draw(image, in: area)
        guard let data = gray.data?.assumingMemoryBound(to: UInt8.self) else { return nil }
        for index in 0..<gray.bytesPerRow * height { data[index] = 255 - data[index] }
        guard let mask = gray.makeImage() else { return nil }
        output.clip(to: area, mask: mask)
        output.setFillColor(color.cgColor)
        output.fill(area)
        return output.makeImage()
    }

    private static func message(_ item: IllustratedText.Item, failed: Bool, colors: Colors) -> UIImage {
        // 小さな画像の枠には文字が入らない。失敗したときは本文に代替テキストを置く。
        guard !item.illustration.small else { return empty }
        let size = item.box.size
        let format = UIGraphicsImageRendererFormat()
        format.scale = 2
        format.opaque = false
        return UIGraphicsImageRenderer(size: size, format: format).image { _ in
            // 小さめの図でも代替テキストを読めるよう、枠に余裕があれば広げる。
            let image = item.box.image
            let frame = image.insetBy(dx: min(0, (image.width - min(size.width, 220)) / 2),
                                      dy: min(0, (image.height - min(size.height, 150)) / 2))
            colors.background.setFill()
            UIBezierPath(roundedRect: frame, cornerRadius: 6).fill()
            let paragraph = NSMutableParagraphStyle()
            paragraph.alignment = .center
            let alt = item.illustration.alt.isEmpty ? "挿絵" : item.illustration.alt
            let status = failed ? "画像を取得できませんでした。\nタップして再試行" : "画像を読み込んでいます…"
            let text = NSMutableAttributedString(string: alt + "\n\n", attributes: [
                .font: UIFont.systemFont(ofSize: 14), .foregroundColor: colors.text, .paragraphStyle: paragraph])
            text.append(NSAttributedString(string: status, attributes: [
                .font: UIFont.systemFont(ofSize: 13), .foregroundColor: colors.secondary, .paragraphStyle: paragraph]))
            let area = frame.insetBy(dx: 10, dy: 10)
            guard area.width > 0, area.height > 0 else { return }
            let options: NSStringDrawingOptions = [.usesLineFragmentOrigin, .truncatesLastVisibleLine]
            let height = min(area.height, ceil(text.boundingRect(with: area.size, options: options, context: nil).height))
            text.draw(with: CGRect(x: area.minX, y: area.midY - height / 2, width: area.width, height: height),
                      options: options, context: nil)
        }
    }
}
