import ImageIO
import PineFFI
import UIKit

/// 開けなかった理由。
public enum PineEpubError: Error, Equatable {
    /// ファイルを読めない。
    case unreadable
    /// ZIP や XML が壊れている、または本の外を指すなど安全に扱えない。
    case invalid
    /// EPUB 2、固定レイアウトなど、対象外の形式。
    case unsupported
    /// DRM などで暗号化されている。
    case encrypted
    /// ファイル数や展開後の大きさが上限を超える。
    case tooLarge
    /// 指定した章やファイルが本の中にない。
    case notFound
    /// 上記以外。値は C ABI のエラー番号。
    case other(UInt32)

    init(code: UInt32) {
        switch code {
        case UInt32(PINE_FFI_ERROR_EPUB_IO): self = .unreadable
        case UInt32(PINE_FFI_ERROR_EPUB_INVALID): self = .invalid
        case UInt32(PINE_FFI_ERROR_EPUB_UNSUPPORTED): self = .unsupported
        case UInt32(PINE_FFI_ERROR_EPUB_ENCRYPTED): self = .encrypted
        case UInt32(PINE_FFI_ERROR_EPUB_TOO_LARGE): self = .tooLarge
        case UInt32(PINE_FFI_ERROR_EPUB_NOT_FOUND): self = .notFound
        default: self = .other(code)
        }
    }
}

/// 暗号化されていない EPUB 3。
///
/// 書誌、章の順序、目次は開いたときに読み、章と画像は必要になったときだけ展開する。通信や、ディスクへの展開はしない。
/// 複数のスレッドから使える。
public final class PineEpub {
    public struct Metadata: Decodable, Equatable {
        public let title: String?
        public let creators: [String]
        public let language: String?
        public let publisher: String?
        /// 本の識別子。`modified` と組にすると版を区別できる。
        public let identifier: String?
        public let modified: String?
    }

    public struct Chapter: Decodable, Equatable {
        /// 本の中の位置。`PinePosition` と `PineDocument` の章 ID に使う。
        public let path: String
        /// 注などの補足は `false`。
        public let linear: Bool
    }

    public struct TocEntry: Decodable, Equatable {
        public let title: String
        /// 最上位を 0 とする深さ。
        public let level: Int
        /// 見出しだけの項目では nil。
        public let chapter: String?
        public let fragment: String?
    }

    public enum PageProgression: String, Decodable {
        case `default`, ltr, rtl
    }

    private struct Package: Decodable {
        let metadata: Metadata
        let spine: [Chapter]
        let progression: PageProgression
        let toc: [TocEntry]
        let cover: String?

        enum CodingKeys: String, CodingKey {
            case metadata, spine, toc, cover, progression = "page_progression"
        }
    }

    private struct Content: Decodable {
        let xhtml: String
        let images: [String?]
        let anchors: [String: UInt32]
    }

    private let handle: OpaquePointer
    private let package: Package
    /// 章を読んだときに得た画像と目印。本文は大きいので残さない。
    private var references = [String: (images: [String?], anchors: [String: UInt32])]()
    private let lock = NSLock()
    private let pictures = NSCache<NSString, UIImage>()

    /// ファイルを開いたままにし、必要な部分だけを読む。開いている間は書き換えない。
    public convenience init(contentsOf url: URL) throws {
        guard url.isFileURL else { throw PineEpubError.unreadable }
        try self.init { output in
            let path = Array(url.path.utf8)
            return pine_epub_open_path(path, path.count, output)
        }
    }

    public convenience init(data: Data) throws {
        try self.init { output in
            data.withUnsafeBytes { bytes in
                pine_epub_open_bytes(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, output)
            }
        }
    }

    private init(open: (UnsafeMutablePointer<OpaquePointer?>) -> UInt32) throws {
        try PineNativeRendererSample(maxVisibleChunks: 0).validateAbiVersion()
        var opened: OpaquePointer?
        let code = open(&opened)
        guard code == UInt32(PINE_FFI_OK), let opened else { throw PineEpubError(code: code) }
        do {
            package = try JSONDecoder().decode(Package.self, from: Self.read { pine_epub_package(opened, $0) })
        } catch {
            pine_epub_free(opened)
            throw error
        }
        handle = opened
        // 展開した画素の合計。本を読み進めても増え続けないようにする。
        pictures.totalCostLimit = 64 << 20
    }

    // `document` は呼ぶたびに作るが、同じ本なら同じ文書として扱う。
    private let identity = PineDocument.Identity()

    deinit { pine_epub_free(handle) }

    public var metadata: Metadata { package.metadata }
    /// 読み順。
    public var chapters: [Chapter] { package.spine }
    /// 入れ子を深さ付きの一列に並べた目次。目次のない本では空。
    public var toc: [TocEntry] { package.toc }
    public var pageProgression: PageProgression { package.progression }
    /// 表紙の画像の位置。`image(at:)` に渡す。
    public var cover: String? { package.cover }

    /// `PineTextView` と `PineBook` に渡す文書。画像も本の中から表示する。
    /// `PineBook` は、表示できない章があっても残りの章を開く。
    public var document: PineDocument {
        get throws {
            var document = try PineDocument(chapters: chapters.map(\.path)) { try self.content(of: $0).xhtml }
            document.identity = identity
            document.images = { PineEpubImages(epub: self, paths: try self.references(in: $0).images) }
            // 縦書きの本の先頭が置き換わっても、`isRightBound` が変わらないように向きを合わせる。
            let mode = pageProgression == .rtl ? "vertical-rl" : "horizontal-tb"
            document.placeholder = "<html><body style=\"writing-mode: \(mode)\"><p>この章を表示できません。</p></body></html>"
            return document
        }
    }

    /// 目次の項目の移動先。見出しだけの項目では nil。
    public func position(of entry: TocEntry) -> PinePosition? {
        guard let chapter = entry.chapter else { return nil }
        return position(chapter: chapter, fragment: entry.fragment)
    }

    /// 本文のリンクの移動先。本の外を指すリンクでは nil。
    public func position(ofLink target: String) -> PinePosition? {
        let parts = target.split(separator: "#", maxSplits: 1, omittingEmptySubsequences: false)
        guard let chapter = parts[0].removingPercentEncoding, chapters.contains(where: { $0.path == chapter }) else {
            return nil
        }
        return position(chapter: chapter, fragment: parts.count > 1 ? parts[1].removingPercentEncoding : nil)
    }

    private func position(chapter: String, fragment: String?) -> PinePosition {
        // 目印が見つからなければ、ブラウザーと同じく章の先頭へ移る。読めない章の理由は、表示するときに分かる。
        let offset = fragment.flatMap { (try? references(in: chapter))?.anchors[$0] } ?? 0
        return PinePosition(chapter: chapter, offset: offset)
    }

    /// 本の中のファイルを、そのままの形式で読む。
    public func data(at path: String) throws -> Data {
        try read(path, pine_epub_resource)
    }

    /// 長辺を `maxPixelSize` 以下に縮小した画像。SVG など、OS が読めない形式では nil。
    public func image(at path: String, maxPixelSize: Int = 2048) throws -> UIImage? {
        let key = "\(maxPixelSize)/\(path)" as NSString
        if let image = pictures.object(forKey: key) { return image }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
        ]
        // 元の寸法で展開せずに縮小し、巨大な画像でメモリーを使い切るのを防ぐ。
        guard let source = CGImageSourceCreateWithData(try data(at: path) as CFData, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        let picture = UIImage(cgImage: image)
        pictures.setObject(picture, forKey: key, cost: image.bytesPerRow * image.height)
        return picture
    }

    private func content(of chapter: String) throws -> Content {
        let content = try JSONDecoder().decode(Content.self, from: read(chapter, pine_epub_chapter))
        lock.lock()
        defer { lock.unlock() }
        references[chapter] = (content.images, content.anchors)
        return content
    }

    private func references(in chapter: String) throws -> (images: [String?], anchors: [String: UInt32]) {
        lock.lock()
        let known = references[chapter]
        lock.unlock()
        if let known { return known }
        let content = try content(of: chapter)
        return (content.images, content.anchors)
    }

    private func read(
        _ path: String,
        _ query: (OpaquePointer?, UnsafePointer<UInt8>?, Int, UnsafeMutablePointer<PineFfiBuffer>?) -> UInt32
    ) throws -> Data {
        let name = Array(path.utf8)
        return try Self.read { query(handle, name, name.count, $0) }
    }

    private static func read(_ query: (UnsafeMutablePointer<PineFfiBuffer>) -> UInt32) throws -> Data {
        var buffer = PineFfiBuffer()
        let code = query(&buffer)
        guard code == UInt32(PINE_FFI_OK) else { throw PineEpubError(code: code) }
        defer { pine_ffi_buffer_free(buffer) }
        guard let bytes = buffer.ptr else { return Data() }
        return Data(bytes: bytes, count: buffer.len)
    }
}

/// 章の中の画像番号を、本の中の画像に対応させる。
private final class PineEpubImages: PineNativeImageProvider {
    private let epub: PineEpub
    private let paths: [String?]

    init(epub: PineEpub, paths: [String?]) {
        self.epub = epub
        self.paths = paths
    }

    func image(forAssetId assetId: UInt32) -> UIImage? {
        guard paths.indices.contains(Int(assetId)), let path = paths[Int(assetId)] else { return nil }
        return try? epub.image(at: path)
    }
}
