import Foundation

/// しおり、またはマーカーとメモ。
struct Annotation: Codable, Equatable {
    enum Kind: String, Codable { case bookmark, marker }
    var id = UUID().uuidString
    let kind: Kind
    let anchor: TextAnchor
    var note = ""
    var created = Int(Date().timeIntervalSince1970)
}

/// 一作品のしおりとメモを端末内のファイルに保存する。Android 版と同じ形式を使う。
/// 作品の版が変わっても引き継ぐため、ファイル名には作品の番号だけを使う。
final class AnnotationStore {
    private struct Contents: Encodable { let version: Int; let items: [Annotation] }
    private struct Saved: Decodable { let version: Int; let items: [Item] }
    // 一件が壊れていても、ほかのメモは読み込む。
    private struct Item: Decodable {
        let value: Annotation?
        init(from decoder: Decoder) { value = try? Annotation(from: decoder) }
    }

    static var folder: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("annotations", isDirectory: true)
    }

    private let file: URL
    private(set) var items = [Annotation]()
    /// 読めないデータがあった。元のファイルは別名で残してある。
    private(set) var damaged = false
    // 元のデータを退避できないときは、上書きで失わないように保存を止める。
    private var writable = true

    init(book: String, folder: URL = AnnotationStore.folder) {
        file = folder.appendingPathComponent(book + ".json")
        guard FileManager.default.fileExists(atPath: file.path) else { return }
        do {
            let data = try Data(contentsOf: file)
            let saved = try? JSONDecoder().decode(Saved.self, from: data)
            let values = saved?.version == 1 ? saved!.items.map(\.value) : [nil]
            items = values.compactMap { $0 }
            guard items.count < values.count else { return }
            damaged = true
            let time = Int(Date().timeIntervalSince1970 * 1000)
            try FileManager.default.copyItem(at: file, to: folder.appendingPathComponent("\(book).damaged-\(time).json"))
            try write(items)
        } catch {
            damaged = true
            writable = false
        }
    }

    /// 同じ id があれば置き換える。保存できなかったときは、画面に出す内容も変えない。
    func save(_ item: Annotation) throws {
        var next = items
        if let index = next.firstIndex(where: { $0.id == item.id }) { next[index] = item } else { next.append(item) }
        try write(next)
        items = next
    }

    func delete(_ ids: Set<String>) throws {
        let next = items.filter { !ids.contains($0.id) }
        try write(next)
        items = next
    }

    private func write(_ items: [Annotation]) throws {
        guard writable else { throw CocoaError(.fileWriteNoPermission) }
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        try encoder.encode(Contents(version: 1, items: items)).write(to: file, options: .atomic)
    }
}
