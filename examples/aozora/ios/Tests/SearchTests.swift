import Kumi
import XCTest
@testable import KumiLibrary

/// 期待値は examples/aozora/tests/search.json にあり、Android のテストと共有する。
private struct SearchFixture: Decodable {
    struct Match: Decodable { let section: Int; let start, end: UInt32; let excerpt: String }
    struct Case: Decodable { let name, body, query: String; let sections: [String]; let matches: [Match] }
    struct Book: Decodable { let id, query: String; let count: Int; let first, last: [UInt32] }
    let cases: [Case]
    let books: [Book]

    static func load() throws -> Self {
        let url = try XCTUnwrap(Bundle(for: SearchTests.self).url(forResource: "search", withExtension: "json"))
        return try JSONDecoder().decode(Self.self, from: Data(contentsOf: url))
    }
}

final class SearchTests: XCTestCase {
    func testSharedCases() throws {
        let long = String(repeating: "本", count: 4000)
        for item in try SearchFixture.load().cases {
            let body = "<body><div class=\"main_text\">\(item.body)</div></body>".replacingOccurrences(of: "{long}", with: long)
            let sections = try BookParser().parse(body).sections
            XCTAssertEqual(sections, item.sections.map { $0.replacingOccurrences(of: "{long}", with: long) }, item.name)
            let index = try SearchIndex(sections)
            let matches = try index.find(item.query)
            XCTAssertEqual(matches.map(\.range), item.matches.map {
                BookRange(section: $0.section, start: $0.start, end: $0.end)
            }, item.name)
            let excerpts = matches.map { match -> String in
                let (text, range) = index.excerpt(match)
                let value = text as NSString
                return value.substring(to: range.location) + "[" + value.substring(with: range) + "]"
                    + value.substring(from: range.upperBound)
            }
            XCTAssertEqual(excerpts, item.matches.map(\.excerpt), item.name)
        }
    }

    func testBundledBook() async throws {
        let catalog = try Book.catalog()
        for item in try SearchFixture.load().books {
            let book = try XCTUnwrap(catalog.first { $0.id == item.id })
            let index = try SearchIndex(try await book.load().sections)
            let matches = try index.find(item.query)
            XCTAssertEqual(matches.count, item.count, item.query)
            for (match, expected) in [(matches.first, item.first), (matches.last, item.last)] {
                let range = try XCTUnwrap(match).range
                XCTAssertEqual([UInt32(range.section), range.start, range.end], expected, item.query)
            }
            XCTAssertLessThan(index.progress(matches[0]), index.progress(try XCTUnwrap(matches.last)))
        }
    }

    func testCancelledSearchStops() async throws {
        let index = try SearchIndex(["<html><body><p>雨</p></body></html>"])
        let task = Task { () throws -> [SearchMatch] in
            while !Task.isCancelled { await Task.yield() }
            return try index.find("雨")
        }
        task.cancel()
        do {
            _ = try await task.value
            XCTFail("取り消した検索が結果を返しました")
        } catch is CancellationError {}
    }

    @MainActor
    func testJumpAndMarkInEveryMode() throws {
        // 文字参照のある段落は全行の原文範囲が同じになる。ルビと合わせて、それでも正しい行に印が付くことを調べる。
        let filler = String(repeating: "静かな海辺の道を歩いた。", count: 160)
        let html = """
        <body><div class="main_text">\(filler)<br/>\(filler)A&amp;B\(filler)<ruby>始発<rt>しはつ</rt></ruby>の傘\(filler)
        <br/>\(filler)<br/>\(filler)<br/>𠮷始発の傘\(filler)</div></body>
        """
        let book = try BookParser().parse(html)
        XCTAssertGreaterThan(book.sections.count, 1)
        let index = try SearchIndex(book.sections)
        let matches = try index.find("始発の傘")
        XCTAssertEqual(matches.count, 2)
        let size = CGSize(width: 360, height: 640)
        for vertical in [true, false] {
            for paged in [true, false] {
                let note = "vertical=\(vertical) paged=\(paged)"
                var values = ReadingStyle.shared.presets[0].values
                values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
                let extent = vertical ? 324.0 : 640.0
                var style = ReadingStyle.shared.style(values, extent: extent)
                style.pageExtent = paged ? extent : nil
                let format = BookViewport.Format(size: size, vertical: vertical, paged: paged, style: style, sideInset: 18)
                let layout = try format.measure(book.sections)
                let view = BookViewport(frame: CGRect(origin: .zero, size: size))
                try view.install(book.sections, format: format, layout: layout, at: nil)
                view.jump(paged ? 1 : 200)
                let origin = try XCTUnwrap(view.position)
                let stop = view.currentStop
                func marks() -> [CGRect] {
                    view.subviews.compactMap { $0 as? KumiTextView }.flatMap { text in
                        text.scrollView.subviews.compactMap { $0 as? MarkView }.map { $0.convert($0.bounds, to: view) }
                    }.filter { $0.intersects(view.bounds) }
                }
                for match in matches {
                    view.found = match.range
                    view.jump(to: match.range)
                    XCTAssertTrue(view.showsFound, note)
                    XCTAssertFalse(marks().isEmpty, note)
                    // 四文字分の長さなら、段落全体や行全体に印が付いていない。
                    let length = marks().reduce(0) { $0 + (vertical ? $1.height : $1.width) }
                    XCTAssertEqual(length / 18, 4, accuracy: 0.3, note)
                    let overlay = try XCTUnwrap(view.subviews.compactMap { $0 as? KumiSelectionView }.first)
                    let input = try XCTUnwrap(overlay.subviews.compactMap { $0 as? UITextInput }.first)
                    let text = marks().map { mark -> String in
                        let box = overlay.convert(mark, from: view)
                        let a = CGPoint(x: vertical ? box.midX : box.minX + 2, y: vertical ? box.minY + 2 : box.midY)
                        let b = CGPoint(x: vertical ? box.midX : box.maxX - 2, y: vertical ? box.maxY - 2 : box.midY)
                        guard let first = input.closestPosition(to: a), let last = input.closestPosition(to: b),
                              let range = input.textRange(from: first, to: last) else { return "" }
                        return input.text(in: range) ?? ""
                    }.joined()
                    XCTAssertEqual(text, "始発の傘", note)
                    overlay.clearSelection()
                }
                view.found = nil
                XCTAssertTrue(marks().isEmpty, note)
                let text = index.character(section: Int(origin.chapter)!, offset: origin.offset)
                view.jump(to: try XCTUnwrap(index.ranges(of: text..<(text + 40)).first), context: false)
                if paged { XCTAssertEqual(view.currentStop, stop, note) }
                else { XCTAssertEqual(Double(view.currentStop), Double(stop), accuracy: 40, note) }
            }
        }
    }
}
