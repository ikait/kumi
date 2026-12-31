import KumiFFI
import UIKit

/// 章をまたぐ通しページ。番号はすべて 0 始まり。
///
/// 章ごとのページの原文範囲だけを持ち、本文の組版結果は表示中のビューが持つ。
/// 作成と差し替えは背景のスレッドで行える。差し替えの組版中も、ほかのスレッドから直前の結果を参照できる。
public final class KumiBook {
    public struct Page: Equatable {
        /// 本の先頭から数えた番号。
        public let number: Int
        public let numberInChapter: Int
        /// ページの先頭にある原文の位置。
        public let position: KumiPosition
        public let isVertical: Bool

        public init(number: Int, numberInChapter: Int, position: KumiPosition, isVertical: Bool) {
            self.number = number
            self.numberInChapter = numberInChapter
            self.position = position
            self.isVertical = isVertical
        }
    }

    /// 画面の左右に置くページの番号。空きは nil。
    public struct Spread: Equatable {
        public let left: Int?
        public let right: Int?

        public init(left: Int?, right: Int?) {
            self.left = left
            self.right = right
        }
    }

    public let document: KumiDocument
    public let style: KumiTextStyle
    /// 一ページの寸法（pt）。表示するビューと同じにする。
    public let size: CGSize

    private let index: OpaquePointer
    /// 番号と差し替え後の原文を、常に同じ時点の組で読み書きする。
    private let state = NSLock()
    /// 差し替えを呼び出し順に反映する。組版中も state は塞がない。
    private let replacement = NSLock()
    private var replaced = [Int: (source: String, revision: Int)]()
    private var failures = [String: Error]()

    /// 全章を順に組版する。`style.pageExtent` は無視し、`size` をページの寸法にする。
    /// Task の中で呼ぶと、章の区切りでキャンセルに応じる。
    /// EPUB では、表示できない章を一ページの案内に置き換え、理由を `failedChapters` に残す。
    /// すべての章を表示できない場合は、最初の章のエラーを投げる。
    /// 端末の文字サイズに合わせるときは `resolvingSystemTextSize(for:)` の結果を渡し、設定が変わったら作り直す。
    public init(_ document: KumiDocument, style: KumiTextStyle = .init(), size: CGSize) throws {
        // 本はビューを持たず、設定の変更も受け取れない。番号と表示の倍率が食い違わないよう、確定した値だけを使う。
        guard !style.followsSystemTextSize else { throw CocoaError(.coderInvalidValue) }
        guard let index = kumi_book_new() else { throw CocoaError(.coderInvalidValue) }
        self.document = document
        self.style = style
        self.size = size
        self.index = index
        for (number, chapter) in document.chapters.enumerated() {
            try Task.checkCancellation()
            try autoreleasepool {
                let pages = try layoutOrPlaceholder(number, chapter)
                defer { kumi_page_layout_free(pages) }
                try set(number, pages)
            }
        }
        if failures.count == document.chapters.count, let first = failures[document.chapters[0]] { throw first }
    }

    /// 外部の本では一章だけが壊れていることがあり、残りの章まで読めなくなるのを防ぐ。
    private func layoutOrPlaceholder(_ number: Int, _ chapter: String) throws -> KumiPageLayout {
        do {
            return try layout(document.source(for: chapter))
        } catch {
            // ファイル自体を読めないときは、ほかの章も同じ理由で失敗する。
            guard let placeholder = document.placeholder, error as? KumiEpubError != .unreadable else { throw error }
            let pages = try layout(placeholder)
            failures[chapter] = error
            replaced[number] = (placeholder, 1)
            return pages
        }
    }

    /// 表示できず、案内のページに置き換えた章と理由。`replaceChapter` に成功すると消える。
    public var failedChapters: [String: Error] {
        locked { failures }
    }

    deinit { kumi_book_free(index) }

    public var pageCount: Int {
        locked { pageCountLocked }
    }

    public func page(_ number: Int) -> Page? {
        locked { pageLocked(number) }
    }

    /// 原文の位置を含むページ。本文のない章や、未知の章では nil。
    public func pageNumber(at position: KumiPosition) -> Int? {
        guard let chapter = document.chapters.firstIndex(of: position.chapter) else { return nil }
        return locked {
            var number = 0
            return kumi_book_page_at(index, chapter, position.offset, &number) == UInt32(KUMI_FFI_OK) ? number : nil
        }
    }

    /// 右綴じなら、番号の小さいページが画面の右に来る。先頭のページが縦書きの本を右綴じとみなす。
    public var isRightBound: Bool { page(0)?.isVertical ?? false }

    /// 指定したページを含む見開き。綴じ方を省略すると `isRightBound` に従う。
    public func spread(containing number: Int, rightBound: Bool? = nil) -> Spread? {
        guard number >= 0 else { return nil }
        return locked {
            var value = KumiBookSpread()
            let right = rightBound ?? pageLocked(0)?.isVertical ?? false
            guard kumi_book_spread(index, number, right, &value) == UInt32(KUMI_FFI_OK) else { return nil }
            return Spread(left: value.has_left ? value.left : nil, right: value.has_right ? value.right : nil)
        }
    }

    /// 一章だけを組み直し、後続の番号を更新する。以後の表示には `document` ではなく `source` を使う。
    /// 失敗した場合はエラーを投げ、番号も原文も直前のまま残す。
    public func replaceChapter(_ chapter: String, with source: String) throws {
        guard let number = document.chapters.firstIndex(of: chapter) else { throw CocoaError(.fileNoSuchFile) }
        replacement.lock()
        defer { replacement.unlock() }
        let pages = try layout(source)
        defer { kumi_page_layout_free(pages) }
        try locked {
            try set(number, pages)
            replaced[number] = (source, (replaced[number]?.revision ?? 0) + 1)
            failures[chapter] = nil
        }
    }

    /// 差し替えた章の原文。差し替えていなければ nil。
    func source(of chapter: String) -> String? {
        guard let number = document.chapters.firstIndex(of: chapter) else { return nil }
        return locked { replaced[number]?.source }
    }

    func content(of number: Int) -> (page: Page, source: String?, revision: Int)? {
        locked {
            guard let page = pageLocked(number),
                  let chapter = document.chapters.firstIndex(of: page.position.chapter) else { return nil }
            let current = replaced[chapter]
            return (page, current?.source, current?.revision ?? 0)
        }
    }

    func pageStyle(vertical: Bool) -> KumiTextStyle {
        var value = style
        value.pageExtent = Double(vertical ? size.width : size.height)
        return value
    }

    private func layout(_ source: String) throws -> KumiPageLayout {
        // 書式の渡し方を表示と同じにしないと、改ページの位置がずれる。
        var plain = style
        plain.pageExtent = nil
        let (content, format) = plain.input(source, document.format)
        return try KumiNativeRendererSample(maxVisibleChunks: 0)
            .layoutPages(content, format: format, width: Float(size.width), height: Float(size.height))
    }

    private func set(_ chapter: Int, _ pages: KumiPageLayout) throws {
        let code = kumi_book_set_chapter(index, chapter, pages)
        guard code == UInt32(KUMI_FFI_OK) else { throw KumiNativeRendererError.layoutFailed(code) }
    }

    private var pageCountLocked: Int {
        var count = 0
        _ = kumi_book_page_count(index, &count)
        return count
    }

    private func pageLocked(_ number: Int) -> Page? {
        var value = KumiBookPage()
        guard number >= 0, kumi_book_page(index, number, &value) == UInt32(KUMI_FFI_OK) else { return nil }
        return Page(number: number, numberInChapter: value.chapter_page,
                    position: KumiPosition(chapter: document.chapters[value.chapter], offset: value.source_start),
                    isVertical: value.writing_mode == UInt32(KUMI_WRITING_MODE_VERTICAL_RL))
    }

    private func locked<T>(_ body: () throws -> T) rethrows -> T {
        state.lock()
        defer { state.unlock() }
        return try body()
    }
}

extension KumiTextView {
    /// 指定したページを表示する。ビューの寸法を `book.size` に合わせてから呼ぶ。
    /// 書式は本のものに置き換える。同じ章の中では本文を組み直さない。
    public func show(_ book: KumiBook, page number: Int) throws {
        layoutIfNeeded()
        // 寸法が違うと改ページの位置が変わり、番号と異なる本文が表示される。
        guard Float(bounds.width) == Float(book.size.width), Float(bounds.height) == Float(book.size.height),
              let (page, replaced, revision) = book.content(of: number) else {
            throw CocoaError(.coderInvalidValue)
        }
        let chapter = page.position.chapter
        let style = book.pageStyle(vertical: page.isVertical)
        if let shown = shownBook, shown.book === book, shown.chapter == chapter, shown.revision == revision,
           self.style == style {
            clearSelection()
        } else {
            let source = try replaced ?? book.document.source(for: chapter)
            notes.use(book.document)
            try notes.keepingOrigins { try setSource(source, format: book.document.format, style: style) }
            // 差し替えた本文の画像番号は、元の章の画像と対応しない。
            if replaced == nil { setImages(try book.document.images?(chapter)) }
            scrollView.layoutIfNeeded()
            chapterID = chapter
            shownBook = (book, chapter, revision)
        }
        let start = CGFloat(page.numberInChapter)
        scrollView.contentOffset = page.isVertical
            ? CGPoint(x: max(0, scrollView.contentSize.width - bounds.width * (start + 1)), y: 0)
            : CGPoint(x: 0, y: bounds.height * start)
    }
}
