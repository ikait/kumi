import Foundation

/// 変換後の本文の一部分。区間の番号と、その区間の原文での文字位置（Unicode スカラー数）で表す。
struct BookRange: Hashable {
    let section: Int
    let start, end: UInt32
}

struct SearchMatch: Equatable {
    let range: BookRange
    // 抜粋を作るときに使う、ルビの読みを除いた本文での位置。
    fileprivate let clusters: Range<Int>
}

/// 作品全体の検索用データ。未表示の区間も組版せずに検索できるよう、変換後の本文だけから作る。
struct SearchIndex: Sendable {
    fileprivate let sections: [SearchText]
    fileprivate let starts: [Int]
    /// ルビの読みを除いた文字数。
    let count: Int

    init(_ sources: [String]) throws {
        var sections = [SearchText]()
        var starts = [Int]()
        var count = 0
        for source in sources {
            try Task.checkCancellation()
            let text = SearchText(source)
            starts.append(count)
            count += text.characters.count
            sections.append(text)
        }
        self.sections = sections
        self.starts = starts
        self.count = count
    }

    func find(_ query: String) throws -> [SearchMatch] {
        let needle = SearchText.needle(query)
        guard !needle.isEmpty else { return [] }
        var matches = [SearchMatch]()
        for (index, text) in sections.enumerated() {
            try Task.checkCancellation()
            matches += text.find(needle).map { SearchMatch(range: text.range(of: $0, section: index), clusters: $0) }
        }
        return matches
    }

    /// 一致した箇所の前後を同じ段落から抜き出す。matched は text の中の UTF-16 の範囲。
    func excerpt(_ match: SearchMatch) -> (text: String, matched: NSRange) {
        sections[match.range.section].excerpt(match.clusters)
    }

    /// 作品の先頭からの割合。
    func progress(_ match: SearchMatch) -> Double {
        let text = sections[match.range.section]
        return Double(starts[match.range.section] + text.clusters[match.clusters.lowerBound]) / Double(max(1, count))
    }
}

/// しおりやマーカーの位置。区間の分け方や文字サイズに左右されないよう、ルビの読みを除いた作品全体の
/// 文字位置（Unicode スカラー数）で持つ。作品の更新に備え、対象の文字列と前後の文も一緒に保存する。
struct TextAnchor: Codable, Equatable {
    let revision: String
    let start, end, total: Int
    let quote, before, after: String
    /// 挿絵に付けたしおり。対象の直前の挿絵から数えて何枚前か。負の値は作品の末尾で、対象の後の何枚目か。
    var images: Int?
}

extension SearchIndex {
    private static let context = 32
    // 一致とみなすのに必要な文字数。短い語だけが別の場所で偶然一致するのを防ぐ。
    private static let evidence = 8
    // しおりと検索前の位置に使う文字数。
    private static let lead = 40

    /// 原文の位置にある文字。位置が文字の間なら次の文字。
    func character(section: Int, offset: UInt32) -> Int {
        starts[section] + sections[section].character(at: offset)
    }

    func sectionEnd(_ section: Int) -> Int { starts[section] + sections[section].characters.count }

    /// 区間ごとの原文の範囲を、作品全体の文字の範囲にまとめる。
    func characters(in parts: [BookRange]) -> Range<Int>? {
        guard let first = parts.first, let last = parts.last else { return nil }
        let start = character(section: first.section, offset: first.start)
        let end = starts[last.section] + sections[last.section].characterEnd(before: last.end)
        return start < end ? start..<end : nil
    }

    /// 作品全体の文字の範囲を、表示に使う区間ごとの原文の範囲に分ける。
    func ranges(of characters: Range<Int>) -> [BookRange] {
        sections.indices.compactMap { index in
            let local = characters.clamped(to: starts[index]..<sectionEnd(index))
            guard !local.isEmpty else { return nil }
            return sections[index].source(of: (local.lowerBound - starts[index])..<(local.upperBound - starts[index]),
                                          section: index)
        }
    }

    /// 画面の先頭から始まる対象。挿絵には文字の位置がないので、近くの本文の範囲と、そこから数えた挿絵の順番で表す。
    func lead(section: Int, offset: UInt32) -> (range: Range<Int>, images: Int)? {
        guard count > 0 else { return nil }
        guard let image = sections[section].image(from: offset) else {
            guard sections[section].characters.count > 0 else { return nil }
            let start = character(section: section, offset: offset)
            return (start..<min(count, start + Self.lead), 0)
        }
        let start = starts[section] + image.character
        let group = images(at: start)
        guard let index = group.firstIndex(of: BookRange(section: section, start: image.start, end: image.end)) else { return nil }
        if start < count { return (start..<min(count, start + Self.lead), group.count - index) }
        return (max(0, count - Self.lead)..<count, -index - 1)
    }

    // 作品全体の文字の間にある挿絵。
    private func images(at character: Int) -> [BookRange] {
        sections.indices.flatMap { index in
            sections[index].images.filter { starts[index] + $0.character == character }
                .map { BookRange(section: index, start: $0.start, end: $0.end) }
        }
    }

    /// 表示に使う範囲。挿絵を指していて、その挿絵が今の本文になければ、近くの本文にする。
    func parts(of characters: Range<Int>, images count: Int) -> [BookRange] {
        let group = count == 0 ? [] : images(at: count > 0 ? characters.lowerBound : characters.upperBound)
        let index = count > 0 ? group.count - count : -count - 1
        return group.indices.contains(index) ? [group[index]] : ranges(of: characters)
    }

    func text(in range: Range<Int>) -> String {
        var value = String.UnicodeScalarView()
        for index in sections.indices {
            let local = range.clamped(to: starts[index]..<sectionEnd(index))
            value.append(contentsOf: sections[index].characters[(local.lowerBound - starts[index])..<(local.upperBound - starts[index])])
        }
        return String(value)
    }

    func anchor(for range: Range<Int>, revision: String, images: Int = 0) -> TextAnchor {
        TextAnchor(revision: revision, start: range.lowerBound, end: range.upperBound, total: count,
                   quote: text(in: range),
                   before: text(in: max(0, range.lowerBound - Self.context)..<range.lowerBound),
                   after: text(in: range.upperBound..<min(count, range.upperBound + Self.context)),
                   images: images == 0 ? nil : images)
    }

    /// 保存した位置に同じ文字列がなければ、前後の文も使って探し直す。
    func locate(_ anchor: TextAnchor, revision: String) -> Range<Int>? {
        let quote = Array(anchor.quote.unicodeScalars)
        guard !quote.isEmpty else { return nil }
        // アプリの更新で本文の取り込み方が変わると、同じ版でも文字数がずれる。短い語が元の位置で偶然一致しても使わない。
        if anchor.revision == revision, anchor.total == count, anchor.start >= 0, anchor.end <= count, anchor.end - anchor.start == quote.count,
           text(in: anchor.start..<anchor.end) == anchor.quote { return anchor.start..<anchor.end }
        let all = sections.flatMap(\.characters)
        let before = Array(anchor.before.unicodeScalars), after = Array(anchor.after.unicodeScalars)
        func places(_ needle: [Unicode.Scalar], in range: Range<Int>) -> [Int] {
            guard range.count >= needle.count else { return [] }
            return (range.lowerBound...(range.upperBound - needle.count)).filter {
                all[$0] == needle[0] && all[$0..<($0 + needle.count)].elementsEqual(needle)
            }
        }
        // 前後の文が長く一致する箇所を選び、同じなら元の位置に近い方にする。
        var best: (start: Int, score: Int)?
        for start in places(quote, in: 0..<all.count) {
            let score = zip(before.reversed(), all[..<start].reversed()).prefix { $0 == $1 }.count
                + zip(after, all[(start + quote.count)...]).prefix { $0 == $1 }.count
            if let known = best, known.score > score
                || (known.score == score && abs(known.start - anchor.start) <= abs(start - anchor.start)) { continue }
            best = (start, score)
        }
        if let best, quote.count + best.score >= min(Self.evidence, quote.count + before.count + after.count) {
            return best.start..<(best.start + quote.count)
        }
        // 対象の文字列そのものが直されていても、前後の文が残っていればその間を対象にする。
        guard before.count >= Self.evidence, after.count >= Self.evidence else { return nil }
        let spans = places(before, in: 0..<all.count).compactMap { place -> Range<Int>? in
            let start = place + before.count
            let limit = min(all.count, start + quote.count * 2 + 16 + after.count)
            guard let end = places(after, in: start..<limit).first, end > start else { return nil }
            return start..<end
        }
        return spans.min { abs($0.lowerBound - anchor.start) < abs($1.lowerBound - anchor.start) }
    }
}

/// 一区間の本文。表記の違いをまとめた文字列と、元の文字・原文位置を対応付ける。
struct SearchText: Sendable {
    // 段落の境目。検索語には現れない値にして、段落をまたいだ一致を防ぐ。
    private static let paragraph = UInt32.max

    fileprivate struct Image { let character: Int; let start, end: UInt32 }

    private(set) var characters = [Unicode.Scalar]()
    /// 挿絵の原文位置と、その次の文字。
    fileprivate private(set) var images = [Image]()
    private var ranges = [Range<UInt32>]()
    private var folded = [UInt32]()
    // folded の各要素が属する文字のまとまりと、そのまとまりの先頭の文字。
    private var owners = [Int]()
    fileprivate private(set) var clusters = [Int]()
    private var breaks = Set<Int>()

    init(_ source: String) {
        let input = Array(source.unicodeScalars)
        var i = 0
        var reading = false
        while i < input.count {
            let start = i
            if input[i] == "<" {
                while i < input.count, input[i] != ">" { i += 1 }
                i = min(input.count, i + 1)
                let tag = String(String.UnicodeScalarView(input[start..<i]))
                if tag == "<rt>" { reading = true }
                else if tag == "</rt>" { reading = false }
                else if tag.hasPrefix("<img") {
                    images.append(Image(character: characters.count, start: UInt32(start), end: UInt32(i)))
                }
                else if tag == "</p>" || (tag.hasPrefix("</h") && tag != "</html>") {
                    breaks.insert(characters.count)
                    characters.append("\n")
                    ranges.append(UInt32(start)..<UInt32(start))
                }
                continue
            }
            var character = input[i]
            i += 1
            // 取り込み時に、本文の記号はこの三つの文字参照だけに揃えている。
            if character == "&" {
                for (name, value) in [("amp;", "&"), ("lt;", "<"), ("gt;", ">")] as [(String, Unicode.Scalar)]
                where input[i...].starts(with: name.unicodeScalars) {
                    character = value
                    i += name.unicodeScalars.count
                    break
                }
            }
            guard !reading else { continue }
            characters.append(character)
            ranges.append(UInt32(start)..<UInt32(i))
        }
        var known = [String: [UInt32]]()
        i = 0
        while i < characters.count {
            let next = Self.clusterEnd(characters, from: i)
            let units = breaks.contains(i) ? [Self.paragraph] : Self.fold(characters[i..<next], &known)
            folded += units
            owners += repeatElement(clusters.count, count: units.count)
            clusters.append(i)
            i = next
        }
        clusters.append(characters.count)
    }

    // 原文の位置は文字の順に並んでいる。
    private func search(_ passed: (Range<UInt32>) -> Bool) -> Int {
        var low = 0, high = ranges.count
        while low < high {
            let middle = (low + high) / 2
            if passed(ranges[middle]) { low = middle + 1 } else { high = middle }
        }
        return low
    }

    fileprivate func character(at offset: UInt32) -> Int {
        min(max(0, ranges.count - 1), search { $0.upperBound <= offset })
    }

    /// 原文の位置から見て、次の文字より先にある挿絵。
    fileprivate func image(from offset: UInt32) -> Image? {
        let next = search { $0.upperBound <= offset }
        return images.first { $0.end > offset && (next == ranges.count || $0.start < ranges[next].lowerBound) }
    }

    fileprivate func characterEnd(before offset: UInt32) -> Int { search { $0.lowerBound < offset } }

    // 段落の境目には表示する文字がないので、両端から除く。
    fileprivate func source(of range: Range<Int>, section: Int) -> BookRange? {
        guard let first = range.first(where: { !breaks.contains($0) }),
              let last = range.last(where: { !breaks.contains($0) }) else { return nil }
        return BookRange(section: section, start: ranges[first].lowerBound, end: ranges[last].upperBound)
    }

    static func needle(_ query: String) -> [UInt32] {
        let input = Array(query.trimmingCharacters(in: .whitespacesAndNewlines).unicodeScalars)
        var known = [String: [UInt32]]()
        var result = [UInt32]()
        var i = 0
        while i < input.count {
            let next = clusterEnd(input, from: i)
            result += fold(input[i..<next], &known)
            i = next
        }
        return result
    }

    // 濁点や異体字の指定を親の文字から離さない。離すと「か」で「が」の一部だけが見つかる。
    private static func clusterEnd(_ text: [Unicode.Scalar], from start: Int) -> Int {
        var end = start + 1
        while end < text.count, isMark(text[end]) { end += 1 }
        return end
    }

    private static func isMark(_ character: Unicode.Scalar) -> Bool {
        guard character.value >= 0x300 else { return false }
        if voiced[character.value] != nil { return true }
        switch character.properties.generalCategory {
        case .nonspacingMark, .spacingMark, .enclosingMark: return true
        default: return false
        }
    }

    // 単独の濁点・半濁点と半角の濁点・半濁点。結合用の文字に置き換える。
    private static let voiced: [UInt32: UInt32] = [0x309b: 0x3099, 0xff9e: 0x3099, 0x309c: 0x309a, 0xff9f: 0x309a]
    // 同じ Shift_JIS の記号が、OS の変換表によって別の文字になるものを揃える。
    private static let symbols: [UInt32: UInt32] = [0x301c: 0x7e, 0x2015: 0x2014, 0x2225: 0x2016, 0x2212: 0x2d]

    /// 全角と半角、大文字と小文字、ひらがなとカタカナ、合成済みの文字と結合文字を区別しない。
    private static func fold(_ cluster: ArraySlice<Unicode.Scalar>, _ known: inout [String: [UInt32]]) -> [UInt32] {
        if cluster.count == 1, let value = cluster.first?.value {
            if (0x3041...0x3096).contains(value) || (0x4e00...0x9fff).contains(value) { return [value] }
            if (0x30a1...0x30f4).contains(value) { return [value - 96] }
        }
        let source = String(String.UnicodeScalarView(cluster))
        if let units = known[source] { return units }
        var text = String.UnicodeScalarView()
        for character in cluster where !(0xfe00...0xfe0f).contains(character.value)
            && !(0xe0100...0xe01ef).contains(character.value) {
            text.append(voiced[character.value].flatMap(Unicode.Scalar.init) ?? character)
        }
        let plain = String(text).decomposedStringWithCompatibilityMapping.lowercased()
        var kana = String.UnicodeScalarView()
        for character in plain.unicodeScalars {
            let value = character.value
            let isKatakana = (0x30a1...0x30f6).contains(value) || value == 0x30fd || value == 0x30fe
            kana.append(isKatakana ? Unicode.Scalar(value - 96)! : character)
        }
        let units = String(kana).precomposedStringWithCanonicalMapping.unicodeScalars.map { character in
            character.properties.isWhitespace ? 0x20 : symbols[character.value] ?? character.value
        }
        known[source] = units
        return units
    }

    fileprivate func find(_ needle: [UInt32]) -> [Range<Int>] {
        var result = [Range<Int>]()
        var i = 0
        while i + needle.count <= folded.count {
            let end = i + needle.count
            // 一文字が複数の文字に展開される「㍻」などは、全体が一致したときだけ対象にする。
            if folded[i] == needle[0], i == 0 || owners[i - 1] != owners[i],
               end == folded.count || owners[end] != owners[end - 1],
               folded[i..<end].elementsEqual(needle) {
                result.append(owners[i]..<(owners[end - 1] + 1))
                i = end
            } else { i += 1 }
        }
        return result
    }

    fileprivate func range(of match: Range<Int>, section: Int) -> BookRange {
        BookRange(section: section, start: ranges[clusters[match.lowerBound]].lowerBound,
                  end: ranges[clusters[match.upperBound] - 1].upperBound)
    }

    fileprivate func excerpt(_ match: Range<Int>) -> (String, NSRange) {
        var first = match.lowerBound
        while first > 0, match.lowerBound - first < 14, !breaks.contains(clusters[first - 1]) { first -= 1 }
        var last = match.upperBound
        while last < clusters.count - 1, last - match.upperBound < 48, !breaks.contains(clusters[last]) { last += 1 }
        func text(_ range: Range<Int>) -> String {
            // 本文に残る改行や字下げは、一覧では一つの空白として見せる。
            String(String.UnicodeScalarView(characters[clusters[range.lowerBound]..<clusters[range.upperBound]].map {
                $0.properties.isWhitespace ? " " : $0
            }))
        }
        let opening = first > 0 && !breaks.contains(clusters[first - 1])
        let closing = last < clusters.count - 1 && !breaks.contains(clusters[last])
        var before = text(first..<match.lowerBound)
        if !opening { before = String(before.drop { $0 == " " }) }
        before = (opening ? "…" : "") + before
        let matched = text(match)
        let range = NSRange(location: before.utf16.count, length: matched.utf16.count)
        return (before + matched + text(match.upperBound..<last) + (closing ? "…" : ""), range)
    }
}
