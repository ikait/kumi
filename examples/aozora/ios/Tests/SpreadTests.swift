import Kumi
import XCTest
@testable import KumiLibrary

final class SpreadTests: XCTestCase {
    private let size = CGSize(width: 1180, height: 700)

    private func format(vertical: Bool, columns: Int) -> BookViewport.Format {
        var values = ReadingStyle.shared.presets[0].values
        values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
        var format = BookViewport.Format(size: size, vertical: vertical, paged: true, style: KumiTextStyle(), sideInset: 32)
        format.columns = columns
        format.gutter = 64
        format.style = ReadingStyle.shared.style(values, extent: format.extent)
        format.style.pageExtent = format.extent
        return format
    }

    @MainActor
    private func pages(in view: BookViewport) -> [KumiTextView] {
        view.subviews.compactMap { $0 as? KumiTextView }.filter { view.bounds.intersects($0.frame) }
            .sorted { $0.frame.minX < $1.frame.minX }
    }

    func testStopsHoldTwoPages() {
        let odd = BookLayout(lengths: [900, 600], extent: 300, paged: true, columns: 2)
        XCTAssertEqual(odd.pageCount, 5)
        XCTAssertEqual(odd.lastStop, 2)
        XCTAssertEqual(odd.pages(in: 0), 0..<2)
        XCTAssertEqual(odd.pages(in: 2), 4..<5)
        XCTAssertEqual(odd.end, 1200)
        XCTAssertEqual(odd.constrained(899), 600)
        XCTAssertEqual(odd.constrained(5000), 1200)
        XCTAssertEqual(odd.stop(at: 900), 1)
        let even = BookLayout(lengths: [900.01, 299.99], extent: 300, paged: true, columns: 2)
        XCTAssertEqual(even.lastStop, 1)
        XCTAssertEqual(even.pages(in: 1), 2..<4)
        XCTAssertEqual(BookLayout(lengths: [30], extent: 300, paged: true, columns: 2).pages(in: 0), 0..<1)
    }

    func testOnlyWideLargeScreensFitSpread() {
        func fits(_ width: CGFloat, _ height: CGFloat) -> Bool {
            BookViewport.Format.fitsSpread(CGSize(width: width, height: height))
        }
        XCTAssertTrue(fits(1180, 820))
        XCTAssertTrue(fits(1133, 744))
        XCTAssertFalse(fits(820, 1180), "縦向き")
        XCTAssertFalse(fits(585, 820), "画面分割")
        XCTAssertFalse(fits(956, 440), "横向きの iPhone")
    }

    @MainActor
    func testPagesFollowReadingDirectionAndEndOnOddPage() throws {
        let parts = ["風", "海"].map { "<html><body><p>\(String(repeating: $0, count: 2600))</p></body></html>" }
        for vertical in [true, false] {
            // 最後の見開きが一枚になる長さを、書式ごとの一ページの字数によらずに作る。
            let format = format(vertical: vertical, columns: 2)
            var sections = parts
            if try format.measure(sections).pageCount % 2 == 0 { sections.append(parts[0].replacingOccurrences(of: String(repeating: "風", count: 2500), with: "")) }
            let layout = try format.measure(sections)
            XCTAssertEqual(layout.pageCount % 2, 1)
            let view = BookViewport(frame: CGRect(origin: .zero, size: size))
            view.effect = .none
            try view.install(sections, format: format, layout: layout, at: nil)
            XCTAssertEqual(view.contentSize.width, size.width * CGFloat(layout.lastStop + 1))
            let shown = pages(in: view)
            XCTAssertEqual(shown.count, 2)
            XCTAssertEqual(shown[0].frame.minX - view.bounds.minX, 32, accuracy: 1)
            XCTAssertEqual(view.bounds.maxX - shown[1].frame.maxX, 32, accuracy: 1)
            XCTAssertGreaterThanOrEqual(shown[1].frame.minX - shown[0].frame.maxX, 64)
            let first = try XCTUnwrap(shown[vertical ? 1 : 0].position), second = try XCTUnwrap(shown[vertical ? 0 : 1].position)
            let book = try KumiBook(KumiDocument(chapters: sections.indices.map(String.init)) { sections[Int($0)!] },
                                    style: format.style, size: format.textSize)
            XCTAssertEqual(book.pageCount, layout.pageCount)
            XCTAssertEqual(book.spread(containing: 1), KumiBook.Spread(left: vertical ? 1 : 0, right: vertical ? 0 : 1))
            XCTAssertEqual(first.offset, UInt32("<html><body><p>".count))
            XCTAssertGreaterThan(second.offset, first.offset)
            view.turn(1)
            XCTAssertEqual(view.currentStop, 1)
            XCTAssertEqual(view.pages(at: 1), 2..<4)
            view.jump(layout.lastStop)
            let last = pages(in: view)
            XCTAssertEqual(last.count, 1)
            XCTAssertEqual(last[0].frame.midX > view.bounds.midX, vertical, "最後の一枚は先に読む側に置く")
            view.turn(1)
            XCTAssertEqual(view.currentStop, layout.lastStop)
            view.turn(-1)
            XCTAssertEqual(pages(in: view).count, 2)
            // めくる途中は前後の見開きを一組ずつ動かす。
            view.effect = .slide
            view.contentOffset.x += (vertical ? 1 : -1) * size.width * 0.3
            XCTAssertEqual(view.subviews.filter { $0 is KumiTextView }.count, 4)
        }
    }

    @MainActor
    func testRepeatedRotationKeepsPositionOnSecondPage() throws {
        let parts = ["<html><body><p>\(String(repeating: "あいうえおかきくけこ", count: 700))</p></body></html>"]
        for vertical in [true, false] {
            let single = format(vertical: vertical, columns: 1), double = format(vertical: vertical, columns: 2)
            let one = try single.measure(parts), two = try double.measure(parts)
            let view = BookViewport(frame: CGRect(origin: .zero, size: size))
            try view.install(parts, format: single, layout: one, at: nil)
            view.jump(1)
            let start = try XCTUnwrap(view.position)
            for _ in 0..<4 {
                try view.install(parts, format: double, layout: two, at: view.position)
                XCTAssertTrue(pages(in: view).contains { page in
                    guard let point = page.readingPoint(at: start.offset) else { return false }
                    let local = vertical ? page.scrollView.contentSize.width - point.x : point.y
                    let origin = vertical ? page.scrollView.contentSize.width - page.bounds.width - page.scrollView.contentOffset.x
                                          : page.scrollView.contentOffset.y
                    return local >= origin - 1 && local < origin + double.extent
                })
                try view.install(parts, format: single, layout: one, at: view.position)
                XCTAssertEqual(view.currentStop, 1)
                XCTAssertEqual(view.position, start)
            }
            // 読み進めたら、画面の先頭を新しい読書位置にする。
            try view.install(parts, format: double, layout: two, at: start)
            view.jump(2)
            XCTAssertGreaterThan(try XCTUnwrap(view.position).offset, start.offset)
        }
    }

    @MainActor
    func testRotationKeepsPageStartingInsideRubyOrReferences() throws {
        // ページの境目が、長いルビの途中や、文字参照を含む段落の途中に来るようにする。
        let base = "春夏秋冬東西南北花鳥風月山川草木"
        let ruby = "序</p><p>" + String(repeating: "<ruby>\(String(repeating: base, count: 3))<rt>\(String(repeating: "よみ", count: 16))</rt></ruby>", count: 60)
        let references = "&amp;" + String(repeating: base, count: 180)
        for (name, text) in [("ルビ", ruby), ("文字参照", references)] {
            let parts = ["<html><body><p>\(text)</p></body></html>"]
            for vertical in [true, false] {
                let single = format(vertical: vertical, columns: 1), double = format(vertical: vertical, columns: 2)
                let one = try single.measure(parts), two = try double.measure(parts)
                XCTAssertGreaterThan(one.lastStop, 1, name)
                let view = BookViewport(frame: CGRect(origin: .zero, size: size))
                var inside = 0
                for (first, second, a, b) in [(single, double, one, two), (double, single, two, one)] {
                    for stop in 1...a.lastStop {
                        try view.install(parts, format: first, layout: a, at: nil)
                        view.jump(stop)
                        let start = try XCTUnwrap(view.position)
                        if parts[0].unicodeScalars.dropFirst(Int(start.offset)).first != "<" { inside += 1 }
                        for _ in 0..<3 {
                            try view.install(parts, format: second, layout: b, at: view.position)
                            // 位置がルビのタグを指すときは、その後の最初の文字を調べる。
                            let range = try XCTUnwrap((start.offset..<(start.offset + 16)).map {
                                BookRange(section: 0, start: $0, end: $0 + 1)
                            }.first { range in pages(in: view).contains { !$0.textRects(in: range.start..<range.end).isEmpty } })
                            view.found = range
                            XCTAssertTrue(view.showsFound, "\(name) 縦\(vertical) \(stop)")
                            view.found = nil
                            try view.install(parts, format: first, layout: a, at: view.position)
                            XCTAssertEqual(view.currentStop, stop, "\(name) 縦\(vertical)")
                            XCTAssertEqual(view.position, start)
                        }
                    }
                }
                XCTAssertGreaterThan(inside, 0, "\(name)の途中から始まるページがない")
            }
        }
    }

    @MainActor
    func testHeadingAndMatchOnSecondPage() throws {
        let long = String(repeating: "本", count: 600)
        let book = try BookParser().parse("""
        <body><div class="main_text"><h3>上</h3><p>\(long)</p><h3>中</h3><p>\(long)針\(long)</p><h3>下</h3><p>\(long)</p></div></body>
        """)
        for vertical in [true, false] {
            let format = format(vertical: vertical, columns: 2)
            let layout = try format.measure(book.sections)
            let view = BookViewport(frame: CGRect(origin: .zero, size: size))
            try view.install(book.sections, format: format, layout: layout, at: nil, headings: book.headings)
            var opened = Set<Int>()
            for i in [2, 0, 1] {
                view.jump(toHeading: i)
                // 大見出しは新しいページから始まり、見開きのどちら側にもなり得る。
                let page = try XCTUnwrap(pages(in: view).first { page in
                    guard let point = page.readingPoint(at: book.headings[i].offset) else { return false }
                    let local = vertical ? page.scrollView.contentOffset.x + page.bounds.width - point.x
                                         : point.y - page.scrollView.contentOffset.y
                    return local > -1 && local < format.extent
                }, "\(vertical) \(i)")
                opened.insert(page.frame.midX > view.bounds.midX ? 1 : 0)
                XCTAssertGreaterThanOrEqual(try XCTUnwrap(view.currentHeading), i)
                XCTAssertEqual(view.position, i == 0 ? view.position : book.headings[i].position)
            }
            XCTAssertEqual(opened.count, 2, "左右両方のページで始まる章を確かめる")
            let section = try XCTUnwrap(book.sections.firstIndex { $0.contains("針") })
            let text = book.sections[section].unicodeScalars
            let offset = UInt32(text.distance(from: text.startIndex, to: text.firstIndex(of: "針")!))
            let range = BookRange(section: section, start: offset, end: offset + 1)
            view.found = range
            view.jump(to: range)
            XCTAssertTrue(view.showsFound)
            let marks = pages(in: view).flatMap { page in
                page.scrollView.subviews.compactMap { $0 as? MarkView }.filter { page.scrollView.bounds.intersects($0.frame) }
            }
            XCTAssertEqual(marks.count, 1)
        }
    }

    @MainActor
    func testMarkersAndBookmarksOnBothPages() throws {
        let parts = ["<html><body><p>\(String(repeating: "あいうえおかきくけこ", count: 700))</p></body></html>"]
        for vertical in [true, false] {
            let format = format(vertical: vertical, columns: 2)
            let view = BookViewport(frame: CGRect(origin: .zero, size: size))
            view.effect = .none
            try view.install(parts, format: format, layout: format.measure(parts), at: nil)
            view.jump(1)
            let shown = pages(in: view)
            XCTAssertEqual(shown.count, 2)
            let starts = try shown.map {
                try XCTUnwrap($0.position(in: $0.bounds.insetBy(dx: 1, dy: 1))).offset
            }
            XCTAssertEqual(view.position?.offset, starts.min(), "画面の先頭は先に読むページにある")
            for (i, start) in starts.enumerated() {
                // 離れたページへ移ると表示を作り直すため、毎回取り直す。
                let shown = pages(in: view)
                XCTAssertEqual(shown.count, 2)
                let page = shown[i]
                let note = "vertical=\(vertical) left=\(i == 0)"
                let range = BookRange(section: 0, start: start + 40, end: start + 44)
                view.markers = [.init(id: "m", range: range, hasNote: true)]
                XCTAssertTrue(view.showsStart(of: range), note)
                let box = try XCTUnwrap(page.textRects(in: range.start..<range.end).first)
                let point = view.convert(CGPoint(x: box.midX, y: box.midY), from: page.scrollView)
                XCTAssertEqual(view.marker(at: point), "m", note)
                let other = shown[1 - i]
                XCTAssertNil(view.marker(at: CGPoint(x: point.x - page.frame.minX + other.frame.minX, y: point.y)), note)
                view.jump(0)
                XCTAssertFalse(view.showsStart(of: range), note)
                view.jump(to: range, context: false)
                XCTAssertEqual(view.currentStop, 1, note)
                XCTAssertEqual(view.position?.offset, range.start, note)
            }
        }
    }

    @MainActor
    func testSelectionCrossesSpine() throws {
        let text = String(repeating: "あいうえおかきくけこ", count: 300)
        for vertical in [true, false] {
            let format = format(vertical: vertical, columns: 2)
            for parts in [[text], [String(text.prefix(300)), text]] {
                let sections = parts.map { "<html><body><p>\($0)</p></body></html>" }
                let layout = try format.measure(sections)
                let view = BookViewport(frame: CGRect(origin: .zero, size: size))
                try view.install(sections, format: format, layout: layout, at: nil)
                let overlay = try XCTUnwrap(view.subviews.compactMap { $0 as? KumiSelectionView }.first)
                let input = try XCTUnwrap(overlay.subviews.compactMap { $0 as? UITextInput }.first)
                let start = CGPoint(x: vertical ? size.width - 40 : 40, y: 8)
                let end = CGPoint(x: vertical ? 40 : size.width - 40, y: size.height - 8)
                let range = try XCTUnwrap(input.textRange(from: try XCTUnwrap(input.closestPosition(to: start)),
                                                          to: try XCTUnwrap(input.closestPosition(to: end))))
                input.selectedTextRange = range
                let selected = try XCTUnwrap(overlay.selectedText)
                XCTAssertTrue(parts.joined(separator: "\n").hasPrefix(selected), "読む順に、重複も欠けもなく選ぶ")
                XCTAssertGreaterThan(selected.count, 400)
                XCTAssertEqual(selected.contains("\n"), parts.count == 2)
                // 選択の色は中央の余白を塗らない。
                for item in input.selectionRects(for: range) {
                    XCTAssertFalse(item.rect.minX < size.width / 2 - 8 && item.rect.maxX > size.width / 2 + 8)
                }
            }
        }
    }

    @MainActor
    func testCurlUsesBothPages() throws {
        let parts = ["<html><body><p>\(String(repeating: "風", count: 5000))</p></body></html>"]
        for vertical in [true, false] {
            let format = format(vertical: vertical, columns: 2)
            let layout = try format.measure(parts)
            let screen = UIView(frame: CGRect(origin: .zero, size: size))
            let view = BookViewport(frame: screen.bounds)
            screen.addSubview(view)
            view.effect = .curl
            try view.install(parts, format: format, layout: layout, at: nil)
            let start = view.contentOffset.x
            view.contentOffset.x += (vertical ? -1 : 1) * size.width * 0.3
            XCTAssertEqual(screen.subviews.filter { $0 is PageCurl }.count, 1)
            XCTAssertEqual(pages(in: view).filter { !$0.isHidden }.count, 2)
            view.contentOffset.x = start
            XCTAssertEqual(screen.subviews.filter { $0 is PageCurl }.count, 0)
            view.scrub(layout.lastStop, finished: true)
            XCTAssertEqual(view.currentStop, layout.lastStop)
            view.cancelEffects()
        }
    }
}
