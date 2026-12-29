import ImageIO
import Pine
import UniformTypeIdentifiers
import XCTest
@testable import PineLibrary

private let base = URL(string: "https://www.aozora.gr.jp/cards/000001/files/1_2.html")!

private func file(_ name: String) -> URL { URL(string: name, relativeTo: base)!.absoluteURL }

private func png(_ width: Int, _ height: Int, color: UIColor = .red) -> Data {
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    return UIGraphicsImageRenderer(size: CGSize(width: width, height: height), format: format).pngData { context in
        color.setFill()
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
    }
}

/// 通信せずに応答を返す。
private final class StubProtocol: URLProtocol {
    enum Reply { case data(Data, length: Int?), redirect(String), status(Int), offline }
    static var replies: [String: Reply] = [:]
    static var requested: [String] = []

    static func session() -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [StubProtocol.self]
        return URLSession(configuration: configuration)
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        DispatchQueue.main.async { [self] in
            Self.requested.append(url.absoluteString)
            func respond(_ status: Int, _ headers: [String: String]) -> HTTPURLResponse {
                HTTPURLResponse(url: url, statusCode: status, httpVersion: "HTTP/1.1", headerFields: headers)!
            }
            switch Self.replies[url.absoluteString] ?? .status(404) {
            case .data(let data, let length):
                let headers = length.map { ["Content-Length": String($0)] } ?? [:]
                client?.urlProtocol(self, didReceive: respond(200, headers), cacheStoragePolicy: .notAllowed)
                client?.urlProtocol(self, didLoad: data)
                client?.urlProtocolDidFinishLoading(self)
            case .redirect(let target):
                let response = respond(302, ["Location": target])
                client?.urlProtocol(self, wasRedirectedTo: URLRequest(url: URL(string: target)!), redirectResponse: response)
                client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
                client?.urlProtocolDidFinishLoading(self)
            case .status(let code):
                client?.urlProtocol(self, didReceive: respond(code, [:]), cacheStoragePolicy: .notAllowed)
                client?.urlProtocolDidFinishLoading(self)
            case .offline:
                client?.urlProtocol(self, didFailWithError: URLError(.notConnectedToInternet))
            }
        }
    }
}

final class IllustrationTests: XCTestCase {
    private var caches: URL!

    override func setUpWithError() throws {
        caches = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        StubProtocol.replies = [:]
        StubProtocol.requested = []
    }

    override func tearDown() { try? FileManager.default.removeItem(at: caches) }

    private let source = """
    <body><div class="main_text"><h4>𠮷見出し</h4>前の段落。<br/>
    <img class="illustration" width="300" height="400" src="fig1.png" alt="「図」&lt;一&gt; &amp; 二"/><br/>
    <span class="caption">説明</span><br/>
    値は<img class="illustration" width="19" height="18" src="fig2.png" alt="ｓの数式"/>と<img src="../../../gaiji/1-84/1-84-77.png" alt="外字" class="gaiji"/>です。<br/>
    　上の<img width="400" height="90" src="fig3.png" alt="長い式"/>下の文。<br/>
    　<img src="fig4.gif" alt=""/><br/>
    <ruby><rb><img width="20" height="20" src="fig5.png" alt="梵"/></rb><rt>おん</rt></ruby>。<br/>
    <img width="30" height="30" src="https://example.com/a.png" alt="外部"/>終わり。<br/>
    <h3>章<img width="300" height="300" src="fig6.png" alt="飾り"/></h3>末尾。</div></body>
    """

    func testAddressIsLimitedToWorkFiles() {
        for name in ["fig1.png", "fig42366_01.PNG", "../../000123/files/a-b.jpg", "https://www.aozora.gr.jp/cards/000001/files/x.gif"] {
            XCTAssertNotNil(Illustration.resolve(name, in: base), name)
        }
        for name in ["http://www.aozora.gr.jp/cards/000001/files/x.png", "//example.com/cards/000001/files/x.png",
                     "https://www.aozora.gr.jp.example.com/cards/000001/files/x.png",
                     "https://user@www.aozora.gr.jp/cards/000001/files/x.png",
                     "https://www.aozora.gr.jp:8443/cards/000001/files/x.png", "fig.png?x=1", "fig.png#x", "fig.svg",
                     "../../../images/x.png", "../files.png", "data:image/png;base64,AAAA", "%2e%2e/x.png", ""] {
            XCTAssertNil(Illustration.resolve(name, in: base), name)
        }
        XCTAssertNil(Illustration.resolve("fig1.png", in: nil))
    }

    func testMarkupKeepsGaijiAndSavedPositions() throws {
        // 取得元を渡さない場合の結果は、挿絵を代替テキストにしていた版と同じ。
        let old = try BookParser().parse(source), new = try BookParser().parse(source, base: base)
        XCTAssertTrue(old.illustrations.isEmpty)
        let items = try XCTUnwrap(new.illustrations[0])
        XCTAssertEqual(items.map(\.url.lastPathComponent), ["fig1.png", "fig2.png", "fig3.png", "fig4.gif"])
        XCTAssertEqual(items.map(\.inline), [false, true, false, false])
        XCTAssertNil(items[3].size)
        let body = new.sections[0]
        for part in ["<p>前の段落。</p><img alt=\"「図」&lt;一&gt; &amp; 二\" ", "/><p>説明</p><p>値は<img ", "/>と挘です。</p>",
                     "<p>　上の</p><img ", "/><p>下の文。</p><img alt=\"\" ", "/><p><ruby>梵<rt>おん</rt></ruby>。</p>",
                     "<p>外部終わり。</p>", "<h3>章飾り</h3>"] {
            XCTAssertTrue(body.contains(part), part)
        }
        for item in items {
            let text = body.unicodeScalars.dropFirst(Int(item.start)).prefix(Int(item.length))
            XCTAssertTrue(String(text).hasPrefix("<img ") && String(text).hasSuffix("/>"))
        }
        func position(_ word: String, _ content: BookContent) throws -> PinePosition {
            let text = content.sections[0]
            let range = try XCTUnwrap(text.range(of: word), word)
            return PinePosition(chapter: "0", offset: UInt32(text.unicodeScalars.distance(from: text.startIndex, to: range.lowerBound)))
        }
        for word in ["𠮷見出し", "前の段落", "説明", "値は", "と挘", "です。", "上の", "下の文", "梵", "外部終わり", "章飾り", "末尾"] {
            let saved = old.bookmark(try position(word, old)), current = try position(word, new)
            XCTAssertEqual(new.bookmark(current), saved, word)
            XCTAssertEqual(new.restore(saved), current, word)
        }
        for (item, alt) in zip(items, ["「図」&lt;一", "ｓの数式", "長い式"]) {
            let current = PinePosition(chapter: "0", offset: item.start)
            XCTAssertEqual(new.restore(old.bookmark(try position(alt, old))), current)
            XCTAssertEqual(new.restore(new.bookmark(current)), current)
        }
        XCTAssertEqual(new.headings.map(\.title), old.headings.map(\.title))
        for item in new.headings { XCTAssertEqual(new.restore(new.bookmark(item.position)), item.position) }
    }

    func testSectionsSplitAtTheSamePlaces() throws {
        let line = "<img width=\"300\" height=\"300\" src=\"a.png\" alt=\"\(String(repeating: "説", count: 500))\"/>"
        let lines = (0..<30).map { "\(line)<br/>第\($0)段落\(String(repeating: "本", count: 300))。<br/>" }.joined()
        let text = "<body><div class=\"main_text\">\(lines)</div></body>"
        let old = try BookParser().parse(text), new = try BookParser().parse(text, base: base)
        XCTAssertGreaterThan(old.sections.count, 3)
        XCTAssertEqual(new.sections.count, old.sections.count)
        for index in 0..<30 {
            XCTAssertEqual(new.sections.firstIndex { $0.contains("第\(index)段落") },
                           old.sections.firstIndex { $0.contains("第\(index)段落") })
        }
    }

    /// textSize を渡すと、端末の文字サイズに合わせる設定で組む。
    private func format(vertical: Bool, paged: Bool, size: CGSize = CGSize(width: 360, height: 640),
                        textSize: UIContentSizeCategory? = nil) -> BookViewport.Format {
        let traits = UITraitCollection(preferredContentSizeCategory: textSize ?? .large)
        var values = ReadingStyle.shared.presets[0].values
        values["system-text-size"] = textSize == nil ? "off" : "on"
        values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
        let extent = vertical ? size.width - 36 : size.height
        var style = ReadingStyle.shared.style(values, extent: extent, traits: traits)
        style.pageExtent = paged ? extent : nil
        return BookViewport.Format(size: size, vertical: vertical, paged: paged, style: style, sideInset: 18,
                                   fontSize: ReadingStyle.shared.fontSize(values, traits: traits))
    }

    func testBoxesKeepAspectAndOffsets() throws {
        let content = try BookParser().parse(source, base: base)
        let items = try XCTUnwrap(content.illustrations[0])
        for vertical in [true, false] {
            for paged in [true, false] {
                let format = format(vertical: vertical, paged: paged)
                var shapes = IllustrationShapes()
                let first = IllustratedText(content, format: format, shapes: shapes)
                XCTAssertEqual(first.items[0].count, 4)
                for item in first.items[0] {
                    let natural = item.illustration.size ?? IllustrationBox.unknown
                    let image = item.box.image
                    XCTAssertEqual(image.width / image.height, natural.width / natural.height, accuracy: 0.001)
                    XCTAssertTrue(CGRect(origin: .zero, size: item.box.size).insetBy(dx: -0.01, dy: -0.01).contains(image))
                    if !item.illustration.inline { XCTAssertLessThanOrEqual(image.width, natural.width) }
                }
                shapes.sizes[file("fig4.gif")] = CGSize(width: 4000, height: 50)
                shapes.missing = [file("fig2.png")]
                let second = IllustratedText(content, format: format, shapes: shapes)
                XCTAssertEqual(second.items[0].count, 3)
                XCTAssertNotEqual(first.sections, second.sections)
                XCTAssertEqual(first.sections[0].unicodeScalars.count, second.sections[0].unicodeScalars.count)
                XCTAssertNotNil(second.sections[0].range(of: "値は<span +>ｓの数式</span>と", options: .regularExpression))
                let tail = Int(items[3].start + items[3].length)
                XCTAssertEqual(String(first.sections[0].unicodeScalars.dropFirst(tail)),
                               String(second.sections[0].unicodeScalars.dropFirst(tail)))
            }
        }
    }

    func testFetchChecksRedirectSizeAndFormat() async throws {
        let files = IllustrationFiles(key: "test", caches: caches, session: StubProtocol.session())
        let good = file("ok.png"), moved = file("moved.png"), outside = file("outside.png")
        let large = file("large.png"), silent = file("silent.png"), text = file("text.png")
        let zeros = Data(count: IllustrationFiles.maxBytes + 1)
        StubProtocol.replies = [
            good.absoluteString: .data(png(30, 20), length: nil),
            moved.absoluteString: .redirect(good.absoluteString),
            outside.absoluteString: .redirect("https://example.com/cards/000001/files/ok.png"),
            "https://example.com/cards/000001/files/ok.png": .data(png(30, 20), length: nil),
            large.absoluteString: .data(png(3, 2), length: IllustrationFiles.maxBytes + 1),
            silent.absoluteString: .data(zeros, length: nil),
            text.absoluteString: .data(Data("<html></html>".utf8), length: nil),
        ]
        let size = try await files.fetch(good)
        XCTAssertEqual(size, CGSize(width: 30, height: 20))
        XCTAssertEqual(files.cachedSize(good), size)
        let movedSize = try await files.fetch(moved)
        XCTAssertEqual(movedSize, size)
        for url in [outside, large, silent, text, file("none.png"), URL(string: "https://example.com/a.png")!] {
            do {
                _ = try await files.fetch(url)
                XCTFail(url.absoluteString)
            } catch {}
            XCTAssertNil(files.cachedSize(url))
        }
        XCTAssertFalse(StubProtocol.requested.contains { $0.contains("example.com") })
        try Data("broken".utf8).write(to: files.file(for: good))
        XCTAssertNil(files.cachedSize(good))
        XCTAssertFalse(FileManager.default.fileExists(atPath: files.file(for: good).path))
    }

    func testPixelLimitAndDownsampling() throws {
        let files = IllustrationFiles(key: "test", caches: caches, session: StubProtocol.session())
        try FileManager.default.createDirectory(at: files.directory, withIntermediateDirectories: true)
        let url = file("big.png")
        try png(1200, 600).write(to: files.file(for: url))
        let image = try XCTUnwrap(files.image(url, pixels: 300))
        XCTAssertEqual(image.width, 300)
        XCTAssertEqual(image.height, 150)
        XCTAssertEqual(files.image(url, pixels: 5000)?.width, 1200)
        // 先頭の寸法だけを巨大な値に書き換え、展開する前に断ることを確かめる。
        let huge = NSMutableData()
        let context = try XCTUnwrap(CGContext(data: nil, width: 8000, height: 4001, bitsPerComponent: 8, bytesPerRow: 0,
                                              space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue))
        let output = try XCTUnwrap(CGImageDestinationCreateWithData(huge, UTType.png.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(output, try XCTUnwrap(context.makeImage()), nil)
        XCTAssertTrue(CGImageDestinationFinalize(output))
        try (huge as Data).write(to: files.file(for: url))
        XCTAssertNil(files.cachedSize(url))
    }

    @MainActor
    func testStoreReportsFailuresAndRecovers() async throws {
        let content = try BookParser().parse(source, base: base)
        let files = IllustrationFiles(key: "test", caches: caches, session: StubProtocol.session())
        StubProtocol.replies = [
            file("fig1.png").absoluteString: .data(png(300, 400), length: nil),
            file("fig2.png").absoluteString: .status(500),
            file("fig3.png").absoluteString: .data(png(400, 300), length: nil),
            file("fig4.gif").absoluteString: .status(404),
        ]
        let store = IllustrationStore(content, files: files)
        await store.restore()
        func load() async {
            let settled = expectation(description: "settled")
            store.onSettled = { settled.fulfill() }
            store.load(near: 0)
            await fulfillment(of: [settled], timeout: 10)
        }
        await load()
        XCTAssertEqual(store.failures, 2)
        XCTAssertEqual(store.shapes.missing, [file("fig2.png")])
        XCTAssertEqual(store.shapes.sizes, [file("fig3.png"): CGSize(width: 400, height: 300)])
        StubProtocol.replies[file("fig2.png").absoluteString] = .data(png(19, 18), length: nil)
        StubProtocol.replies[file("fig4.gif").absoluteString] = .data(png(50, 40), length: nil)
        StubProtocol.requested = []
        await load()
        XCTAssertEqual(StubProtocol.requested.count, 2)
        XCTAssertEqual(store.failures, 0)
        XCTAssertTrue(store.shapes.missing.isEmpty)
        // 開き直したときは通信せずに同じ大きさが分かる。
        StubProtocol.requested = []
        let reopened = IllustrationStore(content, files: files)
        await reopened.restore()
        XCTAssertEqual(reopened.shapes, store.shapes)
        reopened.load(near: 0)
        XCTAssertTrue(StubProtocol.requested.isEmpty)
        XCTAssertEqual(reopened.state(file("fig1.png")), .ready)
    }

    @MainActor
    func testViewportDrawsImagesAndKeepsPosition() async throws {
        let filler = (0..<12).map { "第\($0)段落。" + String(repeating: "風が吹いた。", count: 15) + "<br/>" }.joined()
        let text = """
        <body><div class="main_text">\(filler)<img width="300" height="2" src="fig1.png" alt="図"/><br/>目印の段落。\
        <img width="20" height="20" src="fig2.png" alt="式"/>が続く。<br/>\(filler)
        <img width="200" height="200" src="fig3.png" alt="終わりの図"/><br/>\(filler)</div></body>
        """
        let content = try BookParser().parse(text, base: base)
        XCTAssertEqual(content.sections.count, 1)
        let files = IllustrationFiles(key: "test", caches: caches, session: StubProtocol.session())
        StubProtocol.replies = [file("fig1.png").absoluteString: .data(png(300, 300), length: nil),
                                file("fig2.png").absoluteString: .data(png(20, 20), length: nil)]
        let store = IllustrationStore(content, files: files)
        let settled = expectation(description: "settled")
        store.onSettled = { settled.fulfill() }
        store.load(near: 0)
        await fulfillment(of: [settled], timeout: 10)
        let mark = UInt32(content.sections[0].unicodeScalars.count - content.sections[0]
            .components(separatedBy: "目印").last!.unicodeScalars.count - 2)
        for vertical in [true, false] {
            for paged in [true, false] {
                let format = format(vertical: vertical, paged: paged)
                let view = BookViewport(frame: CGRect(origin: .zero, size: format.size))
                let before = IllustratedText(content, format: format, shapes: IllustrationShapes())
                let old = try format.measure(before.sections, widths: before.widths)
                try view.install(before.sections, format: format, layout: old, at: PinePosition(chapter: "0", offset: mark))
                func containsMark() throws -> Bool {
                    let first = try XCTUnwrap(view.position).offset
                    let start = view.currentStop
                    guard paged else { return first == mark }
                    view.jump(start + 1)
                    let next = try XCTUnwrap(view.position).offset
                    view.jump(start)
                    return first <= mark && mark < next
                }
                XCTAssertTrue(try containsMark(), "\(vertical) \(paged)")
                let after = IllustratedText(content, format: format, shapes: store.shapes)
                let layout = try format.measure(after.sections, widths: after.widths, previous: (before.sections, old))
                // 縦書きでは図の幅が変わらず、ページ送りでは余白に収まることがある。
                if !vertical, !paged { XCTAssertGreaterThan(layout.lengths[0], old.lengths[0] + 200) }
                let plates = IllustrationPlates(after.items, store: store,
                                                colors: .init(text: 0x192935ff, traits: view.traitCollection), scale: 2)
                try view.install(after.sections, format: format, layout: layout,
                                 at: PinePosition(chapter: "0", offset: mark), plates: plates)
                XCTAssertTrue(try containsMark(), "\(vertical) \(paged)")
                // 測った長さと表示の長さが違うと、続く区間の位置がずれる。
                let surface = try XCTUnwrap(view.subviews.compactMap { $0 as? PineTextView }.first)
                let shown = vertical ? surface.scrollView.contentSize.width : surface.scrollView.contentSize.height
                XCTAssertEqual(shown, layout.starts[1] - layout.starts[0], accuracy: 1.01)
                let figure = try XCTUnwrap(after.items[0].first)
                view.jump(paged ? layout.stop(at: layout.lengths[0]) : 0)
                try view.install(after.sections, format: format, layout: layout,
                                 at: PinePosition(chapter: "0", offset: figure.illustration.start), plates: plates)
                func red() -> CGRect { Self.redArea(view) }
                let deadline = Date().addingTimeInterval(5)
                _ = red()
                while red().isEmpty, Date() < deadline { try await Task.sleep(nanoseconds: 50_000_000) }
                let area = red()
                XCTAssertGreaterThan(area.width, 200, "\(vertical) \(paged)")
                XCTAssertEqual(area.width, area.height, accuracy: 3)
                // 取得できない図の枠だけが再試行の対象になる。
                let failed = after.items[0][2]
                try view.install(after.sections, format: format, layout: layout,
                                 at: PinePosition(chapter: "0", offset: failed.illustration.start), plates: plates)
                var hits = 0
                for x in stride(from: 5.0, to: format.size.width, by: 20) {
                    for y in stride(from: 5.0, to: format.size.height, by: 20)
                    where view.canRetryIllustration(at: CGPoint(x: view.bounds.minX + x, y: view.bounds.minY + y)) { hits += 1 }
                }
                let area2 = failed.box.size
                XCTAssertGreaterThan(CGFloat(hits) * 400, area2.width * area2.height * 0.6)
                XCTAssertLessThan(CGFloat(hits) * 400, area2.width * area2.height * 1.4)
            }
        }
    }

    /// 端末の設定で本文を拡大しても、文中の数式の画像は本文の文字と同じ比率で大きくなる。
    @MainActor
    func testInlineImagesFollowSystemTextSize() async throws {
        let content = try BookParser().parse("""
        <body><div class="main_text">式の<img width="12" height="12" src="fig1.png" alt="式"/>が続く。</div></body>
        """, base: base)
        StubProtocol.replies = [file("fig1.png").absoluteString: .data(png(48, 48, color: .black), length: nil)]
        let store = IllustrationStore(content, files: IllustrationFiles(key: "test", caches: caches,
                                                                       session: StubProtocol.session()))
        let settled = expectation(description: "settled")
        store.onSettled = { settled.fulfill() }
        store.load(near: 0)
        await fulfillment(of: [settled], timeout: 10)
        let next = try XCTUnwrap(SearchIndex(content.sections).find("が").first).range
        for vertical in [true, false] {
            for paged in [true, false] {
                var letters = [CGFloat]()
                for textSize in [UIContentSizeCategory.large, .accessibilityLarge] {
                    let name = "\(vertical) \(paged) \(textSize.rawValue)"
                    let format = format(vertical: vertical, paged: paged, textSize: textSize)
                    let text = IllustratedText(content, format: format, shapes: store.shapes)
                    let layout = try format.measure(text.sections, widths: text.widths)
                    let view = BookViewport(frame: CGRect(origin: .zero, size: format.size))
                    // 文中の画像は本文の文字の色で塗られる。
                    let plates = IllustrationPlates(text.items, store: store,
                                                    colors: .init(text: 0xff0000ff, traits: view.traitCollection), scale: 2)
                    try view.install(text.sections, format: format, layout: layout, at: nil, plates: plates)
                    let surface = try XCTUnwrap(view.subviews.compactMap { $0 as? PineTextView }.first)
                    let rect = try XCTUnwrap(surface.textRects(in: next.start..<next.end).first)
                    let letter = vertical ? rect.height : rect.width
                    XCTAssertEqual(letter, format.fontSize, accuracy: 0.5, name)
                    letters.append(letter)
                    let deadline = Date().addingTimeInterval(5)
                    while Self.redArea(view).isEmpty, Date() < deadline { try await Task.sleep(nanoseconds: 50_000_000) }
                    let area = Self.redArea(view)
                    // 底本の画像は、16 ピクセルの本文に合わせた大きさで書かれている。
                    XCTAssertEqual(area.width, letter * 12 / 16, accuracy: 2, name)
                    XCTAssertEqual(area.height, letter * 12 / 16, accuracy: 2, name)
                }
                XCTAssertGreaterThan(letters[1], letters[0] * 1.5)
            }
        }
    }

    @MainActor
    func testSpreadKeepsImagesOnBothPages() async throws {
        func filler(_ count: Int) -> String {
            (0..<count).map { "第\($0)段落。" + String(repeating: "風が吹いた。", count: 15) + "<br/>" }.joined()
        }
        StubProtocol.replies = [file("fig1.png").absoluteString: .data(png(300, 300), length: nil)]
        for vertical in [true, false] {
            var shown = Set<Int>(), retried = Set<Int>()
            // 前の段落の数を変えて、図が左右どちらのページにも来るようにする。
            for count in stride(from: 0, through: 28, by: 4) {
                let name = "vertical=\(vertical) count=\(count)"
                let content = try BookParser().parse("""
                <body><div class="main_text">冒頭。<br/>\(filler(count))<img width="300" height="2" src="fig1.png" alt="図"/><br/>目印の段落。<br/>\(filler(9))
                <img width="200" height="200" src="fig3.png" alt="終わりの図"/><br/>\(filler(12))</div></body>
                """, base: base)
                XCTAssertEqual(content.illustrations[0]?.count, 2)
                let store = IllustrationStore(content, files: IllustrationFiles(key: "test", caches: caches, session: StubProtocol.session()))
                let settled = expectation(description: "settled")
                store.onSettled = { settled.fulfill() }
                store.load(near: 0)
                await fulfillment(of: [settled], timeout: 10)
                func format(columns: Int) -> BookViewport.Format {
                    var values = ReadingStyle.shared.presets[0].values
                    values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
                    var format = BookViewport.Format(size: CGSize(width: 1180, height: 700), vertical: vertical, paged: true,
                                                     style: PineTextStyle(), sideInset: 32)
                    format.columns = columns
                    format.gutter = 64
                    format.fontSize = ReadingStyle.shared.fontSize(values)
                    format.style = ReadingStyle.shared.style(values, extent: format.extent)
                    format.style.pageExtent = format.extent
                    return format
                }
                let double = format(columns: 2), single = format(columns: 1)
                let before = IllustratedText(content, format: double, shapes: IllustrationShapes())
                let after = IllustratedText(content, format: double, shapes: store.shapes)
                let alone = IllustratedText(content, format: single, shapes: store.shapes)
                let old = try double.measure(before.sections, widths: before.widths)
                let layout = try double.measure(after.sections, widths: after.widths, previous: (before.sections, old))
                let aloneLayout = try single.measure(alone.sections, widths: alone.widths)
                let view = BookViewport(frame: CGRect(origin: .zero, size: double.size))
                func plates(_ text: IllustratedText) -> IllustrationPlates {
                    IllustrationPlates(text.items, store: store, colors: .init(text: 0x192935ff, traits: view.traitCollection), scale: 2)
                }
                // ページの中に収まり、中央の余白や隣のページにかからない。
                func side(_ left: CGFloat, _ right: CGFloat) throws -> Int {
                    try XCTUnwrap((0...1).first {
                        left >= double.pageX($0) - 1 && right <= double.pageX($0) + double.textSize.width + 1
                    }, "\(name) \(left) \(right)")
                }
                func red() async throws -> CGRect {
                    let deadline = Date().addingTimeInterval(5)
                    while Self.redArea(view).isEmpty, Date() < deadline { try await Task.sleep(nanoseconds: 50_000_000) }
                    let area = Self.redArea(view)
                    XCTAssertGreaterThan(area.width, 200, name)
                    return area
                }
                let source = content.sections[0]
                let mark = UInt32(source[..<source.range(of: "目印")!.lowerBound].unicodeScalars.count)
                try view.install(before.sections, format: double, layout: old, at: PinePosition(chapter: "0", offset: mark))
                try view.install(after.sections, format: double, layout: layout, at: view.position, plates: plates(after))
                XCTAssertEqual(view.position?.offset, mark, name)
                view.found = BookRange(section: 0, start: mark, end: mark + 2)
                XCTAssertTrue(view.showsFound, name)
                view.found = nil
                let figure = after.items[0][0].illustration.start
                try view.install(after.sections, format: double, layout: layout,
                                 at: PinePosition(chapter: "0", offset: figure), plates: plates(after))
                let stop = view.currentStop
                let area = try await red()
                shown.insert(try side(area.minX, area.maxX))
                // 単ページとの往復でも、図のあるページから離れない。
                for _ in 0..<2 {
                    try view.install(alone.sections, format: single, layout: aloneLayout, at: view.position, plates: plates(alone))
                    _ = try await red()
                    try view.install(after.sections, format: double, layout: layout, at: view.position, plates: plates(after))
                    XCTAssertEqual(view.currentStop, stop, name)
                    _ = try await red()
                }
                let failed = after.items[0][1]
                try view.install(after.sections, format: double, layout: layout,
                                 at: PinePosition(chapter: "0", offset: failed.illustration.start), plates: plates(after))
                var hits = [CGFloat]()
                for x in stride(from: 5.0, to: double.size.width, by: 10) {
                    for y in stride(from: 5.0, to: double.size.height, by: 10)
                    where view.canRetryIllustration(at: CGPoint(x: view.bounds.minX + x, y: view.bounds.minY + y)) { hits.append(x) }
                }
                XCTAssertEqual(CGFloat(hits.count) * 100, failed.box.size.width * failed.box.size.height,
                               accuracy: failed.box.size.width * failed.box.size.height * 0.2, name)
                retried.insert(try side(hits.min() ?? -1, hits.max() ?? -1))
            }
            XCTAssertEqual(shown, [0, 1], "vertical=\(vertical)")
            XCTAssertEqual(retried, [0, 1], "vertical=\(vertical)")
        }
    }

    @MainActor
    func testSearchRangesMatchTextWithIllustrations() throws {
        let filler = (0..<12).map { "第\($0)段落。" + String(repeating: "風が吹いた。", count: 15) + "<br/>" }.joined()
        let content = try BookParser().parse("""
        <body><div class="main_text">\(filler)<img width="300" height="2" src="fig1.png" alt="目印"/><br/>目印の段落。\
        <img width="20" height="20" src="fig2.png" alt="式"/>が続く。<br/>\(filler)
        <img width="200" height="200" src="fig3.png" alt="図"/><br/>終わりの段落。</div></body>
        """, base: base)
        let index = try SearchIndex(content.sections)
        // 取得前、大きさが分かった後、文中の画像を代替テキストに置き換えた後。
        let sizes = [file("fig1.png"): CGSize(width: 300, height: 300)]
        let states = [IllustrationShapes(), IllustrationShapes(sizes: sizes),
                      IllustrationShapes(sizes: sizes, missing: [file("fig2.png")])]
        for vertical in [true, false] {
            for paged in [true, false] {
                let format = format(vertical: vertical, paged: paged)
                let view = BookViewport(frame: CGRect(origin: .zero, size: format.size))
                for shapes in states {
                    let name = "\(vertical) \(paged) \(shapes.sizes.count) \(shapes.missing.count)"
                    let text = IllustratedText(content, format: format, shapes: shapes)
                    let layout = try format.measure(text.sections, widths: text.widths)
                    try view.install(text.sections, format: format, layout: layout, at: nil)
                    let source = Array(text.sections[0].unicodeScalars)
                    var rects = [String: CGRect]()
                    for (query, count) in [("目印", 1), ("が続く", 1), ("終わりの", 1), ("第7段落", 2)] {
                        let matches = try index.find(query)
                        XCTAssertEqual(matches.count, count, name)
                        for match in matches {
                            let range = match.range
                            let found = String(String.UnicodeScalarView(source[Int(range.start)..<Int(range.end)]))
                            XCTAssertEqual(found, query, name)
                            view.found = range
                            view.jump(to: range)
                            XCTAssertTrue(view.showsFound, "\(name) \(query)")
                            let surface = try XCTUnwrap(view.subviews.compactMap { $0 as? PineTextView }.first)
                            rects[query] = try XCTUnwrap(surface.textRects(in: range.start..<range.end).first)
                        }
                    }
                    // 印が画像の直後の文字に付くことを、同じ行の先頭からの距離で確かめる。
                    guard shapes.missing.isEmpty else { continue }
                    let first = try XCTUnwrap(rects["目印"]), next = try XCTUnwrap(rects["が続く"])
                    let box = text.items[0][1].box.size
                    let advance = 6 * format.fontSize + (vertical ? box.height : box.width)
                    XCTAssertEqual(vertical ? next.minY - first.minY : next.minX - first.minX, advance, accuracy: 3, name)
                }
            }
        }
    }

    @MainActor
    private static func redArea(_ view: BookViewport) -> CGRect {
        let width = Int(view.bounds.width), height = Int(view.bounds.height)
        var data = [UInt8](repeating: 255, count: width * height * 4)
        data.withUnsafeMutableBytes { bytes in
            let context = CGContext(data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8,
                                    bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            context.translateBy(x: 0, y: CGFloat(height))
            context.scaleBy(x: 1, y: -1)
            context.translateBy(x: -view.bounds.minX, y: -view.bounds.minY)
            view.layer.render(in: context)
        }
        var area = CGRect.null
        for y in 0..<height {
            for x in 0..<width {
                let i = (y * width + x) * 4
                if data[i] > 200, data[i + 1] < 60, data[i + 2] < 60 {
                    area = area.union(CGRect(x: x, y: y, width: 1, height: 1))
                }
            }
        }
        return area.isNull ? .zero : area
    }
}
