import Pine
import XCTest
@testable import PineLibrary

/// 期待値は examples/aozora/tests/annotations.json にあり、Android のテストと共有する。
private struct AnnotationFixture: Decodable {
    struct Case: Decodable {
        let name, quote: String
        let updated: Bool
        let before, after: [String]
        let select: [[UInt32]]
        let expected: [[UInt32]]?
    }
    struct Lead: Decodable {
        let name: String
        let before, after: [String]
        let section: Int
        let offset: UInt32
        let lead: [Int]
        let parts, found: [[UInt32]]
    }
    struct File: Decodable { let name, content: String; let ids: [String]; let damaged: Bool }
    let cases: [Case]
    let leads: [Lead]
    let files: [File]

    static func load() throws -> Self {
        let url = try XCTUnwrap(Bundle(for: AnnotationTests.self).url(forResource: "annotations", withExtension: "json"))
        return try JSONDecoder().decode(Self.self, from: Data(contentsOf: url))
    }
}

final class AnnotationTests: XCTestCase {
    private var folder: URL!

    override func setUp() {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    }
    override func tearDown() {
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: folder.path)
        try? FileManager.default.removeItem(at: folder)
    }

    func testSharedAnchors() throws {
        func parts(_ values: [[UInt32]]) -> [BookRange] {
            values.map { BookRange(section: Int($0[0]), start: $0[1], end: $0[2]) }
        }
        for item in try AnnotationFixture.load().cases {
            let old = try SearchIndex(item.before)
            let range = try XCTUnwrap(old.characters(in: parts(item.select)), item.name)
            let anchor = old.anchor(for: range, revision: "1")
            XCTAssertEqual(anchor.quote, item.quote, item.name)
            let new = try SearchIndex(item.after)
            let found = new.locate(anchor, revision: item.updated ? "2" : "1").map(new.ranges)
            XCTAssertEqual(found, item.expected.map(parts), item.name)
        }
    }

    /// 挿絵で始まる画面に付けたしおりは、後の本文ではなく挿絵を指す。
    func testSharedLeads() throws {
        func parts(_ values: [[UInt32]]) -> [BookRange] {
            values.map { BookRange(section: Int($0[0]), start: $0[1], end: $0[2]) }
        }
        for item in try AnnotationFixture.load().leads {
            let old = try SearchIndex(item.before), new = try SearchIndex(item.after)
            let lead = try XCTUnwrap(old.lead(section: item.section, offset: item.offset), item.name)
            XCTAssertEqual([lead.range.lowerBound, lead.range.upperBound, lead.images], item.lead, item.name)
            XCTAssertEqual(old.parts(of: lead.range, images: lead.images), parts(item.parts), item.name)
            let anchor = old.anchor(for: lead.range, revision: "1", images: lead.images)
            let found = try XCTUnwrap(new.locate(anchor, revision: "2"), item.name)
            XCTAssertEqual(new.parts(of: found, images: anchor.images ?? 0), parts(item.found), item.name)
        }
        XCTAssertNil(try SearchIndex(["<html><body></body></html>"]).lead(section: 0, offset: 0))
    }

    func testSharedFiles() throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        for (index, item) in try AnnotationFixture.load().files.enumerated() {
            let name = "book\(index)"
            try Data(item.content.utf8).write(to: folder.appendingPathComponent(name + ".json"))
            let store = AnnotationStore(book: name, folder: folder)
            XCTAssertEqual(store.items.map(\.id), item.ids, item.name)
            XCTAssertEqual(store.damaged, item.damaged, item.name)
            // 読めなかったデータは、新しいメモを保存したあとも元のまま残る。
            let added = Annotation(kind: .bookmark, anchor: sample)
            try store.save(added)
            let copies = try FileManager.default.contentsOfDirectory(atPath: folder.path)
                .filter { $0.hasPrefix(name + ".damaged-") }
            XCTAssertEqual(copies.count, item.damaged ? 1 : 0, item.name)
            for copy in copies {
                XCTAssertEqual(try String(contentsOf: folder.appendingPathComponent(copy), encoding: .utf8), item.content, item.name)
            }
            let reopened = AnnotationStore(book: name, folder: folder)
            XCTAssertEqual(reopened.items, store.items, item.name)
            XCTAssertFalse(reopened.damaged, item.name)
        }
    }

    private let sample = TextAnchor(revision: "1", start: 0, end: 1, total: 2, quote: "雨", before: "", after: "。")

    func testEditDeleteAndReopen() throws {
        let store = AnnotationStore(book: "1", folder: folder)
        var item = Annotation(kind: .marker, anchor: sample)
        try store.save(item)
        item.note = "一行目\n𠮷「二行目」"
        try store.save(item)
        XCTAssertEqual(AnnotationStore(book: "1", folder: folder).items, [item])
        XCTAssertTrue(AnnotationStore(book: "2", folder: folder).items.isEmpty)
        try store.delete([item.id])
        XCTAssertTrue(AnnotationStore(book: "1", folder: folder).items.isEmpty)
    }

    func testFailedSaveKeepsSavedNotes() throws {
        let store = AnnotationStore(book: "1", folder: folder)
        let item = Annotation(kind: .marker, anchor: sample, note: "残るメモ")
        try store.save(item)
        try FileManager.default.setAttributes([.posixPermissions: 0o555], ofItemAtPath: folder.path)
        var changed = item
        changed.note = "保存できないメモ"
        XCTAssertThrowsError(try store.save(changed))
        XCTAssertThrowsError(try store.delete([item.id]))
        XCTAssertEqual(store.items, [item])
        XCTAssertEqual(AnnotationStore(book: "1", folder: folder).items, [item])
    }

    @MainActor
    func testMarkersFollowTextInEveryMode() throws {
        let filler = String(repeating: "静かな海辺の道を歩いた。", count: 160)
        let html = """
        <body><div class="main_text">\(filler)<br/>\(filler)A&amp;B\(filler)<ruby>始発<rt>しはつ</rt></ruby>の傘\(filler)
        <br/>\(filler)<br/>\(filler)</div></body>
        """
        let book = try BookParser().parse(html)
        let index = try SearchIndex(book.sections)
        let range = try XCTUnwrap(index.find("始発の傘").first).range
        let marker = BookViewport.Marker(id: "m", range: range, hasNote: true)
        for (width, fontSize) in [(360.0, 18.0), (640.0, 26.0)] {
            let size = CGSize(width: width, height: 1000 - width)
            for vertical in [true, false] {
                for paged in [true, false] {
                    let note = "\(size) vertical=\(vertical) paged=\(paged)"
                    var values = ReadingStyle.shared.presets[0].values
                    values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
                    let extent = vertical ? size.width - 36 : size.height
                    var style = ReadingStyle.shared.style(values, extent: extent)
                    style.fontSize = fontSize
                    style.pageExtent = paged ? extent : nil
                    let format = BookViewport.Format(size: size, vertical: vertical, paged: paged, style: style, sideInset: 18)
                    let view = BookViewport(frame: CGRect(origin: .zero, size: size))
                    try view.install(book.sections, format: format, layout: format.measure(book.sections), at: nil)
                    view.markers = [marker]
                    XCTAssertFalse(view.showsStart(of: range), note)
                    view.jump(to: range, context: false)
                    XCTAssertTrue(view.showsStart(of: range), note)
                    let marks = view.subviews.compactMap { $0 as? PineTextView }.flatMap { text in
                        text.scrollView.subviews.compactMap { $0 as? MarkView }.map { $0.convert($0.bounds, to: view) }
                    }.filter { $0.intersects(view.bounds) }
                    let fills = marks.filter { min($0.width, $0.height) > 5 }
                    let length = fills.reduce(0) { $0 + (vertical ? $1.height : $1.width) }
                    XCTAssertEqual(length / fontSize, 4, accuracy: 0.3, note)
                    XCTAssertGreaterThan(marks.count, fills.count, note)
                    let first = try XCTUnwrap(fills.first)
                    // 印を付けた文字を選択し直すと、ルビや文字参照を含む段落でも同じ原文の範囲になる。
                    let overlay = try XCTUnwrap(view.subviews.compactMap { $0 as? PineSelectionView }.first)
                    let input = try XCTUnwrap(overlay.subviews.compactMap { $0 as? UITextInput }.first)
                    let last = try XCTUnwrap(fills.last)
                    func position(_ point: CGPoint) -> UITextPosition? {
                        input.closestPosition(to: overlay.convert(point, from: view))
                    }
                    let a = try XCTUnwrap(position(CGPoint(x: vertical ? first.midX : first.minX + 2, y: vertical ? first.minY + 2 : first.midY)))
                    let b = try XCTUnwrap(position(CGPoint(x: vertical ? last.midX : last.maxX - 2, y: vertical ? last.maxY - 2 : last.midY)))
                    input.selectedTextRange = input.textRange(from: a, to: b)
                    XCTAssertEqual(index.characters(in: view.selectedRanges), index.characters(in: [range]), note)
                    view.clearSelection()
                    XCTAssertEqual(view.marker(at: CGPoint(x: first.midX, y: first.midY)), "m", note)
                    XCTAssertNil(view.marker(at: CGPoint(x: first.midX + (vertical ? 60 : 0), y: first.midY + (vertical ? 0 : 60))), note)
                }
            }
        }
    }

    private static let illustrated: String = {
        let filler = "静かな海辺の道を歩いた。".repeated(60)
        return """
        <body><div class="main_text">雨の\(filler)<br/><img width="300" height="400" src="fig1.png" alt="雨の図"/><br/>\
        図の次に雨が降る。\(filler)<br/>値は<img width="19" height="18" src="fig2.png" alt="数式"/>となり雨がやむ。\(filler)<br/>\
        <img width="200" height="200" src="fig3.png" alt="別の図"/><br/>最後に雨を待つ。\(filler)</div></body>
        """
    }()

    /// 挿絵を代替テキストにしていた版と原文の長さが違っても、保存したしおりとマーカーは同じ言葉に付く。
    func testAnchorsKeepTextAroundIllustrations() throws {
        let base = URL(string: "https://www.aozora.gr.jp/cards/000001/files/1_2.html")!
        let old = try BookParser().parse(Self.illustrated), new = try BookParser().parse(Self.illustrated, base: base)
        XCTAssertEqual(new.illustrations.values.reduce(0) { $0 + $1.count }, 3)
        let oldIndex = try SearchIndex(old.sections), newIndex = try SearchIndex(new.sections)
        XCTAssertNotEqual(oldIndex.count, newIndex.count)
        for word in ["雨の静か", "図の次", "雨が降る", "となり雨", "最後に", "雨"] {
            // 代替テキストの中にしかない一致は除く。
            let before = try oldIndex.find(word).map(\.range).filter { range in
                word != "雨" || !Array(old.sections[range.section].unicodeScalars)[Int(range.start)...].starts(with: "雨の図".unicodeScalars)
            }
            let after = try newIndex.find(word).map(\.range)
            XCTAssertFalse(before.isEmpty, word)
            XCTAssertEqual(before.count, after.count, word)
            for (source, target) in zip(before, after) {
                let store = AnnotationStore(book: "1", folder: folder)
                let anchor = oldIndex.anchor(for: try XCTUnwrap(oldIndex.characters(in: [source])), revision: "1")
                try store.save(Annotation(id: "m", kind: .marker, anchor: anchor))
                let saved = try XCTUnwrap(AnnotationStore(book: "1", folder: folder).items.first)
                XCTAssertEqual(newIndex.locate(saved.anchor, revision: "1").map(newIndex.ranges), [target], word)
                // 読書位置で使う変換とも、範囲の両端が一致する。
                for (from, to) in [(source.start, target.start), (source.end - 1, target.end - 1)] {
                    let position = old.bookmark(PinePosition(chapter: String(source.section), offset: from))
                    XCTAssertEqual(new.restore(position), PinePosition(chapter: String(target.section), offset: to), word)
                }
            }
        }
    }

    /// どの画面に付けたしおりも、保存して読み直すとその画面に出る。挿絵だけのページも含む。
    @MainActor
    func testBookmarksStayOnPagesOfIllustrations() throws {
        let filler = "静かな海辺の道を歩いた。".repeated(60)
        let book = try BookParser().parse("""
        <body><div class="main_text">\(filler)<br/><img width="1000" height="1800" src="fig1.png" alt="一"/><br/>\
        <img width="1000" height="1800" src="fig2.png" alt="二"/><br/>図の次。\(filler)<br/>\
        <img width="1000" height="1800" src="fig3.png" alt="終わり"/></div></body>
        """, base: URL(string: "https://www.aozora.gr.jp/cards/000001/files/1_2.html")!)
        let index = try SearchIndex(book.sections)
        let size = CGSize(width: 390, height: 640)
        for vertical in [true, false] {
            for paged in [true, false] {
                var values = ReadingStyle.shared.presets[0].values
                values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
                let extent = vertical ? size.width - 36 : size.height
                var style = ReadingStyle.shared.style(values, extent: extent)
                style.fontSize = 18
                style.pageExtent = paged ? extent : nil
                let format = BookViewport.Format(size: size, vertical: vertical, paged: paged, style: style, sideInset: 18)
                let text = IllustratedText(book, format: format, shapes: IllustrationShapes())
                let layout = try format.measure(text.sections, widths: text.widths)
                let view = BookViewport(frame: CGRect(origin: .zero, size: size))
                try view.install(text.sections, format: format, layout: layout, at: nil)
                func bookmark() throws -> (part: BookRange, isImage: Bool) {
                    let position = try XCTUnwrap(view.position)
                    let lead = try XCTUnwrap(index.lead(section: XCTUnwrap(Int(position.chapter)), offset: position.offset))
                    let store = AnnotationStore(book: "1", folder: folder)
                    try store.save(Annotation(id: "b", kind: .bookmark,
                                              anchor: index.anchor(for: lead.range, revision: "1", images: lead.images)))
                    let anchor = try XCTUnwrap(AnnotationStore(book: "1", folder: folder).items.first).anchor
                    let range = try XCTUnwrap(index.locate(anchor, revision: "1"))
                    return (try XCTUnwrap(index.parts(of: range, images: anchor.images ?? 0).first), lead.images != 0)
                }
                if paged {
                    var images = Set<BookRange>()
                    for stop in 0...layout.lastStop {
                        let note = "vertical=\(vertical) stop=\(stop)"
                        view.jump(stop)
                        let (part, isImage) = try bookmark()
                        if isImage { images.insert(part) }
                        XCTAssertTrue(view.showsStart(of: part), note)
                        view.jump(stop == 0 ? layout.lastStop : 0)
                        XCTAssertFalse(view.showsStart(of: part), note)
                        view.jump(to: part, context: false)
                        XCTAssertEqual(view.currentStop, stop, note)
                        XCTAssertTrue(view.showsStart(of: part), note)
                    }
                    XCTAssertEqual(images.count, 3, "挿絵で始まるページがある")
                } else {
                    for item in try XCTUnwrap(book.illustrations[0]) {
                        let note = "vertical=\(vertical) \(item.alt)"
                        let target = BookRange(section: 0, start: item.start, end: item.start + item.length)
                        view.jump(to: target, context: false)
                        XCTAssertTrue(view.showsStart(of: target), note)
                        // 作品の末尾では、挿絵を画面の先頭まで動かせないことがある。
                        guard view.currentStop < layout.lastStop else { continue }
                        XCTAssertEqual(try bookmark().part, target, note)
                    }
                }
            }
        }
    }

    /// 挿絵の大きさが後から分かっても、取得できずに代替テキストになっても、印は同じ言葉に付き、ページも戻らない。
    @MainActor
    func testMarkersStayWhenIllustrationsChange() throws {
        let base = URL(string: "https://www.aozora.gr.jp/cards/000001/files/1_2.html")!
        let book = try BookParser().parse(Self.illustrated, base: base)
        let images = book.illustrations.values.flatMap { $0 }
        let index = try SearchIndex(book.sections)
        let size = CGSize(width: 390, height: 640)
        let shapes = [IllustrationShapes(), IllustrationShapes(sizes: [images[0].url: CGSize(width: 300, height: 90)], missing: [images[1].url])]
        for vertical in [true, false] {
            for paged in [true, false] {
                var values = ReadingStyle.shared.presets[0].values
                values["writing-mode"] = vertical ? "vertical-rl" : "horizontal-tb"
                let extent = vertical ? size.width - 36 : size.height
                var style = ReadingStyle.shared.style(values, extent: extent)
                style.fontSize = 18
                style.pageExtent = paged ? extent : nil
                let format = BookViewport.Format(size: size, vertical: vertical, paged: paged, style: style, sideInset: 18)
                for shape in shapes {
                    let note = "vertical=\(vertical) paged=\(paged) missing=\(shape.missing.count)"
                    let text = IllustratedText(book, format: format, shapes: shape)
                    let layout = try format.measure(text.sections, widths: text.widths)
                    let view = BookViewport(frame: CGRect(origin: .zero, size: size))
                    try view.install(text.sections, format: format, layout: layout, at: nil)
                    for word in ["雨が降る", "となり雨", "最後に雨"] {
                        let range = try XCTUnwrap(index.find(word).first?.range)
                        view.markers = [.init(id: "m", range: range, hasNote: false)]
                        view.jump(to: range, context: false)
                        XCTAssertTrue(view.showsStart(of: range), "\(note) \(word)")
                        let surface = try XCTUnwrap(view.subviews.compactMap { $0 as? PineTextView }
                            .first { Int($0.position?.chapter ?? "") == range.section })
                        let length = surface.textRects(in: range.start..<range.end).reduce(0) { $0 + (vertical ? $1.height : $1.width) }
                        XCTAssertEqual(length / 18, 4, accuracy: 0.3, "\(note) \(word)")
                    }
                    guard paged else { continue }
                    for stop in 0...layout.lastStop {
                        view.jump(stop)
                        try view.install(text.sections, format: format, layout: layout, at: view.position)
                        XCTAssertEqual(view.currentStop, stop, note)
                    }
                }
            }
        }
    }
}

private extension String {
    func repeated(_ count: Int) -> String { String(repeating: self, count: count) }
}
