import UIKit

/// 章から取り出した注。`PineTextView.show(_:)` に渡すと、ルビ、リンク、縦中横を保って表示する。
public struct PineNote: Equatable {
    public let id: String
    /// 注がある章。章を指定せずに表示した本文から取り出した場合は nil。
    public let chapter: String?
    /// 注の先頭の原文位置。
    public let offset: UInt32
    /// ルビの読みと書式を除いた本文。段落は改行で分ける。
    public let text: String
    let source: String

    public var position: PinePosition? {
        chapter.map { PinePosition(chapter: $0, offset: offset) }
    }
}

public extension PineDocument {
    /// 注の参照に対応する注を探す。見つからなければ nil。
    ///
    /// `reference` には `onAction` で受け取った注の識別子か、`notes.xhtml#n1` のようなリンク先を渡す。
    /// 識別子だけなら、指定した章、後続の章、先行する章の順に探す。読み込めない章は飛ばす。
    /// 組版を伴うため、章の多い文書では背景のスレッドで呼ぶ。
    func note(for reference: String, from chapter: String) -> PineNote? {
        guard format == .xhtml, chapters.contains(chapter) else { return nil }
        return NoteFinder(chapters: chapters, current: chapter) { try? source(for: $0) }
            .find(reference)
    }
}

/// 参照の解決。章の本文は `load` で受け取り、差し替え済みの本文も同じ手順で探せるようにする。
struct NoteFinder {
    enum Target {
        case note(PineNote)
        /// 注から本文の参照元へ戻るリンク。
        case back
    }

    var chapters: [String]
    var current: String?
    var load: (String?) -> String?

    init(chapters: [String], current: String?, load: @escaping (String) -> String?) {
        self.chapters = chapters
        self.current = current
        self.load = { $0.flatMap(load) }
    }

    /// 章を指定せずに表示した一つの本文だけから探す。
    init(source: String) {
        chapters = []
        load = { _ in source }
    }

    func find(_ reference: String, markedOnly: Bool = false) -> PineNote? {
        guard let (places, ids) = locate(reference, everywhere: !markedOnly) else { return nil }
        for chapter in places {
            guard let source = load(chapter) else { continue }
            for id in ids {
                if let note = Self.extract(id, chapter: chapter, source: source, markedOnly: markedOnly) { return note }
            }
        }
        return nil
    }

    /// 普通のリンクは注と明記された要素へのものだけを注として扱う。目次や見出しへの移動はホストに残す。
    func resolve(_ kind: PineNativeAction.Kind, at offset: UInt32) -> Target? {
        let reference: String
        switch kind {
        case .note(let id): reference = id
        case .link(let target):
            guard target.contains("#"),
                  target.range(of: "^[A-Za-z][A-Za-z0-9+.-]*:", options: .regularExpression) == nil else { return nil }
            reference = target
        }
        guard let source = load(current) else { return nil }
        let marked = Self.accepts(source, "probe=\"noteref\" at=\"\(offset)\"")
        if let note = find(reference, markedOnly: !marked) { return .note(note) }
        guard !marked, let (places, ids) = locate(reference, everywhere: false) else { return nil }
        let isBack = places.contains { place in
            guard let source = load(place) else { return false }
            return ids.contains { Self.accepts(source, "probe=\"backlink\" note=\"\(PineTextStyle.escape($0))\"") }
        }
        return isBack ? .back : nil
    }

    private func locate(_ reference: String, everywhere: Bool) -> (places: [String?], ids: [String])? {
        let parts = reference.split(separator: "#", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
        let id = parts.last ?? ""
        guard !id.isEmpty else { return nil }
        // href の識別子は百分率で符号化されることがある。
        let ids = [id, id.removingPercentEncoding].compactMap { $0 }.reduce(into: [String]()) {
            if !$0.contains($1) { $0.append($1) }
        }
        if parts.count == 2, !parts[0].isEmpty {
            return chapter(for: parts[0]).map { ([$0], ids) }
        }
        guard everywhere, parts.count == 1, let current, let index = chapters.firstIndex(of: current) else {
            return ([current], ids)
        }
        return (Array(chapters[index...] + chapters[..<index]), ids)
    }

    /// リンク先のファイルに当たる章。章の識別子をファイルの場所とみなし、参照元からの相対指定も解決する。
    private func chapter(for path: String) -> String? {
        for path in [path, path.removingPercentEncoding ?? path] {
            var parts = path.hasPrefix("/") ? [] : (current ?? "").components(separatedBy: "/").dropLast()
            for part in path.components(separatedBy: "/") where !part.isEmpty && part != "." {
                if part == ".." { _ = parts.popLast() } else { parts.append(part) }
            }
            if let found = [parts.joined(separator: "/"), path].first(where: chapters.contains) { return found }
        }
        return nil
    }

    private static func layout(_ source: String, _ query: String, style: String = "") -> PineNativeRendererSample? {
        let renderer = PineNativeRendererSample()
        let input = "<pine-source format=\"xhtml\" \(query) style=\"\(style)\"/>\(source)"
        // 段落ごとに一行へ収まる幅で組み、行の違いを段落の違いとして読む。
        guard (try? renderer.layoutSource(input, format: .xhtml, viewportWidth: 1_000_000, viewportHeight: 1_000)) != nil
        else { return nil }
        return renderer
    }

    private static func accepts(_ source: String, _ query: String) -> Bool { layout(source, query) != nil }

    private static func extract(_ id: String, chapter: String?, source: String, markedOnly: Bool) -> PineNote? {
        let query = "note=\"\(PineTextStyle.escape(id))\"" + (markedOnly ? " note-type=\"required\"" : "")
        guard let layout = layout(source, query, style: "writing-mode:horizontal-tb") else { return nil }
        let everything = CGRect(x: -1, y: -1, width: 1_000_002, height: CGFloat(layout.contentHeight) + 2)
        guard let start = layout.readingAnchor(in: everything, at: nil)?.start else { return nil }
        var runs = [(start: UInt32, text: String, rect: CGRect)]()
        layout.visitSelectionRuns { start, _, text, rect, _ in runs.append((start, text, rect)) }
        var text = ""
        var bottom: CGFloat?
        for run in runs.sorted(by: { ($0.start, $0.rect.minX) < ($1.start, $1.rect.minX) }) {
            if let bottom, run.rect.midY > bottom { text += "\n" }
            bottom = max(bottom ?? run.rect.maxY, run.rect.maxY)
            text += run.text
        }
        return PineNote(id: id, chapter: chapter, offset: start, text: text, source: source)
    }
}
