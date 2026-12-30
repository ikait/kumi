import CoreText
import Pine
import UIKit
import SwiftUI

@main
final class ConsumerApp: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession,
                     options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = Consumer.self
        return configuration
    }
}

final class Consumer: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private let label = PineLabel()
    private let body = PineTextView()

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let root = UIViewController()
        let window = UIWindow(windowScene: scene)
        self.window = window
        window.rootViewController = root
        root.view.backgroundColor = .white
        window.makeKeyAndVisible()
        let stack = UIStackView(arrangedSubviews: [label, body])
        stack.axis = .vertical
        stack.spacing = 22
        stack.translatesAutoresizingMaskIntoConstraints = false
        root.view.addSubview(stack)
        let safe = root.view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: safe.topAnchor, constant: 24),
            stack.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -24),
            stack.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 24),
            stack.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -24),
        ])
        label.setContentHuggingPriority(.required, for: .vertical)
        let arguments = ProcessInfo.processInfo.arguments
        if let stop = ["note", "moved", "returned"].first(where: { arguments.contains("--\($0)") }) {
            label.text = "注の画面"
            root.view.layoutIfNeeded()
            Task { @MainActor in
                do {
                    let check = NotesCheck(body, in: root, vertical: arguments.contains("--vertical"))
                    try await check.run(stop: stop)
                    try record("passed")
                } catch {
                    fatalError("SDK notes failed \(error)")
                }
            }
            return
        }
        do {
            try record(verify(root))
        } catch {
            try? record("\(error)")
            fatalError("SDK smoke failed \(error)")
        }
    }

    private struct Failure: Error { let message: String }

    private func fontDiagnostics() -> [String] {
        ["HiraginoSans-W3", "HiraMinProN-W3"].map { name in
            guard let font = UIFont(name: name, size: 16) else { return "\(name): missing" }
            func tags(_ table: Int) -> String {
                guard let data = CTFontCopyTable(font as CTFont, CTFontTableTag(table), []) as Data? else { return "none" }
                let found = ["kana", "hani", "DFLT", "JAN ", "palt", "vpal", "vert"].filter {
                    data.range(of: Data($0.utf8)) != nil
                }
                return "\(data.count) bytes \(data.prefix(10).map { String($0, radix: 16) }) \(found)"
            }
            return "\(name): \(font.fontName) GPOS \(tags(kCTFontTableGPOS)) GSUB \(tags(kCTFontTableGSUB))"
        }
    }

    private func record(_ result: String) throws {
        let url = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        try result.write(to: url.appendingPathComponent("status"), atomically: true, encoding: .utf8)
    }

    private func verify(_ root: UIViewController) throws -> String {
        label.text = String(repeating: "日本語の組版を表示前に採寸する。", count: 6)
        let original = label.text
        label.numberOfLines = 2
        let clipped = try label.height(forWidth: 100)
        label.style.writingMode = .verticalRL
        let columns = try label.width(forHeight: 100)
        precondition(columns == clipped && columns == 48 && label.text == original)
        label.style = PineTextStyle()
        try label.setXhtml("<body style='writing-mode:vertical-rl;column-count:2'><p>一二三四五六七八九十十一十二十三</p></body>")
        precondition(label.sizeThatFits(CGSize(width: 0, height: 64)).width == 48)
        label.style.styleSheet = "body {writing-mode:horizontal-tb}"
        precondition(label.sizeThatFits(CGSize(width: 64, height: 0)).height == 48)
        label.style = PineTextStyle()
        try label.setXhtml("<body><table><tr><td>本文</td></tr></table></body>")
        precondition(label.sizeThatFits(CGSize(width: 160, height: 0)).height == 24)
        label.numberOfLines = 0
        for direction in ["horizontal-tb", "vertical-rl"] {
            try label.setXhtml("<body style='writing-mode:\(direction);column-count:2'><p>雨の停車場</p></body>")
            precondition(label.sizeThatFits(CGSize(width: 160, height: 160)) == CGSize(width: 160, height: 160))
        }
        // 全角なら一行に入らない長さにし、書体の palt と vpal が読めて一行に収まることを確かめる。
        var failures: [String] = []
        for (direction, feature) in [("horizontal-tb", "palt"), ("vertical-rl", "vpal")] {
            for (settings, expected) in [("normal", CGFloat(48)), ("\"\(feature)\"", 24)] {
                label.style.styleSheet = """
                body { writing-mode: \(direction); font-family: HiraginoSans-W3; font-feature-settings: \(settings) }
                """
                try label.setXhtml("<body><p>ノートイノートイノト</p></body>")
                let vertical = direction == "vertical-rl"
                let size = label.sizeThatFits(CGSize(width: vertical ? 0 : 158, height: vertical ? 158 : 0))
                if (vertical ? size.width : size.height) != expected {
                    failures.append("\(direction) \(settings): \(size)")
                }
            }
        }
        if !failures.isEmpty {
            throw Failure(message: (failures + fontDiagnostics()).joined(separator: "\n"))
        }
        label.style = PineTextStyle()
        let value = NSAttributedString(string: "傘&雨", attributes: [.link: "https://example.org/"])
        let attributed = PineAttributedText(value)
        precondition(attributed.attributedString == value && attributed.xhtml.contains("傘&amp;雨"))
        try label.setAttributedText(value)
        if #available(iOS 16, *) {
            var vertical = PineTextStyle()
            vertical.styleSheet = "body {writing-mode:vertical-rl}"
            let host = UIHostingController(rootView:
                PineLabelView(original, style: vertical, lines: 2)
                    .fixedSize(horizontal: true, vertical: false)
                    .frame(height: 100))
            let size = host.sizeThatFits(in: CGSize(width: 300, height: 100))
            precondition(size.width == columns, "SwiftUI vertical size: \(size)")
        }
        _ = PineReaderView("雨")
        label.numberOfLines = 0
        label.style = PineTextStyle()
        label.text = original
        let narrow = try label.height(forWidth: 140)
        let wide = try label.height(forWidth: 320)
        precondition(narrow > wide && wide > 0)
        label.style.fontSize = 24
        let enlarged = try label.height(forWidth: 320)
        precondition(enlarged > wide)
        label.style = PineTextStyle()
        label.text = ""
        precondition(label.sizeThatFits(CGSize(width: 200, height: 0)).height == 0)
        label.preferredMaxLayoutWidth = 300
        try label.setXhtml("<html><body data-pine-font-size='22'><p>始発の傘</p></body></html>")
        root.view.layoutIfNeeded()
        precondition(label.bounds.height >= 22 && label.bounds.height < 60)
        if ProcessInfo.processInfo.arguments.contains("--chapters") {
            let directory = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            let book = try PineDocument(chapters: ["001", "055", "110"]) { chapter in
                let file = directory.appendingPathComponent(chapter + ".xhtml")
                return try String(contentsOf: file, encoding: .utf8)
            }
            for id in book.chapters {
                try body.show(book, at: PinePosition(chapter: id, offset: 0))
                precondition(!body.renderer.nativeAccessibilityItems.isEmpty && body.position?.chapter == id)
            }
        }
        var paged = PineTextStyle()
        paged.pageExtent = 72
        paged.orphans = 2
        paged.widows = 2
        body.style = paged
        let raw = "一\u{c}&二<三>"
        for format in [PineNativeSourceFormat.plainText, .markdown] {
            try body.setSource(raw, format: format)
            precondition(body.renderer.nativeAccessibilityItems.contains {
                $0.label == raw && $0.sourceStart == 0 && $0.sourceEnd == UInt32(raw.unicodeScalars.count)
            })
        }
        body.text = "一&二<三>\n\n四\n\n五\n\n六"
        precondition(body.renderer.nativeAccessibilityItems.contains { $0.label == "一&二<三>" })
        precondition(body.renderer.contentHeight == 144)
        body.style = PineTextStyle()
        try verifyLongLink()
        try verifySystemTextSize(root)
        let document = try PineDocument(chapters: ["novel", "chapter"]) { chapter in
            let url = Bundle.main.url(forResource: chapter, withExtension: "xhtml")!
            return try String(contentsOf: url, encoding: .utf8)
        }
        try body.show(document, at: PinePosition(chapter: "chapter", offset: 0))
        let extent = body.scrollView.contentSize.height - body.bounds.height
        precondition(extent > 0)
        body.scrollView.contentOffset.y = extent * 0.6
        let position = body.position!
        precondition(position.offset > 0)
        try position.save(forKey: "consumer-v1")
        try body.show(document, at: PinePosition(chapter: "novel", offset: 0))
        let saved = PinePosition.load(forKey: "consumer-v1")!
        precondition(saved == position)
        try body.show(document, at: saved)
        precondition(body.scrollView.contentOffset.y > 0)
        let vertical = ProcessInfo.processInfo.arguments.contains("--vertical")
        if vertical {
            let text = try document.source(for: "chapter")
            let columns = text.replacingOccurrences(of: "<body>", with: "<body style='writing-mode:vertical-rl'>")
            try body.show(columns, format: .xhtml, at: saved)
            let overflow = body.scrollView.contentSize.width - body.bounds.width
            precondition(overflow > 0 && body.scrollView.contentOffset.x < overflow)
            precondition(body.renderer.nativeAccessibilityItems.contains {
                $0.sourceStart <= saved.offset && $0.sourceEnd > saved.offset &&
                CGFloat($0.x) < body.renderer.visibleViewportRect.maxX &&
                CGFloat($0.x + $0.width) > body.renderer.visibleViewportRect.minX
            })
            try body.setXhtml(columns)
            precondition(body.scrollView.contentOffset.x == overflow)
        } else {
            try body.show(document, at: PinePosition(chapter: "chapter", offset: 0))
        }
        var style = PineTextStyle()
        style.styleSheet = "body { font-size: 18px; line-height: 1.75; color: #192436 }"
        style.alignment = .justify
        style.lineBreak = .strict
        style.lineOpeningBracket = .flush
        style.paragraphOpeningBracket = .flush
        style.punctuationSpacing = .compressAdjacent
        style.mixedSpacing = 0.125
        style.ruby.fontScale = 0.45
        style.ruby.gap = 0.04
        style.writingMode = vertical ? .verticalRL : .horizontal
        style.pageExtent = Double(vertical ? body.bounds.width : body.bounds.height)
        body.style = style
        try body.setXhtml("<body><p>星<ruby>空<rt>そら</rt></ruby>と<span data-pine-tcy='true'>12</span>。</p><p>終</p></body>")
        root.view.layoutIfNeeded()
        let start = CGPoint(x: vertical ? body.bounds.width - 14 : 8, y: 12)
        let end = CGPoint(x: vertical ? body.bounds.width - 46 : 8, y: vertical ? 12 : 45)
        precondition(body.selectText(from: end, to: start))
        precondition(body.selectedText == "星空と12。\n終", body.selectedText ?? "no selection")
        let input = body.renderer.subviews.compactMap { $0 as? UITextInput }.first!
        let selection = input.selectedTextRange!
        let rects = input.selectionRects(for: selection)
        precondition(rects.count == 2 && rects.allSatisfy { $0.isVertical == vertical })
        precondition(rects.first!.containsStart && rects.last!.containsEnd)
        precondition(input.text(in: selection) == body.selectedText)
        precondition(input.offset(from: selection.start, to: selection.end) == body.selectedText!.utf16.count)
        body.isSelectable = false
        precondition(body.selectedText == nil && !body.selectText(from: start, to: end))
        body.isSelectable = true
        precondition(body.selectText(from: start, to: end))
        body.clearSelection()
        // 文字参照やルビの読みを含む原文の位置から、表示した文字だけの矩形を得る。
        let marked = "<body><p>傘&amp;雨<ruby>空<rt>そら</rt></ruby>と海</p></body>"
        try body.setXhtml(marked)
        root.view.layoutIfNeeded()
        func offset(_ text: String) -> UInt32 {
            UInt32(marked[..<marked.range(of: text)!.lowerBound].unicodeScalars.count)
        }
        let marks = body.textRects(in: offset("雨")..<offset("と"))
        precondition(marks.count == 1, "\(marks)")
        let origin = body.readingPoint(at: offset("傘"))!
        let lead = vertical ? marks[0].minY - origin.y : marks[0].minX
        let length = vertical ? marks[0].height : marks[0].width
        precondition(abs(length - 36) < 4 && lead > 18 && lead < 40, "\(marks) \(origin)")
        precondition(body.textRects(in: offset("そら")..<offset("</rt>")).isEmpty)
        body.style.pageExtent = nil
        try body.setXhtml("<body><ul><li>甲</li><li>乙</li></ul></body>")
        root.view.layoutIfNeeded()
        let first = CGPoint(x: vertical ? start.x : 32, y: start.y)
        precondition(body.selectText(from: first, to: first))
        let all = input.textRange(from: input.beginningOfDocument, to: input.endOfDocument)!
        precondition(input.text(in: all) == "甲\n乙", input.text(in: all) ?? "empty")
        try body.setXhtml(document.source(for: "chapter"))
        body.style = style
        precondition(body.selectedText == nil)
        let records = body.renderer.nativeAccessibilityItems
        precondition(records.contains { item in
            item.label.contains("始発") && abs((vertical ? item.width : item.height) - 31.5) < 0.1
        })
        if ProcessInfo.processInfo.arguments.contains("--columns") {
            let url = Bundle.main.url(forResource: "columns", withExtension: "xhtml")!
            try body.setXhtml(String(contentsOf: url, encoding: .utf8))
            root.view.layoutIfNeeded()
            precondition(body.renderer.nativeAccessibilityItems.contains { $0.label.contains("旧港の東") })
        }
        try verifyBook(vertical: vertical)
        try verifyEpub(vertical: vertical)
        try verifyScaledBook(vertical: vertical)
        try verifyTableBook(vertical: vertical)
        return "passed"
    }

    private func readingOffset(_ view: PineTextView) -> UInt32 {
        let box = view.renderer.visibleViewportRect
        let shown = view.renderer.nativeAccessibilityItems.filter {
            box.intersects(CGRect(x: CGFloat($0.x), y: CGFloat($0.y), width: CGFloat($0.width), height: CGFloat($0.height)))
        }
        return shown.map(\.sourceStart).min() ?? 0
    }

    /// 本体の画面には影響しないよう、設定を差し替えられる子の画面で確かめる。
    private func verifySystemTextSize(_ root: UIViewController) throws {
        let child = UIViewController()
        root.addChild(child)
        child.view.frame = CGRect(x: 0, y: 0, width: 320, height: 480)
        root.view.addSubview(child.view)
        child.didMove(toParent: root)
        defer {
            child.willMove(toParent: nil)
            child.view.removeFromSuperview()
            child.removeFromParent()
        }
        func select(_ category: UIContentSizeCategory) {
            root.setOverrideTraitCollection(UITraitCollection(preferredContentSizeCategory: category), forChild: child)
            child.view.layoutIfNeeded()
        }
        var follows = PineTextStyle()
        follows.followsSystemTextSize = true
        let source = String(repeating: "雨の中で傘を探していた。", count: 200)
        for vertical in [false, true] {
            select(.large)
            var style = follows
            style.writingMode = vertical ? .verticalRL : .horizontal
            let fixed = PineLabel(), title = PineLabel(), text = PineTextView(frame: child.view.bounds)
            title.style = style
            fixed.style.writingMode = style.writingMode
            for item in [fixed, title] { item.text = "雨の中で傘を探していた。"; child.view.addSubview(item) }
            text.style = style
            child.view.addSubview(text)
            // 章を指定しない本文でも、読んでいた位置を保つ。
            text.text = source
            child.view.layoutIfNeeded()
            let box = CGSize(width: 200, height: 200)
            func extent(_ item: PineLabel) -> CGFloat {
                let size = item.sizeThatFits(box)
                return vertical ? size.width : size.height
            }
            let initial = extent(title)
            precondition(initial == extent(fixed))
            if vertical { text.scrollView.contentOffset.x -= 500 } else { text.scrollView.contentOffset.y = 500 }
            let anchor = readingOffset(text)
            precondition(anchor > 100)
            for category in [UIContentSizeCategory.accessibilityExtraExtraExtraLarge, .extraSmall, .accessibilityLarge] {
                select(category)
                let scale = PineTextStyle.systemTextScale(fontSize: 16, for: text.traitCollection)
                precondition(category == .extraSmall ? scale < 1 : scale > 1.5, "\(scale)")
                let shown = readingOffset(text)
                precondition(shown <= anchor && anchor - shown < 40, "\(anchor) \(shown)")
                precondition(extent(fixed) == initial)
                precondition(category == .extraSmall ? extent(title) <= initial : extent(title) > initial * 2)
            }
            select(.large)
            precondition(extent(title) == initial && anchor - readingOffset(text) < 40)
            text.removeFromSuperview()
            title.removeFromSuperview()
            fixed.removeFromSuperview()
        }

        // ビューのない採寸では、先に決めた倍率だけを使う。
        let traits = UITraitCollection(preferredContentSizeCategory: .accessibilityLarge)
        let html = "<body><p>雨</p></body>"
        let box = CGSize(width: 320, height: 480)
        precondition((try? follows.measureXhtml(html, viewport: box)) == nil)
        let measured = try follows.resolvingSystemTextSize(for: traits).measureXhtml(html, viewport: box).height
        let scale = PineTextStyle.systemTextScale(fontSize: 16, for: traits)
        precondition(abs(measured - 24 * scale) < 0.1)

        if #available(iOS 16, *) {
            func height(_ size: DynamicTypeSize) -> CGFloat {
                let host = UIHostingController(rootView: PineLabelView("雨の中で傘を探していた。", style: follows)
                    .dynamicTypeSize(size))
                host.view.frame = CGRect(x: 0, y: 0, width: 200, height: 400)
                child.view.addSubview(host.view)
                defer { host.view.removeFromSuperview() }
                host.view.layoutIfNeeded()
                return host.sizeThatFits(in: CGSize(width: 200, height: 1000)).height
            }
            let (normal, large) = (height(.large), height(.accessibility3))
            // どちらの寸法にも同じ大きさの安全領域が含まれる。
            precondition(large - normal > 48, "SwiftUI: \(normal) \(large)")
        }
    }

    private func verifyLongLink() throws {
        let link = String(repeating: "海辺の道を歩いた。", count: 360)
        let html = "<body style='writing-mode:horizontal-tb'><p><a href='https://example.org/'>\(link)</a></p></body>"
        let start = PinePosition(chapter: "link", offset: 0)
        try body.show(html, format: .xhtml, at: start)
        let extent = body.scrollView.contentSize.height - body.bounds.height
        body.scrollView.contentOffset.y = extent / 2
        let middle = body.position!
        precondition(middle.offset > 500)
        try body.show(html, format: .xhtml, at: middle)
        precondition(abs(body.scrollView.contentOffset.y - extent / 2) <= 24)
        precondition(body.position == middle)
        // 章の原文位置を変えずに組み方向だけを切り替える。
        let vertical = html.replacingOccurrences(of: "horizontal-tb", with: "vertical-rl  ")
        try body.show(vertical, format: .xhtml, at: middle)
        let first = body.position!
        precondition(first.offset <= middle.offset && middle.offset - first.offset < 64)
        precondition(body.renderer.nativeAccessibilityItems.contains { $0.sourceStart < 100 && $0.sourceEnd > 3000 })
    }

    private func verifyEpub(vertical: Bool) throws {
        // precondition の引数の中では、エラーを投げる処理を呼べない。
        func expect(_ condition: Bool, line: UInt = #line) { precondition(condition, "line \(line)") }
        func url(_ name: String) -> URL { Bundle.main.url(forResource: name, withExtension: "epub")! }
        for (name, expected) in [("outside", PineEpubError.invalid), ("broken", .invalid), ("encrypted", .encrypted)] {
            do {
                _ = try PineEpub(contentsOf: url(name))
                preconditionFailure("\(name) was accepted")
            } catch { precondition(error as? PineEpubError == expected, "\(name): \(error)") }
        }
        let file = url(vertical ? "vertical" : "horizontal")
        do {
            _ = try PineEpub(contentsOf: file.appendingPathExtension("none"))
            preconditionFailure("missing file was accepted")
        } catch { precondition(error as? PineEpubError == .unreadable) }

        var epub: PineEpub! = try PineEpub(contentsOf: file)
        weak var released = epub
        precondition(epub.metadata.title == "雨の停車場" && epub.metadata.creators == ["山田 灯"])
        precondition(epub.metadata.identifier == "urn:uuid:rain" && epub.pageProgression == .rtl)
        let ids = ["cover", "一", "two"].map { "OEBPS/text/\($0).xhtml" }
        precondition(epub.chapters.map(\.path) == ids && epub.chapters.allSatisfy(\.linear))
        precondition(epub.toc.map(\.title) == ["始発の傘", "第二部", "停車場"] && epub.toc.map(\.level) == [0, 0, 1])
        expect(try PineEpub(data: Data(contentsOf: file)).toc == epub.toc)
        precondition(epub.cover == "OEBPS/image/red.png")
        let small = try epub.image(at: epub.cover!, maxPixelSize: 100)!
        precondition(small.size == CGSize(width: 100, height: 50), "\(small.size)")
        expect(try epub.image(at: epub.cover!)!.size == CGSize(width: 400, height: 200))

        let view = PineTextView(frame: CGRect(x: 0, y: 0, width: 300, height: 400))
        /// 赤い画像が、元の縦横比のまま見えているか。
        func checkImage(_ note: String) {
            var pixels = [UInt8](repeating: 0, count: 300 * 400 * 4)
            let box: CGRect = pixels.withUnsafeMutableBytes { bytes in
                let context = CGContext(data: bytes.baseAddress, width: 300, height: 400, bitsPerComponent: 8,
                                        bytesPerRow: 1200, space: CGColorSpaceCreateDeviceRGB(),
                                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
                view.layer.render(in: context)
                var box = CGRect.null
                for y in 0..<400 {
                    for x in 0..<300 where bytes[y * 1200 + x * 4] > 150 && bytes[y * 1200 + x * 4 + 1] < 90 {
                        box = box.union(CGRect(x: x, y: y, width: 1, height: 1))
                    }
                }
                return box
            }
            precondition(box.width > 100 && abs(box.width - box.height * 2) < 4, "\(note): \(box)")
        }
        let document = try epub.document
        try view.show(document, at: PinePosition(chapter: ids[0], offset: 0))
        checkImage("cover")
        // 書式を替えて組み直しても、同じ章の画像を表示し続ける。
        view.style.fontSize = 20
        checkImage("restyled cover")
        try view.show(document, at: PinePosition(chapter: ids[1], offset: 0))
        precondition(view.renderer.imageProvider?.image(forAssetId: 0) == nil)
        precondition(view.renderer.nativeAccessibilityItems.contains { $0.label == "始発の傘" })
        view.style = PineTextStyle()

        let station = epub.position(of: epub.toc[2])!
        precondition(station.chapter == ids[2] && station.offset > 0)
        expect(epub.position(of: epub.toc[1]) == nil)
        expect(epub.position(ofLink: "OEBPS/text/two.xhtml#station") == station)
        expect(epub.position(ofLink: "OEBPS/text/一.xhtml#none") == PinePosition(chapter: ids[1], offset: 0))
        expect(epub.position(ofLink: "https://example.org/") == nil)
        let source = try document.source(for: ids[2])
        let text = String(String.UnicodeScalarView(source.unicodeScalars.dropFirst(Int(station.offset)).prefix(3)))
        precondition(text == "停車場", text)

        // 区切り線や、紙面に収まらない表を含む本でも、全章のページ番号を作れる。
        let book = try PineBook(document, size: view.bounds.size)
        precondition(book.isRightBound == vertical && book.page(0)!.position.chapter == ids[0])
        try view.show(book, page: 0)
        checkImage("first page")
        let page = book.pageNumber(at: station)!
        try view.show(book, page: page)
        let clip = view.renderer.visibleViewportRect
        precondition(view.renderer.nativeAccessibilityItems.contains {
            $0.label.contains("停車場") && clip.intersects(CGRect(x: CGFloat($0.x), y: CGFloat($0.y), width: 1, height: 1))
        })
        try view.show(book, page: book.pageCount - 1)
        checkImage("last page")

        // 一章が読めなくても、残りの章は続けて読める。
        let difficult = try PineEpub(contentsOf: url("difficult"))
        let deep = "OEBPS/text/deep.xhtml", wide = "OEBPS/text/wide.xhtml", chain = "OEBPS/text/chain.xhtml"
        let rest = try PineBook(difficult.document, size: view.bounds.size)
        expect(Set(rest.failedChapters.keys) == [deep, wide] && rest.failedChapters[deep] as? PineEpubError == .tooLarge)
        let notice = rest.pageNumber(at: PinePosition(chapter: deep, offset: 0))!
        try view.show(rest, page: notice)
        expect(view.renderer.nativeAccessibilityItems.map(\.label).joined().contains("表示できません"))
        expect(rest.page(notice)!.isVertical && rest.page(notice + 1)!.position.chapter == wide)
        try view.show(rest, page: notice + 1)
        expect(view.renderer.nativeAccessibilityItems.map(\.label).joined().contains("表示できません"))
        expect(rest.page(notice + 2)!.position.chapter == chain)
        try view.show(rest, page: notice + 2)
        expect(view.renderer.nativeAccessibilityItems.map(\.label).joined().contains("雨量0"))
        try view.show(rest, page: rest.pageNumber(at: PinePosition(chapter: ids[2], offset: 0))! - 1)
        expect(view.renderer.nativeAccessibilityItems.map(\.label).joined().contains("雨量79"))
        try view.show(rest, page: rest.pageCount - 1)
        checkImage("after a failed chapter")
        try rest.replaceChapter(deep, with: "<html><body><p>直した章</p></body></html>")
        expect(Array(rest.failedChapters.keys) == [wide])
        do {
            try view.show(difficult.document, at: PinePosition(chapter: deep, offset: 0))
            preconditionFailure("a deep chapter was shown")
        } catch { precondition(error as? PineEpubError == .tooLarge, "\(error)") }

        let group = DispatchGroup()
        for _ in 0..<4 {
            DispatchQueue.global().async(group: group) { [epub = epub!] in
                for id in ids { precondition(try! epub.document.source(for: id).contains("<style>")) }
                precondition(try! epub.data(at: "OEBPS/image/red.png").count > 100)
            }
        }
        group.wait()
        do {
            _ = try epub.data(at: "none")
            preconditionFailure("missing resource was returned")
        } catch { precondition(error as? PineEpubError == .notFound) }
        body.style = PineTextStyle()
        try body.show(document, at: station)
        view.text = ""
        precondition(view.renderer.imageProvider == nil)
        // 文書の画像から離れたら、アプリが設定したものに戻す。
        final class AppImages: PineNativeImageProvider {
            func image(forAssetId assetId: UInt32) -> UIImage? { nil }
        }
        let own = AppImages()
        view.renderer.imageProvider = own
        try view.show(document, at: PinePosition(chapter: ids[0], offset: 0))
        view.style.fontSize = 20
        try view.show(document, at: PinePosition(chapter: ids[2], offset: 0))
        precondition(view.renderer.imageProvider !== own)
        view.text = "本の外"
        precondition(view.renderer.imageProvider === own)
        epub = nil
        precondition(released != nil, "the document no longer keeps its book")
    }

    /// 文字を拡大しても、通しページの番号と表示する本文が一致する。
    private func verifyScaledBook(vertical: Bool) throws {
        let body = "<body style='writing-mode:\(vertical ? "vertical-rl" : "horizontal-tb")'>"
        let paragraph = "<p>雨の<ruby>停車場<rt>ていしゃば</rt></ruby>で、傘を探す人がいた。</p>"
        // 表の章は最大の倍率では収まらず、番号の計算と表示の両方で倍率を下げる。
        let table = "<table><tr>" + String(repeating: "<td>雨</td>", count: 8) + "</tr></table>"
        let sources = ["text": body + "<h2>春</h2>" + String(repeating: paragraph, count: 20) + "</body>",
                       "table": body + String(repeating: paragraph + table, count: 12) + "</body>"]
        let document = try PineDocument(chapters: ["text", "table"]) { sources[$0]! }
        let size = CGSize(width: 301.5, height: 420)
        let view = PineTextView(frame: CGRect(origin: .zero, size: size))
        var style = PineTextStyle()
        style.followsSystemTextSize = true
        precondition((try? PineBook(document, style: style, size: size)) == nil)
        for sheet in [nil, "body{column-count:2;column-gap:0.5em}"] {
            style.styleSheet = sheet
            var counts = [Int]()
            for category in [UIContentSizeCategory.large, .accessibilityMedium, .accessibilityExtraExtraExtraLarge] {
                let traits = UITraitCollection(preferredContentSizeCategory: category)
                let book = try PineBook(document, style: style.resolvingSystemTextSize(for: traits), size: size)
                counts.append(book.pageCount)
                for number in 0..<book.pageCount {
                    try view.show(book, page: number)
                    // 表の行は先頭のセルより前のタグから始まるため、位置ではなくページ番号で比べる。
                    let shown = view.position(in: view.bounds.insetBy(dx: 1, dy: 1))!
                    precondition(book.pageNumber(at: shown) == number, "\(category) \(number): \(shown)")
                }
            }
            precondition(counts[0] < counts[1] && counts[1] < counts[2], "\(counts)")
        }
    }

    private func verifyBook(vertical: Bool) throws {
        let paragraph = "<p>雨の<ruby>停車場<rt>ていしゃば</rt></ruby>で、傘&amp;<b>帽子</b>を探す人がいた。</p>"
        func chapter(_ count: Int, _ title: String) -> String {
            "<body style='writing-mode:\(vertical ? "vertical-rl" : "horizontal-tb")'><h2>\(title)</h2>"
                + String(repeating: paragraph, count: count) + "</body>"
        }
        let sources = ["a": chapter(40, "春"), "blank": "<body/>", "b": chapter(30, "夏"), "c": chapter(5, "秋")]
        let document = try PineDocument(chapters: ["a", "blank", "b", "c"]) { sources[$0]! }
        let size = CGSize(width: 301.5, height: 420)
        var style = PineTextStyle()
        style.fontSize = 18
        style.alignment = .justify

        // 画面を止めずに全章を組める。採寸の処理は組版したスレッドだけで動く。
        var made: Result<PineBook, Error>?
        let group = DispatchGroup()
        DispatchQueue.global().async(group: group) {
            made = Result { try PineBook(document, style: style, size: size) }
        }
        group.wait()
        var book: PineBook! = try made!.get()
        made = nil
        weak var released = book

        let view = PineTextView(frame: CGRect(origin: .zero, size: size))
        func checkPages() throws {
            for number in 0..<book.pageCount {
                let page = book.page(number)!
                precondition(page.number == number && page.isVertical == vertical)
                precondition(book.pageNumber(at: page.position) == number)
                try view.show(book, page: number)
                let shown = view.position(in: view.bounds.insetBy(dx: 1, dy: 1))!
                precondition(shown == page.position, "page \(number): \(shown) != \(page.position)")
            }
        }
        try checkPages()
        let count = book.pageCount
        precondition(count > 6 && book.page(count) == nil && book.page(-1) == nil)
        precondition(book.pageNumber(at: PinePosition(chapter: "blank", offset: 0)) == nil)
        precondition(book.pageNumber(at: PinePosition(chapter: "unknown", offset: 0)) == nil)

        precondition(book.isRightBound == vertical)
        let spread = book.spread(containing: 3)!
        precondition([spread.left, spread.right] == (vertical ? [3, 2] : [2, 3]))
        let opposite = book.spread(containing: 2, rightBound: !vertical)!
        precondition(opposite.left == spread.right && opposite.right == spread.left)
        precondition(book.spread(containing: count) == nil)
        // 見開きは章の境目をまたいでも一組になる。
        let boundary = book.pageNumber(at: PinePosition(chapter: "b", offset: 0))!
        precondition(book.page(boundary - 1)!.position.chapter == "a" && book.page(boundary)!.numberInChapter == 0)

        // 組版中も直前の結果を参照できる。
        let last = PinePosition(chapter: "c", offset: 0)
        let before = book.pageNumber(at: last)!
        DispatchQueue.global().async(group: group) { [editing = book!] in
            for lines in [70, 60, 80] { try! editing.replaceChapter("a", with: chapter(lines, "改稿")) }
        }
        while group.wait(timeout: .now()) == .timedOut {
            precondition(book.pageNumber(at: last)! >= before)
        }
        let after = book.pageNumber(at: last)!
        precondition(after > before && book.pageCount == count + after - before)
        try checkPages()
        try view.show(book, page: 0)
        precondition(view.renderer.nativeAccessibilityItems.contains { $0.label.contains("改稿") })

        let pages = (0..<book.pageCount).map { book.page($0) }
        do {
            try book.replaceChapter("a", with: "<body><p>閉じていない")
            preconditionFailure("broken chapter was accepted")
        } catch {}
        precondition((0..<book.pageCount).map { book.page($0) } == pages)
        try view.show(book, page: boundary)
        try view.show(book, page: 0)
        precondition(view.renderer.nativeAccessibilityItems.contains { $0.label.contains("改稿") })

        // 寸法の異なるビューでは、番号と違う本文を表示せずエラーにする。
        view.frame.size.width += 20
        do {
            try view.show(book, page: 0)
            preconditionFailure("mismatched size was accepted")
        } catch {}
        view.text = ""
        book = nil
        // 背景の処理が終わった直後は、参照が一瞬残ることがある。
        for _ in 0..<100 where released != nil { usleep(10_000) }
        precondition(released == nil, "book is leaked")
    }

    /// 結合セルのまとまりが次のページへ移っても、番号と画面の本文がずれないことを確かめる。
    private func verifyTableBook(vertical: Bool) throws {
        let rows = "<tr><td rowspan='2'>停車場</td><td>傘</td></tr><tr><td>帽子</td></tr>"
            + "<tr><td colspan='2'>人がいた<table><tr><td>朝</td><td>夜</td></tr></table></td></tr>"
        let source = "<body style='writing-mode:\(vertical ? "vertical-rl" : "horizontal-tb")'><table>"
            + String(repeating: rows, count: 20) + "</table></body>"
        let document = try PineDocument(chapters: ["table", "next"]) { $0 == "table" ? source : "<body><p>次</p></body>" }
        let size = CGSize(width: 301.5, height: 420)
        let book = try PineBook(document, size: size)
        let view = PineTextView(frame: CGRect(origin: .zero, size: size))
        precondition(book.pageCount > 4)
        for number in 0..<book.pageCount {
            try view.show(book, page: number)
            let shown = view.position(in: view.bounds.insetBy(dx: 1, dy: 1))!
            precondition(book.pageNumber(at: shown) == number, "table page \(number): \(shown)")
        }
    }
}
