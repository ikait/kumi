import UIKit

/// 未指定の項目には文書の設定を使う。長さは本文の文字サイズに対する倍率。
public struct KumiTextStyle: Equatable {
    public enum Direction: String { case horizontal = "horizontal-tb", verticalRL = "vertical-rl" }
    public enum Alignment: String { case start, center, end, justify }
    public enum Opening: String { case fullWidth = "full-width", halfWidth = "half-width", flush }
    public enum Punctuation: String { case fullWidth = "full-width", compressAdjacent = "compress-adjacent" }
    public enum LineBreak: String { case loose, normal, strict }
    public struct Ruby: Equatable {
        public var fontScale: Double?
        public var gap: Double?
        public init() {}
    }

    public var writingMode: Direction?
    public var fontFamily: String?
    public var fontSize: Double?
    public var fontWeight: Int?
    public var colorRGBA: UInt32?
    public var lineHeight: Double?
    public var alignment: Alignment?
    public var letterSpacing: Double?
    public var mixedSpacing: Double?
    public var paragraphSpacing: Double?
    public var paragraphIndent: Double?
    public var paragraphOpeningBracket: Opening?
    public var lineOpeningBracket: Opening?
    public var punctuationSpacing: Punctuation?
    public var hangingPunctuation: Bool?
    public var lineBreak: LineBreak?
    public var ruby = Ruby()
    /// 横書きのページ高または縦書きのページ幅（pt）。未指定時は連続表示。
    public var pageExtent: Double?
    public var widows: Int?
    public var orphans: Int?
    public var styleSheet: String?
    /// 端末の文字サイズ設定（Dynamic Type）に合わせて、文書の書式の比率を保ったまま拡大・縮小する。
    public var followsSystemTextSize = false
    /// 対応する文字サイズ 12〜32 を端末の設定で換算した値。
    private var systemTextSizes: [Double]?
    public init() {}

    /// 端末の設定で決まる倍率。本文の文字サイズを pt で渡す。
    public static func systemTextScale(fontSize: Double, for traits: UITraitCollection) -> Double {
        Double(UIFontMetrics(forTextStyle: .body).scaledValue(for: CGFloat(fontSize), compatibleWith: traits)) / fontSize
    }

    /// その時点の端末の設定を書き込んだスタイルを返す。以後の設定変更には追従しない。
    /// 別スレッドでの採寸と画面表示で、同じ倍率を使うときに呼ぶ。
    public func resolvingSystemTextSize(for traits: UITraitCollection) -> KumiTextStyle {
        guard followsSystemTextSize else { return self }
        var style = self
        style.followsSystemTextSize = false
        style.systemTextSizes = (12...32).map { Double($0) * Self.systemTextScale(fontSize: Double($0), for: traits) }
        return style
    }

    /// 表示ビューを作らずに同じ組版で本文の範囲を測る。縦書きの幅は少なくとも表示幅になる。
    /// 端末の文字サイズに合わせるときは、先に `resolvingSystemTextSize(for:)` で倍率を決める。
    public func measureXhtml(_ source: String, viewport: CGSize) throws -> CGSize {
        // ビューがないと端末の設定を確定できない。等倍で測ると表示と寸法が食い違うため受け付けない。
        guard !followsSystemTextSize else { throw CocoaError(.coderInvalidValue) }
        let probe = KumiNativeRendererSample()
        let (value, format) = input(source, .xhtml)
        try probe.layoutSource(value, format: format, viewportWidth: Float(viewport.width),
                               viewportHeight: Float(viewport.height))
        return CGSize(width: viewport.width + CGFloat(probe.leftOverflow), height: CGFloat(probe.contentHeight))
    }

    func input(_ source: String, _ format: KumiNativeSourceFormat, lines: Int = 0, ellipsis: Bool = true, probe: Bool = false, note: String? = nil) -> (String, KumiNativeSourceFormat) {
        guard !source.isEmpty, self != KumiTextStyle() || lines > 0 || probe || note != nil else { return (source, format) }
        var css = [String]()
        func add<T>(_ property: String, _ value: T?) {
            if let value, !String(describing: value).contains(";") { css.append("\(property):\(value)") }
        }
        if lines > 0 {
            add("--kumi-max-lines", lines)
            add("text-overflow", ellipsis ? "ellipsis" : "clip")
        }
        add("writing-mode", writingMode?.rawValue)
        add("font-size", fontSize)
        add("font-family", fontFamily)
        add("font-weight", fontWeight)
        add("color", colorRGBA.map { String(format: "#%08x", $0) })
        add("line-height", lineHeight)
        add("text-align", alignment?.rawValue)
        add("letter-spacing", letterSpacing)
        add("--kumi-mixed-spacing", mixedSpacing)
        add("--kumi-paragraph-spacing", paragraphSpacing)
        add("text-indent", paragraphIndent)
        add("--kumi-first-bracket", paragraphOpeningBracket?.rawValue)
        add("--kumi-wrap-bracket", lineOpeningBracket?.rawValue)
        add("--kumi-punctuation", punctuationSpacing?.rawValue)
        add("hanging-punctuation", hangingPunctuation.map { $0 ? "allow-end" : "none" })
        add("line-break", lineBreak?.rawValue)
        add("--kumi-ruby-scale", ruby.fontScale)
        add("--kumi-ruby-gap", ruby.gap)
        add("--kumi-page-extent", pageExtent)
        add("widows", widows)
        add("orphans", orphans)
        let kind = format == .xhtml ? "xhtml" : (format == .markdown ? "markdown" : "text")
        let sheet = Self.escape(styleSheet ?? "")
        let values = Self.escape(css.joined(separator: ";"))
        let query = (probe ? "probe='writing-mode' " : "") + (note.map { "note=\"\(Self.escape($0))\" " } ?? "")
        // 文書の CSS が端末の設定を上書きしないよう、書式の宣言とは分けて渡す。
        let sizes = systemTextSizes.map { values in
            "text-sizes=\"" + zip(12..., values).map { "\($0):\($1)" }.joined(separator: " ") + "\" "
        } ?? ""
        return ("<kumi-source \(query)\(sizes)format=\"\(kind)\" sheet=\"\(sheet)\" style=\"\(values)\"/>\(source)", .xhtml)
    }

    static func escape(_ input: String) -> String {
        input.replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
            .replacingOccurrences(of: "\r", with: "&#13;")
    }
}
