import UIKit

/// 章の識別子と原文の文字位置。文書の版ごとに別の保存キーを使う。
public struct KumiPosition: Codable, Equatable {
    public let chapter: String
    public let offset: UInt32

    public init(chapter: String, offset: UInt32) {
        self.chapter = chapter
        self.offset = offset
    }

    public func save(forKey key: String, in defaults: UserDefaults = .standard) throws {
        defaults.set(try JSONEncoder().encode(self), forKey: key)
    }

    public static func load(forKey key: String, from defaults: UserDefaults = .standard) -> Self? {
        guard let data = defaults.data(forKey: key) else { return nil }
        return try? JSONDecoder().decode(Self.self, from: data)
    }
}

/// 章の順序と読み込み方法を利用側が指定する。本文を全章分保持しない。
public struct KumiDocument {
    public let chapters: [String]
    private let loader: (String) throws -> String
    public let format: KumiNativeSourceFormat
    /// 画像番号は章ごとに 0 から始まるので、章を替えるたびに対応を作り直す。
    var images: ((String) throws -> KumiNativeImageProvider)?
    /// 読めない章の代わりに `KumiBook` が使う本文。nil なら、一章の失敗を本全体の失敗にする。
    var placeholder: String?
    /// 章の一覧が同じ別の文書を見分ける。値を写しても同じ文書として扱う。
    final class Identity {}
    var identity = Identity()

    public init(chapters: [String], format: KumiNativeSourceFormat = .xhtml,
                load: @escaping (String) throws -> String) throws {
        guard !chapters.isEmpty, !chapters.contains(""), Set(chapters).count == chapters.count else {
            throw CocoaError(.fileReadInvalidFileName)
        }
        self.chapters = chapters
        self.loader = load
        self.format = format
    }

    public func source(for chapter: String) throws -> String {
        guard chapters.contains(chapter) else { throw CocoaError(.fileNoSuchFile) }
        return try loader(chapter)
    }
}

extension KumiTextView {
    /// ビューの寸法を確定してから呼ぶ。ファイル読み込みは呼び出し側で先に行ってもよい。
    public func show(_ document: KumiDocument, at position: KumiPosition) throws {
        let source = try document.source(for: position.chapter)
        try show(source, format: document.format, at: position, in: document)
    }

    /// `document` には、読み込み済みの本文の元になった文書を渡す。文書が画像を持つ場合に表示し、別の章の注も探す。
    public func show(_ source: String, format: KumiNativeSourceFormat, at position: KumiPosition,
                     in document: KumiDocument? = nil) throws {
        layoutIfNeeded()
        guard bounds.width > 0, bounds.height > 0 else { throw CocoaError(.coderInvalidValue) }
        if let document { notes.use(document) }
        try notes.keepingOrigins { try setSource(source, format: format) }
        setImages(try document?.images?(position.chapter))
        restore(position.offset)
        chapterID = position.chapter
    }

    func restore(_ offset: UInt32) {
        scrollView.layoutIfNeeded()
        if offset > 0 { scroll(to: offset) }
    }

    func scroll(to offset: UInt32) {
        guard let point = readingPoint(at: offset) else { return }
        let overflow = max(0, scrollView.contentSize.width - bounds.width)
        let maxY = max(0, scrollView.contentSize.height - bounds.height)
        scrollView.contentOffset = CGPoint(
            x: max(0, min(overflow, point.x - bounds.width)),
            y: max(0, min(maxY, point.y)))
    }

    /// 外側のスクロール領域で一部が隠れる場合に、ビュー内の見えている矩形から先頭の文字を得る。
    public func position(in visibleBounds: CGRect) -> KumiPosition? {
        let clip = bounds.intersection(visibleBounds)
        guard let chapterID, !clip.isEmpty else { return nil }
        let origin = renderer.visibleViewportRect.origin
        let box = clip.offsetBy(dx: origin.x - bounds.minX, dy: origin.y - bounds.minY)
        guard let anchor = renderer.readingAnchor(in: box) else { return nil }
        return KumiPosition(chapter: chapterID, offset: anchor.start)
    }

    /// 章末の行も画面の先頭に置けるよう、スクロール範囲に丸める前の原文位置の右上を返す。
    public func readingPoint(at offset: UInt32) -> CGPoint? {
        guard let anchor = renderer.readingAnchor(at: offset) else { return nil }
        let overflow = max(0, scrollView.contentSize.width - bounds.width)
        return CGPoint(x: overflow + anchor.rect.maxX, y: anchor.rect.minY)
    }

    /// 原文の範囲に重なる本文の矩形を、行・列ごとにまとめて読む順に返す。座標は `readingPoint(at:)` と同じく
    /// 本文全体の左上が原点。ルビの読みやタグだけの範囲では空になる。
    public func textRects(in range: Range<UInt32>) -> [CGRect] {
        scrollView.layoutIfNeeded()
        let overflow = max(0, scrollView.contentSize.width - bounds.width)
        return KumiSelection.rects(in: self, for: range).map { $0.offsetBy(dx: overflow, dy: 0) }
    }

    public var position: KumiPosition? {
        guard let chapterID else { return nil }
        return KumiPosition(chapter: chapterID, offset: renderer.readingAnchor()?.start ?? 0)
    }
}
