import Pine
import MetalKit
import XCTest
@testable import PineLibrary

final class BookTests: XCTestCase {
    func testSearchAndOfflineBooks() async throws {
        let catalog = try Book.catalog()
        XCTAssertEqual(Set(catalog.map(\.id)).count, catalog.count)
        let query = Book.query("ﾅﾂﾒ　こころ")
        XCTAssertTrue(catalog.contains { book in
            book.id == "773" && query.allSatisfy { book.terms.contains($0) }
        })
        let bundled = catalog.filter { (0..<5).contains($0.rank) }
        XCTAssertEqual(bundled.count, 5)
        for book in bundled {
            let parts = try await book.load().sections
            XCTAssertTrue(parts.first?.contains("<ruby>") == true, book.title)
            XCTAssertTrue(parts.last?.contains("底本") == true, book.title)
            if book.id == "773" { XCTAssertGreaterThan(parts.count, 10) }
        }
    }

    func testMarkupAndSplitting() throws {
        let long = String(repeating: "本", count: 4000)
        let source = """
        <body><div class="metadata">表題</div><div class="main_text">
        <div><ruby><rb>空</rb><rp>（</rp><rt>そら</rt><rp>）</rp></ruby>&amp;<img alt="星"/><img src="../../../gaiji/1-84/1-84-77.png" alt="説明"/></div>
        \(long)<br/>終</div><div class="bibliographical_information">底本</div></body>
        """
        let parts = try BookParser().parse(source).sections
        XCTAssertEqual(parts, ["<ruby>空<rt>そら</rt></ruby>&amp;星挘", long, "終", "底本"].map {
            "<html><body><p>\($0)</p></body></html>"
        })
        XCTAssertThrowsError(try BookParser().parse("<body><div class='bibliographical_information'>底本</div></body>"))
    }
}

final class ReadingStyleTests: XCTestCase {
    func testRestoreAndPresets() throws {
        let key = UUID().uuidString
        let store = try XCTUnwrap(UserDefaults(suiteName: key))
        defer { store.removePersistentDomain(forName: key) }
        let catalog = ReadingStyle.shared
        var draft = catalog.restore(in: store)
        XCTAssertEqual(catalog.presetIndex(draft), 0)
        draft["font-size"] = "24"
        draft["paragraphRows"] = "2"
        draft["line-height"] = "1.5"
        draft["--pine-ruby-scale"] = "0.625"
        draft["--pine-ruby-gap"] = "0.125"
        XCTAssertEqual(catalog.restore(in: store)["font-size"], "18")
        catalog.save(draft, in: store)
        let style = catalog.style(draft, extent: 410)
        let pitch = try XCTUnwrap(style.lineHeight)
        XCTAssertGreaterThanOrEqual(pitch, 1.8125)
        XCTAssertEqual(style.paragraphSpacing, 2 * pitch)
        XCTAssertTrue(style.styleSheet!.contains("font-size:24"))
        catalog.save(catalog.presets[2].values, in: store)
        XCTAssertEqual(catalog.restore(in: store)["writing-mode"], "horizontal-tb")
        XCTAssertEqual(catalog.restore(custom: true, in: store), draft)
        XCTAssertEqual(catalog.normalized(["line-break": "other"])["line-break"], "normal")
    }

    func testSystemTextSizeIsIndependentOfPresets() {
        let catalog = ReadingStyle.shared
        let traits = UITraitCollection(preferredContentSizeCategory: .accessibilityExtraExtraExtraLarge)
        var values = catalog.normalized(catalog.presets[0].values)
        XCTAssertEqual(values["system-text-size"], "off")
        XCTAssertEqual(catalog.style(values, extent: 410, traits: traits), catalog.style(values, extent: 410))
        values["system-text-size"] = "on"
        XCTAssertEqual(catalog.presetIndex(values), 0)
        values = catalog.applying(catalog.presets[2].values, to: values)
        XCTAssertEqual(catalog.presetIndex(values), 2)
        XCTAssertEqual(values["system-text-size"], "on")
        XCTAssertNotEqual(catalog.style(values, extent: 410, traits: traits), catalog.style(values, extent: 410))
    }
}

final class BookViewportTests: XCTestCase {
    /// 指定できる最大の文字と端末の最大の倍率を重ねても、ページを組めて同じ箇所に戻れる。
    @MainActor
    func testLargestSystemTextKeepsPosition() throws {
        let size = CGSize(width: 375, height: 520)
        let paragraph = "<p>" + String(repeating: "<ruby>承<rt>うけたまわ</rt></ruby>る雨の夜、", count: 60) + "</p>"
        let source = "<html><body><h3>第一章</h3>\(paragraph)\(paragraph)</body></html>"
        for (vertical, paged) in [(true, true), (true, false), (false, true), (false, false)] {
            var values = ReadingStyle.shared.presets[0].values
            values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
            values["font-size"] = "32"
            values["system-text-size"] = "on"
            let extent = Double(vertical ? size.width - 36 : size.height)
            let body = BookViewport(frame: CGRect(origin: .zero, size: size))
            var stops = [Int]()
            for category in [UIContentSizeCategory.large, .accessibilityExtraExtraExtraLarge] {
                let traits = UITraitCollection(preferredContentSizeCategory: category)
                var style = ReadingStyle.shared.style(values, extent: extent, traits: traits)
                style.pageExtent = paged ? extent : nil
                let format = BookViewport.Format(size: size, vertical: vertical, paged: paged, style: style, sideInset: 18)
                let layout = try format.measure([source])
                stops.append(layout.lastStop)
                try body.install([source], format: format, layout: layout, at: PinePosition(chapter: "0", offset: 1200))
                let shown = try XCTUnwrap(body.position).offset
                XCTAssertLessThanOrEqual(shown, 1200)
                XCTAssertGreaterThan(shown, paged ? 0 : 1100, "\(vertical) \(category)")
            }
            XCTAssertGreaterThan(stops[1], stops[0] * 3)
        }
    }

    @MainActor
    func testPaperCoversMarginsBehindControls() throws {
        let screen = UIView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        let body = BookViewport(frame: CGRect(x: 0, y: 110, width: 390, height: 632))
        let footer = UIView()
        screen.addSubview(body)
        screen.addSubview(footer)
        guard let paper = PageCurl(size: body.bounds.size) else { throw XCTSkip("Metal が必要です") }
        XCTAssertTrue(paper.capture(in: body, right: true, sheets: 1) {
            XCTAssertEqual(UIGraphicsGetCurrentContext()?.boundingBoxOfClipPath, body.bounds)
        })
        XCTAssertEqual(paper.frame, screen.bounds)
        XCTAssertTrue(screen.subviews[1] === paper)
        XCTAssertFalse(paper.isUserInteractionEnabled)
        paper.stop()
        XCTAssertNil(paper.superview)
    }

    func testIndependentPageTapSides() throws {
        let key = UUID().uuidString
        let store = try XCTUnwrap(UserDefaults(suiteName: key))
        defer { store.removePersistentDomain(forName: key) }
        XCTAssertEqual(PageTapSettings.restore(from: store), PageTapSettings())
        for right in [true, false] {
            let taps = PageTapSettings(verticalNextOnRight: right, horizontalNextOnRight: false)
            taps.save(to: store)
            let saved = PageTapSettings.restore(from: store)
            XCTAssertEqual(saved, taps)
            XCTAssertEqual(saved.step(at: 0.85, vertical: true), right ? 1 : -1)
            XCTAssertEqual(saved.step(at: 0.15, vertical: false), 1)
        }
        let reversed = PageTapSettings(verticalNextOnRight: false, horizontalNextOnRight: true)
        reversed.save(to: store)
        let taps = PageTapSettings.restore(from: store)
        XCTAssertEqual(taps.step(at: 0.15, vertical: true), 1)
        XCTAssertEqual(taps.step(at: 0.85, vertical: false), 1)
        XCTAssertNil(taps.step(at: 0.5, vertical: true))
        XCTAssertNil(taps.step(at: 0.5, vertical: false))
    }

    @MainActor
    func testBounceMovesTextWithoutMovingReadingPosition() throws {
        let size = CGSize(width: 360, height: 640)
        let view = BookViewport(frame: CGRect(origin: .zero, size: size))
        let parts = ["<html><body><p>一行だけの短い作品。</p></body></html>"]
        for vertical in [true, false] {
            var values = ReadingStyle.shared.presets[0].values
            values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
            let style = ReadingStyle.shared.style(values, extent: vertical ? size.width : size.height)
            let format = BookViewport.Format(size: size, vertical: vertical, paged: false, style: style)
            let layout = try format.measure(parts)
            try view.install(parts, format: format, layout: layout, at: nil)
            XCTAssertTrue(view.bounces)
            XCTAssertEqual(view.alwaysBounceHorizontal, vertical)
            XCTAssertEqual(view.alwaysBounceVertical, !vertical)
            let surface = try XCTUnwrap(view.subviews.first { $0.frame.height == size.height })
            let frame = surface.frame
            for offset in [-35.0, 35.0] {
                view.contentOffset = vertical ? CGPoint(x: offset, y: 0) : CGPoint(x: 0, y: offset)
                XCTAssertNotEqual(view.bounds.origin, .zero)
                XCTAssertEqual(surface.frame, frame)
                XCTAssertEqual(view.currentStop, 0)
                XCTAssertEqual(view.position?.offset, 0)
            }
        }
    }

    /// 文字参照を含む段落では全文字が同じ原文範囲を持ち、ルビはページをまたぐ。それでも組み直しで前のページへ戻らない。
    @MainActor
    func testPositionKeepsPageInSharedRangesAndRuby() throws {
        let size = CGSize(width: 360, height: 640)
        let text = "静かな海辺を<ruby>長々逍遥散策<rt>ながながしょうようさんさく</rt></ruby>した。"
        let parts = ["<html><body><p>A&amp;B\(String(repeating: text, count: 160))</p></body></html>",
                     "<html><body><p>\(String(repeating: text, count: 160))</p></body></html>"]
        for vertical in [true, false] {
            var values = ReadingStyle.shared.presets[0].values
            values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
            let style = ReadingStyle.shared.style(values, extent: vertical ? size.width : size.height)
            let format = BookViewport.Format(size: size, vertical: vertical, paged: true, style: style)
            let layout = try format.measure(parts)
            XCTAssertGreaterThan(layout.lastStop, 6)
            let view = BookViewport(frame: CGRect(origin: .zero, size: size))
            try view.install(parts, format: format, layout: layout, at: nil)
            for stop in 0...layout.lastStop {
                view.jump(stop)
                let position = view.position
                try view.install(parts, format: format, layout: layout, at: position)
                XCTAssertEqual(view.currentStop, stop, "vertical=\(vertical)")
                XCTAssertEqual(view.position, position, "vertical=\(vertical) \(stop)")
            }
        }
    }

    func testStopsAndSectionBoundaries() {
        let pages = BookLayout(lengths: [900.01, 299.99], extent: 300, paged: true)
        XCTAssertEqual(pages.lastStop, 3)
        XCTAssertEqual(pages.constrained(895), 600)
        XCTAssertEqual(pages.constrained(1200), 900)
        XCTAssertEqual(pages.section(at: 899), 0)
        XCTAssertEqual(pages.section(at: 900), 1)
        let scroll = BookLayout(lengths: [734, 183], extent: 300, paged: false)
        XCTAssertEqual(scroll.lastStop, 617)
        XCTAssertEqual(scroll.constrained(513), 513)
        XCTAssertEqual(scroll.constrained(2000), 617)
        XCTAssertEqual(BookLayout(lengths: [30], extent: 300, paged: false).lastStop, 0)
    }

    @MainActor
    func testMarginsScrollWithVerticalText() throws {
        let size = CGSize(width: 360, height: 640)
        let parts = ["<html><body><p>\(String(repeating: "風", count: 1500))</p></body></html>"]
        let style = ReadingStyle.shared.style(ReadingStyle.shared.presets[0].values, extent: 324)
        let format = BookViewport.Format(size: size, vertical: true, paged: false, style: style, sideInset: 18)
        let layout = try format.measure(parts)
        let view = BookViewport(frame: CGRect(origin: .zero, size: size))
        try view.install(parts, format: format, layout: layout, at: nil)
        let surface = try XCTUnwrap(view.subviews.first { $0.frame.height == size.height })
        XCTAssertEqual(surface.frame.maxX, view.bounds.maxX - 18, accuracy: 1)
        view.jump(90)
        XCTAssertEqual(surface.frame, view.bounds)
        view.jump(layout.lastStop)
        XCTAssertEqual(surface.frame.minX, view.bounds.minX + 18, accuracy: 1)
    }

    @MainActor
    func testPagesReachBothSectionsAndRestoreAcrossModes() throws {
        let size = CGSize(width: 330, height: 600)
        let parts = ["風", "海"].map { "<html><body><p>\(String(repeating: $0, count: 1300))</p></body></html>" }
        for vertical in [true, false] {
            var values = ReadingStyle.shared.presets[0].values
            values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
            let extent = Double(vertical ? size.width : size.height)
            var style = ReadingStyle.shared.style(values, extent: extent)
            let continuous = BookViewport.Format(size: size, vertical: vertical, paged: false, style: style)
            let scroll = try continuous.measure(parts)
            style.pageExtent = extent
            let format = BookViewport.Format(size: size, vertical: vertical, paged: true, style: style)
            let pages = try format.measure(parts)
            let view = BookViewport(frame: CGRect(origin: .zero, size: size))
            try view.install(parts, format: format, layout: pages, at: nil)
            XCTAssertTrue(view.isPagingEnabled)
            XCTAssertEqual(view.contentSize.height, size.height)
            let start = view.contentOffset.x
            view.contentOffset.x += (vertical ? -1 : 1) * size.width * 0.35
            let pagesInView = view.subviews.filter { $0 is PineTextView && view.bounds.intersects($0.frame) }
            XCTAssertEqual(pagesInView.count, 2)
            XCTAssertEqual(view.currentStop, 0)
            view.contentOffset.x = start
            XCTAssertFalse(view.bounces)
            XCTAssertEqual(view.position?.chapter, "0")
            view.effect = .none
            view.turn(1)
            XCTAssertEqual(view.currentStop, 1)
            view.scrub(pages.lastStop, finished: false)
            XCTAssertEqual(view.currentStop, 1)
            view.effect = .curl
            view.scrub(pages.lastStop, finished: false)
            XCTAssertEqual(view.currentStop, pages.lastStop)
            view.cancelScrub()
            XCTAssertEqual(view.currentStop, 1)
            view.scrub(pages.lastStop, finished: true)
            XCTAssertEqual(view.currentStop, pages.lastStop)
            let saved = try XCTUnwrap(view.position)
            XCTAssertEqual(saved.chapter, "1")
            XCTAssertGreaterThan(saved.offset, 0)
            try view.install(parts, format: format, layout: pages, at: saved)
            XCTAssertEqual(view.currentStop, pages.lastStop)
            try view.install(parts, format: continuous, layout: scroll, at: saved)
            XCTAssertFalse(view.isPagingEnabled)
            XCTAssertEqual(view.position?.chapter, "1")
            view.jump(Int(scroll.starts[1]) - 100)
            let boundary = try XCTUnwrap(view.position)
            XCTAssertEqual(boundary.chapter, "0")
            // 画面内の両端を UIKit の位置に変換し、区間の境目だけで改行することを確かめる。
            let overlay = try XCTUnwrap(view.subviews.compactMap { $0 as? PineSelectionView }.first)
            let input = try XCTUnwrap(overlay.subviews.compactMap { $0 as? UITextInput }.first)
            let startPoint = CGPoint(x: vertical ? size.width - 12 : 12, y: 12)
            let endPoint = CGPoint(x: vertical ? 12 : size.width - 12, y: size.height - 12)
            let first = try XCTUnwrap(input.closestPosition(to: startPoint))
            let last = try XCTUnwrap(input.closestPosition(to: endPoint))
            input.selectedTextRange = input.textRange(from: first, to: last)
            let selection = try XCTUnwrap(overlay.selectedText)
            XCTAssertNotNil(selection.range(of: "^風+\n海+$", options: .regularExpression))
            XCTAssertTrue(view.hasSelection)
            try view.install(parts, format: continuous, layout: scroll, at: boundary)
            XCTAssertFalse(view.hasSelection)
            XCTAssertLessThan(abs(view.currentStop - (Int(scroll.starts[1]) - 100)), 50)
            view.jump(Int(scroll.starts[1]))
            XCTAssertEqual(view.position?.chapter, "1")
            view.jump(0)
            XCTAssertEqual(view.position?.chapter, "0")
        }
    }
}

final class HeadingTests: XCTestCase {
    func testBundledOutline() async throws {
        let books = try Book.catalog()
        for (id, count) in [("773", 113), ("456", 9), ("127", 0)] {
            let book = try XCTUnwrap(books.first { $0.id == id })
            let content = try await book.load()
            XCTAssertEqual(content.headings.count, count)
            if id == "773" {
                XCTAssertEqual(content.headings.filter { $0.level == 3 }.count, 3)
                XCTAssertEqual(content.headings.caption(at: 1), "上　先生と私  /  一")
            }
            if id == "456" { XCTAssertEqual(content.headings.first?.title, "一、午后の授業") }
        }
    }

    @MainActor
    func testHeadingNavigation() throws {
        let long = String(repeating: "本", count: 1700)
        let book = try BookParser().parse("""
        <body><div class="main_text"><h3>上</h3><p>𠮷\(long)</p>
        <h4><a>月&amp;<ruby>星<rt>ほし</rt></ruby></a></h4><p>\(long)</p>
        <h5>小節</h5><p>\(long)</p><h3>下</h3><p>\(long)</p></div></body>
        """)
        XCTAssertEqual(book.headings.map(\.level), [3, 4, 5, 3])
        XCTAssertEqual(book.headings[1].title, "月&星")
        XCTAssertEqual(book.headings.caption(at: 2), "上  /  月&星  /  小節")
        for item in book.headings {
            let text = book.sections[item.section].unicodeScalars
            XCTAssertEqual(String(text.dropFirst(Int(item.offset)).prefix(1)), String(item.title.prefix(1)))
            XCTAssertEqual(book.restore(book.bookmark(item.position)), item.position)
        }
        let size = CGSize(width: 360, height: 640)
        let view = BookViewport(frame: CGRect(origin: .zero, size: size))
        for vertical in [true, false] {
            for paged in [true, false] {
                var values = ReadingStyle.shared.presets[0].values
                values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
                let extent = vertical ? 324.0 : 640.0
                var style = ReadingStyle.shared.style(values, extent: extent)
                style.pageExtent = paged ? extent : nil
                let format = BookViewport.Format(size: size, vertical: vertical, paged: paged, style: style, sideInset: 18)
                let layout = try format.measure(book.sections)
                try view.install(book.sections, format: format, layout: layout, at: nil, headings: book.headings)
                for i in [3, 1, 2, 0] {
                    view.jump(toHeading: i)
                    XCTAssertEqual(view.currentHeading, i)
                    let position = try XCTUnwrap(view.position)
                    XCTAssertEqual(book.restore(book.bookmark(position)), position)
                    XCTAssertEqual(position.chapter, String(book.headings[i].section))
                    if paged && i == 3 { XCTAssertEqual(position.offset, book.headings[i].offset) }
                    let stop = view.currentStop
                    try view.install(book.sections, format: format, layout: layout, at: position, headings: book.headings)
                    XCTAssertEqual(view.currentHeading, i)
                    if paged { XCTAssertEqual(view.currentStop, stop) }
                }
            }
        }
    }
}

final class BookComparisonTests: XCTestCase {
    @MainActor
    func testComparisonUsesElapsedTimeAndCountsMissingUpdates() {
        for (index, rate) in [1, 5, 15].enumerated() {
            let speed = ComparisonSpeed(index)
            XCTAssertEqual(speed.offset(at: 0.5, extent: 320, span: 10000), CGFloat(rate * 160))
        }
        XCTAssertEqual(ComparisonSpeed(1).offset(at: 0.3, extent: 320, span: 320), 160)
        var timing = ComparisonTiming()
        timing.append(0.05, budget: 1.0 / 60)
        XCTAssertEqual(timing.missed, 2)
        XCTAssertEqual(timing.fps, 20)
    }

    @MainActor
    func testPathUsesSameAxisAndReversesNearEnd() throws {
        let make = BookComparison.Path.init
        XCTAssertNil(make(.zero, true, false, 0, 320))
        let vertical = try XCTUnwrap(make(CGPoint(x: 900, y: 0), true, true, 900, 300))
        XCTAssertEqual(vertical.point(at: 1, speed: ComparisonSpeed(0)), CGPoint(x: 600, y: 0))
        XCTAssertEqual(vertical.point(at: 2, speed: ComparisonSpeed(0)), CGPoint(x: 300, y: 0))
        let end = try XCTUnwrap(make(.zero, true, true, 900, 300))
        XCTAssertEqual(end.target, CGPoint(x: 900, y: 0))
        let horizontal = try XCTUnwrap(make(CGPoint(x: 0, y: 500), false, false, 550, 300))
        XCTAssertEqual(horizontal.target, .zero)
    }

    @MainActor
    func testVerticalMetalMovesWithinStripAndCoversViewportInBothDirections() throws {
        let size = CGSize(width: 360, height: 640)
        var values = ReadingStyle.shared.presets[0].values
        values["writing-mode"] = "vertical-rl"
        var style = ReadingStyle.shared.style(values, extent: 360)
        style.pageExtent = nil
        let format = BookViewport.Format(size: size, vertical: true, paged: false, style: style)
        let source = "<html><body><p>" + String(repeating: "雨が降っていた。", count: 200) + "</p></body></html>"
        let layout = try format.measure([source])
        XCTAssertGreaterThan(layout.lastStop, 320)
        let view = BookViewport(frame: CGRect(origin: .zero, size: size))
        try view.install([source], format: format, layout: layout, at: nil)
        XCTAssertTrue(view.setMetal(true))
        func findSurface(_ parent: UIView) -> MTKView? {
            if let surface = parent as? MTKView { return surface }
            for child in parent.subviews {
                if let surface = findSurface(child) { return surface }
            }
            return nil
        }
        let surface = try XCTUnwrap(findSurface(view))
        let margin = surface.bounds.width - size.width
        XCTAssertGreaterThan(margin, 1)
        for stop in [1, Int(margin) - 1, Int(margin), Int(margin) + 1, 320, 20, 0] {
            view.jump(stop)
            let box = surface.convert(surface.bounds, to: view)
            // UIScrollView が位置を画素に丸めると、境界の前後どちらの帯にも
            // なり得る。帯を入れ替えた幅を除いて本文の移動量を比較する。
            let shift = box.minX - view.bounds.minX - CGFloat(stop)
            XCTAssertEqual(shift.remainder(dividingBy: margin), 0, accuracy: 1 / max(1, view.traitCollection.displayScale))
            XCTAssertLessThanOrEqual(box.minX, view.bounds.minX)
            XCTAssertGreaterThanOrEqual(box.maxX, view.bounds.maxX)
        }
        XCTAssertTrue(view.setMetal(false))
        XCTAssertNil(findSurface(view))
    }

    @MainActor
    func testCompareDoesNotMoveBookmark() throws {
        let size = CGSize(width: 360, height: 640)
        let source = "<html><body><p>" + String(repeating: "庭で<ruby>猫<rt>ねこ</rt></ruby>を見る。", count: 100) + "</p></body></html>"
        for vertical in [true, false] {
            for paged in [true, false] {
                let extent = Double(vertical ? size.width : size.height)
                var values = ReadingStyle.shared.presets[0].values
                values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
                var style = ReadingStyle.shared.style(values, extent: extent)
                style.pageExtent = paged ? extent : nil
                let f = BookViewport.Format(size: size, vertical: vertical, paged: paged, style: style)
                let layout = try f.measure([source, source])
                let view = BookViewport(frame: CGRect(origin: .zero, size: size))
                try view.install([source, source], format: f, layout: layout, at: nil)
                view.jump(paged ? 1 : 120)
                let saved = try XCTUnwrap(view.position)
                let start = view.contentOffset
                XCTAssertTrue(view.setMetal(true))
                let path = try XCTUnwrap(view.comparisonPath)
                let test = BookComparison(body: view, path: path)
                var first: String?
                test.status = { first = $0 }
                test.start()
                XCTAssertEqual(first, "Metal")
                XCTAssertTrue(view.usesMetal)
                view.setContentOffset(path.target, animated: false)
                test.stop()
                XCTAssertTrue(view.usesMetal)
                XCTAssertEqual(view.contentOffset, start)
                XCTAssertEqual(view.position?.chapter, saved.chapter)
                XCTAssertEqual(view.position?.offset, saved.offset)
                XCTAssertTrue(view.setMetal(false))
                XCTAssertEqual(view.contentOffset, start)
                XCTAssertTrue(view.isUserInteractionEnabled)
                let cg = BookComparison(body: view, path: path)
                cg.status = { first = $0 }
                cg.start()
                XCTAssertEqual(first, "Core Graphics")
                XCTAssertFalse(view.usesMetal)
                cg.stop()
            }
        }
    }
}
