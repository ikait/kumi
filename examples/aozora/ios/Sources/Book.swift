import Foundation
import Pine

struct Book {
    let id, title, author, edition, terms, path, encoding, revision: String
    let rank: Int
    var key: String { "aozora-\(id)-\(revision)" }

    static func catalog() throws -> [Book] {
        let file = Bundle.main.bundleURL.appendingPathComponent("assets/catalog.tsv")
        let contents = try String(contentsOf: file, encoding: .utf8)
        return contents.split(separator: "\n").compactMap { row in
            let f = row.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
            guard f.count == 9, let rank = Int(f[8]) else { return nil }
            return Book(id: f[0], title: f[1], author: f[2], edition: f[3], terms: f[4],
                        path: f[5], encoding: f[6], revision: f[7], rank: rank)
        }
    }

    static func query(_ text: String) -> [String] {
        let normalized = text.precomposedStringWithCompatibilityMapping.lowercased()
        let kana = normalized.unicodeScalars.map { scalar -> Unicode.Scalar in
            ("ァ"..."ヶ").contains(scalar) ? Unicode.Scalar(scalar.value - 96)! : scalar
        }
        return String(String.UnicodeScalarView(kana)).split(whereSeparator: \.isWhitespace).map(String.init)
    }

    func load() async throws -> BookContent {
        let url = URL(string: "https://www.aozora.gr.jp/" + path)!
        let local = Bundle.main.bundleURL.appendingPathComponent("assets/\(url.lastPathComponent)")
        let cache = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appendingPathComponent(key + ".html")
        let charset: String.Encoding = encoding == "UTF-8" ? .utf8 : .shiftJIS
        for location in [local, cache] where FileManager.default.fileExists(atPath: location.path) {
            if let text = try? String(contentsOf: location, encoding: charset),
               let sections = try? BookParser().parse(text, base: url) { return sections }
        }
        let (data, response) = try await URLSession.shared.data(for: URLRequest(url: url, timeoutInterval: 25))
        guard (response as? HTTPURLResponse)?.statusCode == 200,
              let text = String(data: data, encoding: charset) else { throw URLError(.badServerResponse) }
        let sections = try BookParser().parse(text, base: url)
        try? data.write(to: cache, options: .atomic)
        return sections
    }
}

struct Heading: Equatable {
    let level: Int
    let title: String
    let section: Int
    let offset: UInt32
    let opensBook: Bool
    var position: PinePosition { PinePosition(chapter: String(section), offset: offset) }
}

struct BookContent {
    var sections: [String] = []
    var headings: [Heading] = []
    var illustrations: [Int: [Illustration]] = [:]
    // 以前の版は見出しにも p を使い、挿絵を代替テキストに置き換えていた。その原文との違いを記録する。
    var edits: [Int: [SourceEdit]] = [:]

    func restore(_ saved: PinePosition?) -> PinePosition? {
        guard let saved, let index = Int(saved.chapter), let changes = edits[index] else { return saved }
        return PinePosition(chapter: saved.chapter, offset: changes.current(saved.offset))
    }

    func bookmark(_ position: PinePosition) -> PinePosition {
        guard let index = Int(position.chapter), let changes = edits[index] else { return position }
        return PinePosition(chapter: position.chapter, offset: changes.old(position.offset))
    }
}

/// 配布用 XHTML のルビを保ち、Pine が扱う段落にまとめ直す。
final class BookParser: NSObject, XMLParserDelegate {
    private static let gaiji: [String: String] = {
        let url = Bundle.main.bundleURL.appendingPathComponent("assets/gaiji.json")
        guard let data = try? Data(contentsOf: url) else { return [:] }
        return (try? JSONDecoder().decode([String: String].self, from: data)) ?? [:]
    }()
    private var depth = 0
    private var skipped = 0
    private var line = ""
    private var part = SectionBuilder()
    private var figures: [SectionBuilder.Figure] = []
    private var rubyDepth = 0
    private var base: URL?
    private var content = BookContent()
    private var headingLevel: Int?
    private var partBytes = 0
    private var hasMainText = false

    /// base は本文 HTML の URL。省略すると挿絵も代替テキストにする。
    func parse(_ source: String, base: URL? = nil) throws -> BookContent {
        self.base = base
        // 宣言や外部 DTD は取り込まず、文字コード変換済みの body だけを解析する。
        guard let start = source.range(of: "<body"), let end = source.range(of: "</body>"),
              start.lowerBound < end.lowerBound else { throw URLError(.cannotParseResponse) }
        let body = source[start.lowerBound..<end.upperBound].replacingOccurrences(of: "&nbsp;", with: "&#160;")
        let parser = XMLParser(data: Data(body.utf8))
        parser.delegate = self
        guard parser.parse(), hasMainText, !content.sections.isEmpty else { throw URLError(.cannotParseResponse) }
        return content
    }

    private func flushLine() {
        let edges = CharacterSet(charactersIn: " \t\r\n")
        let value = line.trimmingCharacters(in: edges)
        let leading = line.unicodeScalars.prefix(while: edges.contains).count
        let images = headingLevel == nil ? figures.map { figure -> SectionBuilder.Figure in
            var figure = figure
            func inside(_ at: Int) -> Int { min(value.unicodeScalars.count, max(0, at - leading)) }
            figure.range = inside(figure.range.lowerBound)..<inside(figure.range.upperBound)
            return figure
        } : []
        line = ""
        figures = []
        guard !value.isEmpty || !images.isEmpty else { return }
        hasMainText = true
        if !value.isEmpty {
            // 長編の全行を一度に組むと UI スレッドを長く占有する。段落の途中では切らない。
            if partBytes + value.utf8.count > 12000 { flushPart() }
            // 保存済みの区間番号を保つため、分割時は従来の段落タグの長さで数える。
            partBytes += value.utf8.count + 7
        }
        guard let level = headingLevel else {
            part.paragraph(value, figures: images)
            return
        }
        let title = value.replacingOccurrences(of: "<rt>.*?</rt>|<[^>]+>", with: "", options: .regularExpression)
            .replacingOccurrences(of: "&lt;", with: "<").replacingOccurrences(of: "&gt;", with: ">")
            .replacingOccurrences(of: "&amp;", with: "&").trimmingCharacters(in: .whitespacesAndNewlines)
        let section = content.sections.count
        let opensBook = section == 0 && part.isEmpty
        part.append("<h\(level)")
        part.replace(0, with: ">")
        if !title.isEmpty {
            content.headings.append(Heading(level: level, title: title, section: section, offset: part.offset,
                                            opensBook: opensBook))
        }
        part.append("\(value)</h\(level)")
        part.replace(0, with: ">")
    }

    private func flushPart() {
        guard !part.isEmpty else { return }
        let section = content.sections.count
        content.sections.append(part.source)
        if !part.edits.isEmpty { content.edits[section] = part.edits }
        if !part.illustrations.isEmpty { content.illustrations[section] = part.illustrations }
        part = SectionBuilder()
        partBytes = 0
    }

    func parser(_ parser: XMLParser, didStartElement name: String, namespaceURI: String?,
                qualifiedName: String?, attributes: [String: String]) {
        if depth == 0 {
            guard name == "div", let kind = attributes["class"],
                  ["main_text", "bibliographical_information"].contains(kind) else { return }
            if kind == "bibliographical_information" && !hasMainText { return }
        }
        depth += 1
        if skipped > 0 || ["rp", "script", "style"].contains(name) {
            skipped += 1
        } else if ["br", "div", "p", "h3", "h4", "h5", "tr"].contains(name) {
            flushLine()
            if name.first == "h" { headingLevel = Int(name.dropFirst()) }
        } else if name == "ruby" || name == "rt" {
            if name == "ruby" { rubyDepth += 1 }
            line += "<\(name)>"
        } else if name == "img" {
            let path = attributes["src"] ?? ""
            let external = path.contains("/gaiji/") || attributes["class"] == "gaiji"
            let glyph = external ? Self.gaiji[(path as NSString).lastPathComponent] : nil
            let start = line.unicodeScalars.count
            self.parser(parser, foundCharacters: glyph ?? attributes["alt"] ?? "〓")
            // ルビの中の画像は親文字や読みとして扱うため、代替テキストのまま残す。
            guard !external, rubyDepth == 0, let url = Illustration.resolve(path, in: base) else { return }
            func length(_ name: String) -> Double? {
                let value = attributes[name]?.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "px", with: "")
                return value.flatMap(Double.init).flatMap { (1...16384).contains($0) ? $0 : nil }
            }
            let size = length("width").flatMap { w in length("height").map { CGSize(width: w, height: $0) } }
            figures.append(SectionBuilder.Figure(range: start..<line.unicodeScalars.count, url: url,
                                                 alt: attributes["alt"] ?? "", size: size))
        }
    }

    func parser(_ parser: XMLParser, foundCharacters string: String) {
        guard depth > 0, skipped == 0 else { return }
        line += IllustratedText.escape(string)
    }

    func parser(_ parser: XMLParser, didEndElement name: String, namespaceURI: String?, qualifiedName: String?) {
        guard depth > 0 else { return }
        depth -= 1
        if skipped > 0 { skipped -= 1 }
        else if name == "ruby" || name == "rt" {
            if name == "ruby" { rubyDepth -= 1 }
            line += "</\(name)>"
        }
        else if ["div", "p", "h3", "h4", "h5", "tr"].contains(name) {
            flushLine()
            if name.first == "h" { headingLevel = nil }
        }
        if depth == 0 { flushPart() }
    }
}
