import CoreGraphics
import Foundation

/// 本文の途中にある挿絵。start と length は区間の原文での img タグの範囲（Unicode スカラー数）。
struct Illustration: Equatable {
    let url: URL
    let alt: String
    /// HTML に書かれた大きさ。書かれていなければ nil。
    let size: CGSize?
    /// 数式や梵字のような、文の途中に文字として並ぶ小さな画像。
    let inline: Bool
    let start: UInt32
    let length: UInt32

    /// 代替テキストを収める枠を確保できない大きさ。取得できないときは本文の文字に置き換える。
    var small: Bool { size.map(Self.isSmall) ?? false }

    static func isSmall(_ size: CGSize) -> Bool { max(size.width, size.height) <= 64 }

    // 作品ファイルの置き場所だけを許す。URL 全体を照合し、別のホストやポート、利用者情報、問い合わせ文字列を除く。
    static func allows(_ url: URL) -> Bool {
        url.absoluteString.range(
            of: #"^https://www\.aozora\.gr\.jp/cards/[0-9]+/files/[0-9A-Za-z_-][0-9A-Za-z_.-]*\.(png|jpe?g|gif)$"#,
            options: [.regularExpression, .caseInsensitive]) != nil
    }

    static func resolve(_ source: String, in base: URL?) -> URL? {
        guard let base, let url = URL(string: source, relativeTo: base)?.absoluteURL.standardized,
              allows(url) else { return nil }
        return url
    }
}

/// 取得して分かったこと。組版に影響するものだけを持つ。
struct IllustrationShapes: Equatable {
    /// HTML に大きさがないか、縦横比が違っていた画像の実際の大きさ。
    var sizes: [URL: CGSize] = [:]
    /// 取得できず、本文に代替テキストを置く小さな画像。
    var missing: Set<URL> = []
}

/// 組版に渡す枠と、枠の中で画像を描く位置。
///
/// SDK の組版は、段落の外の画像を行の長さいっぱいまで広げ、文中の画像を行の高さに合わせる。小さな画像を拡大せず
/// 中央に置くため、余白を含めた枠の大きさを組版に渡し、画像は枠の中に元の縦横比で描く。
struct IllustrationBox: Equatable {
    /// img の width と height に書く値。
    let declared: CGSize
    /// 画面に表示される枠。
    let size: CGSize
    let image: CGRect

    // 大きさが分かるまでの仮の枠。
    static let unknown = CGSize(width: 240, height: 180)
    private static let margin: CGFloat = 10

    init(_ illustration: Illustration, natural: CGSize, format: BookViewport.Format) {
        let vertical = format.vertical
        if illustration.inline {
            let line = format.fontSize * CGFloat(format.style.lineHeight ?? 1.75)
            // 底本の画像は本文が 16 ピクセルの画面に合わせてあるので、文字の大きさに比例させる。
            let ratio = format.fontSize / 16
            let scale = min(ratio, line / (vertical ? natural.width : natural.height))
            let image = CGSize(width: natural.width * scale, height: natural.height * scale)
            let advance = (vertical ? image.height : image.width) + 2
            // 縦書きの文中の画像は、幅と高さの比を「進む長さと行の高さ」の比として扱う。
            declared = CGSize(width: advance, height: line)
            size = vertical ? CGSize(width: line, height: advance) : declared
            self.image = Self.center(image, in: size)
            return
        }
        // 図の後に続く説明文が次のページに分かれにくいよう、一画面の一部を残す。
        let depth = format.extent * 0.85 - 2 * Self.margin
        let line = vertical ? format.size.height : format.textSize.width
        let scale = min(1, (vertical ? depth : line) / natural.width, (vertical ? line : depth) / natural.height)
        let image = CGSize(width: natural.width * scale, height: natural.height * scale)
        size = vertical ? CGSize(width: image.width + 2 * Self.margin, height: line)
            : CGSize(width: line, height: image.height + 2 * Self.margin)
        declared = size
        self.image = Self.center(image, in: size)
    }

    private static func center(_ image: CGSize, in box: CGSize) -> CGRect {
        CGRect(x: (box.width - image.width) / 2, y: (box.height - image.height) / 2,
               width: image.width, height: image.height)
    }
}

/// 表示する書式に合わせた本文と、各区間の画像。画像は組版が付ける番号の順に並ぶ。
struct IllustratedText {
    struct Item {
        let illustration: Illustration
        let box: IllustrationBox
    }
    let sections: [String]
    let items: [[Item]]
    /// 各区間を測るのに必要な幅。縦書きの組版は、表示領域より広い画像を縮めるため。
    let widths: [CGFloat]

    init(_ content: BookContent, format: BookViewport.Format, shapes: IllustrationShapes) {
        var sections = content.sections
        var items = [[Item]](repeating: [], count: sections.count)
        var widths = [CGFloat](repeating: 1, count: sections.count)
        for (index, illustrations) in content.illustrations where !illustrations.isEmpty {
            let source = Array(sections[index].unicodeScalars)
            var output = String.UnicodeScalarView()
            var cursor = 0
            for item in illustrations {
                output.append(contentsOf: source[cursor..<Int(item.start)])
                cursor = Int(item.start + item.length)
                if item.small, shapes.missing.contains(item.url) {
                    output.append(contentsOf: Self.text(item).unicodeScalars)
                    continue
                }
                let natural = shapes.sizes[item.url] ?? item.size ?? IllustrationBox.unknown
                let box = IllustrationBox(item, natural: natural, format: format)
                output.append(contentsOf: Self.tag(item.alt, box.declared).unicodeScalars)
                items[index].append(Item(illustration: item, box: box))
                if !item.inline { widths[index] = max(widths[index], box.size.width) }
            }
            output.append(contentsOf: source[cursor...])
            sections[index] = String(output)
        }
        self.sections = sections
        self.items = items
        self.widths = widths
    }

    // 画像が届いて大きさが変わっても後ろの原文位置が動かないよう、数字の桁数を固定する。
    static func tag(_ alt: String, _ size: CGSize) -> String {
        let locale = Locale(identifier: "en_US_POSIX")
        let numbers = String(format: "width=\"%08.2f\" height=\"%08.2f\"", locale: locale,
                             min(size.width, 99999), min(size.height, 99999))
        return "<img alt=\"\(escape(alt).replacingOccurrences(of: "\"", with: "&quot;"))\" \(numbers)/>"
    }

    // 同じ理由で、代替テキストに置き換えるときも開始タグの空白で長さを揃える。
    private static func text(_ item: Illustration) -> String {
        let name = item.inline ? "span" : "p"
        let value = item.alt.isEmpty ? "［図］" : escape(item.alt)
        let end = ">\(value)</\(name)>"
        let space = Int(item.length) - name.count - 1 - end.unicodeScalars.count
        return "<" + name + String(repeating: " ", count: max(0, space)) + end
    }

    static func escape(_ text: String) -> String {
        text.replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;").replacingOccurrences(of: ">", with: "&gt;")
    }
}

/// 以前の版と原文が違う部分。保存する読書位置は以前の版の数え方のままにして、表示するときに変換する。
struct SourceEdit {
    let start, length: UInt32
    let oldStart, oldLength: UInt32
}

/// 一区間分の原文を組み立てながら、以前の版との違いを記録する。
struct SectionBuilder {
    private static let head = "<html><body>"
    private(set) var body = ""
    private(set) var edits: [SourceEdit] = []
    private(set) var illustrations: [Illustration] = []
    private(set) var offset = UInt32(head.unicodeScalars.count)
    private var removed: Int64 = 0
    var isEmpty: Bool { body.isEmpty }
    var source: String { Self.head + body + "</body></html>" }

    mutating func append(_ text: String) {
        body += text
        offset += UInt32(text.unicodeScalars.count)
    }

    mutating func replace(_ old: Int, with text: String) {
        let count = text.unicodeScalars.count
        guard old > 0 || count > 0 else { return }
        edits.append(SourceEdit(start: offset, length: UInt32(count),
                                oldStart: UInt32(Int64(offset) + removed), oldLength: UInt32(old)))
        removed += Int64(old - count)
        append(text)
    }

    struct Figure {
        /// 行の中で代替テキストが占める範囲（Unicode スカラー数）。
        var range: Range<Int>
        let url: URL
        let alt: String
        let size: CGSize?
    }

    /// 以前の版は画像の代わりに代替テキストを段落に入れていた。line はその形の一行。
    mutating func paragraph(_ line: String, figures: [Figure]) {
        guard !figures.isEmpty else { return append("<p>\(line)</p>") }
        let scalars = Array(line.unicodeScalars)
        func text(_ range: Range<Int>) -> String { String(String.UnicodeScalarView(scalars[range])) }
        func blank(_ range: Range<Int>) -> Bool {
            scalars[range].allSatisfy { $0.properties.isWhitespace }
        }
        var gaps = [Range<Int>]()
        var end = 0
        for figure in figures {
            gaps.append(end..<figure.range.lowerBound)
            end = figure.range.upperBound
        }
        gaps.append(end..<scalars.count)
        let hasText = !gaps.allSatisfy(blank)
        let inline = figures.map { hasText && ($0.size.map(Illustration.isSmall) ?? false) }
        // 代替テキストが空の画像だけの行は、以前の版では段落にならなかった。
        let open = line.isEmpty ? 0 : 3, close = line.isEmpty ? 0 : 4
        var first = 0
        while first < gaps.count {
            // 大きな画像は段落の外に置く。その前後の文は別の段落に分ける。
            let last = inline[first...].firstIndex(of: false) ?? figures.count
            let oldOpen = first == 0 ? open : 0, oldClose = last == figures.count ? close : 0
            if first == last, blank(gaps[first]) {
                replace(oldOpen + gaps[first].count + oldClose, with: "")
            } else {
                if oldOpen > 0 { append("<p>") } else { replace(0, with: "<p>") }
                for index in first...last {
                    append(text(gaps[index]))
                    if index < last { add(figures[index], inline: true) }
                }
                if oldClose > 0 { append("</p>") } else { replace(0, with: "</p>") }
            }
            if last < figures.count { add(figures[last], inline: false) }
            first = last + 1
        }
    }

    private mutating func add(_ figure: Figure, inline: Bool) {
        let tag = IllustratedText.tag(figure.alt, figure.size ?? IllustrationBox.unknown)
        illustrations.append(Illustration(url: figure.url, alt: figure.alt, size: figure.size, inline: inline,
                                          start: offset, length: UInt32(tag.unicodeScalars.count)))
        replace(figure.range.count, with: tag)
    }
}

extension Array where Element == SourceEdit {
    func current(_ old: UInt32) -> UInt32 {
        guard let edit = last(where: { $0.oldStart <= old }) else { return old }
        let end = edit.oldStart + edit.oldLength
        guard old >= end else { return edit.start }
        return edit.start + edit.length + Swift.min(old - end, UInt32.max - edit.start - edit.length)
    }

    func old(_ current: UInt32) -> UInt32 {
        guard let edit = last(where: { $0.start < current }) else { return current }
        let end = edit.start + edit.length
        return current < end ? edit.oldStart : edit.oldStart + edit.oldLength + (current - end)
    }
}
