/// 画面に出た文字を、原文の文字位置に対応付ける。
/// 文字参照を含む本文やルビの親文字は、組版結果では全文字が同じ原文範囲を持つ。
/// 範囲の先頭から数えると参照やタグの分だけずれるため、原文を読み直して一文字ずつ照合する。
struct KumiSourceMap {
    private var characters: [Unicode.Scalar] = []
    private var ranges: [Range<UInt32>] = []
    private var cursor = 0

    init(_ source: String, xhtml: Bool) {
        let input = Array(source.unicodeScalars)
        characters.reserveCapacity(input.count)
        ranges.reserveCapacity(input.count)
        var i = 0
        var hidden: String?
        while i < input.count {
            let start = i
            if xhtml, input[i] == "<" {
                let tag = Self.skipTag(input, &i)
                if let name = hidden {
                    if tag == "/" + name { hidden = nil }
                } else if ["rt", "rp", "head", "script", "style", "template"].contains(tag) {
                    hidden = tag
                }
                continue
            }
            var character = input[i]
            i += 1
            if xhtml, character == "&", let end = input[i...].prefix(12).firstIndex(of: ";"),
               let value = Self.decode(input[i..<end]) {
                character = value
                i = end + 1
            }
            guard hidden == nil else { continue }
            characters.append(character)
            ranges.append(UInt32(start)..<UInt32(i))
        }
    }

    private static func skipTag(_ input: [Unicode.Scalar], _ i: inout Int) -> String {
        let start = i + 1
        if input[start...].starts(with: "!--".unicodeScalars) {
            i = start + 3
            while i < input.count, !input[i...].starts(with: "-->".unicodeScalars) { i += 1 }
            i = min(input.count, i + 3)
            return ""
        }
        // 属性値の中では > をそのまま書ける。
        var quote: Unicode.Scalar?
        i = start
        while i < input.count, quote != nil || input[i] != ">" {
            if input[i] == quote { quote = nil }
            else if quote == nil, input[i] == "\"" || input[i] == "'" { quote = input[i] }
            i += 1
        }
        let name = input[start..<i].prefix { !$0.properties.isWhitespace }
        i = min(input.count, i + 1)
        return String(String.UnicodeScalarView(name))
    }

    private static func decode(_ name: ArraySlice<Unicode.Scalar>) -> Unicode.Scalar? {
        let name = String(String.UnicodeScalarView(name))
        if name.hasPrefix("#x") { return UInt32(name.dropFirst(2), radix: 16).flatMap(Unicode.Scalar.init) }
        if name.hasPrefix("#") { return UInt32(name.dropFirst()).flatMap(Unicode.Scalar.init) }
        return ["amp": "&", "lt": "<", "gt": ">", "quot": "\"", "apos": "'"][name]
    }

    /// 表示した順に呼ぶ。原文にない記号などは nil を返し、続く文字の照合には影響させない。
    mutating func range(of text: Character, in run: Range<UInt32>) -> Range<UInt32>? {
        while cursor < ranges.count, ranges[cursor].lowerBound < run.lowerBound { cursor += 1 }
        var found: Range<UInt32>?
        for character in text.unicodeScalars {
            var i = cursor
            while i < ranges.count, ranges[i].lowerBound < run.upperBound, characters[i] != character { i += 1 }
            guard i < ranges.count, ranges[i].lowerBound < run.upperBound else { continue }
            found = (found?.lowerBound ?? ranges[i].lowerBound)..<ranges[i].upperBound
            cursor = i + 1
        }
        return found
    }
}
